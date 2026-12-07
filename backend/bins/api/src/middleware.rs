//! The middleware stack every route gets: request ID + request span + access log, and
//! panic-to-500 conversion.

use std::any::Any;
use std::time::Instant;

use axum::Router;
use axum::extract::{MatchedPath, Request};
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use kernel::{AppError, RequestId};
use tower_http::catch_panic::CatchPanicLayer;
use tracing::Instrument;

use crate::error::{ApiError, CURRENT_REQUEST_ID};

/// Request and response header carrying the request ID.
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// Wraps `router` with the shared layers. The last `.layer` is the outermost.
pub fn apply(router: Router) -> Router {
    router
        .layer(CatchPanicLayer::custom(panic_response))
        .layer(axum::middleware::from_fn(request_context))
}

/// Assigns the request ID, runs the request inside an `http_request` span (so every log line
/// carries `request_id`), logs one access line, and echoes the ID in the response header.
///
/// Only the route template is logged (e.g. `/v1/people/employees/{id}`), never the raw path or
/// query string, which may contain personal data.
async fn request_context(mut request: Request, next: Next) -> Response {
    let client_value = request
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|v| v.to_str().ok());
    let request_id = RequestId::from_client_or_generate(client_value);
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| "UNMATCHED".to_owned(), |path| path.as_str().to_owned());
    let method = request.method().clone();
    request.extensions_mut().insert(request_id.clone());

    let span = tracing::info_span!(
        "http_request",
        request_id = %request_id,
        method = %method,
        route = %route,
    );
    let started = Instant::now();
    let mut response = CURRENT_REQUEST_ID
        .scope(request_id.clone(), next.run(request))
        .instrument(span.clone())
        .await;

    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    span.in_scope(|| {
        tracing::info!(
            status = response.status().as_u16(),
            latency_ms,
            "request completed"
        );
    });
    if let Ok(value) = HeaderValue::from_str(request_id.as_str()) {
        response.headers_mut().insert(REQUEST_ID_HEADER, value);
    }
    response
}

/// A handler panic becomes a normal 500 error body. The panic payload is not logged: it may
/// contain data from the request.
fn panic_response(_payload: Box<dyn Any + Send + 'static>) -> Response {
    tracing::error!("handler panicked");
    ApiError(AppError::internal()).into_response()
}
