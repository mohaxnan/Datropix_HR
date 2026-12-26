//! The middleware stack every route gets: request ID + request span + access log, and
//! panic-to-500 conversion; plus the session layer ([`session`]) and the device gate ([`device_gate`]) that
//! [`crate::routes`] puts on every documented route.

use std::any::Any;
use std::net::SocketAddr;
use std::time::Instant;

use axum::Router;
use axum::extract::{ConnectInfo, MatchedPath, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use kernel::{AppError, ClientKind, ErrorCode, RequestId};
use tower_http::catch_panic::CatchPanicLayer;
use tracing::Instrument;

use crate::error::{ApiError, CURRENT_REQUEST_ID};
use crate::routes::AppState;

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

/// The routes that run BEFORE a session exists (login start, callback, invite-accept start):
/// they check the pre-session CSRF token themselves (the starts issue it), so the session CSRF
/// rule below does not apply to them. All are rate limited per source (T-0040 AC-L1).
pub const PRE_SESSION_ROUTES: [&str; 3] =
    ["/v1/auth/login", "/v1/auth/callback", "/v1/auth/invite"];

/// Public routes that need no session but are rate limited per source like the pre-session
/// routes (same limiter): the check of a printed HR letter (T-0123).
pub const THROTTLED_PUBLIC_ROUTES: [&str; 1] = ["/v1/letters/verify/{code}"];

/// The only routes a PRE-HIRE session reaches (card T-0264 S1): his own space, the files of his
/// papers (the files module asks `people::prehire::papers::PrehirePapers` per file; the link
/// routes also refuse any file that is not a pre-hire paper, `routes::files::only_kind`), the session,
/// sign-in / sign-out and the public routes. Every other route, including one added later, answers
/// 403 `session` PREHIRE_ONLY; `tests/prehire_api.rs` walks the whole router to prove it.
pub const PREHIRE_ALLOWED: [(&str, &str); 20] = [
    ("GET", "/v1/prehire/me"),
    ("POST", "/v1/prehire/me/privacy"),
    ("PUT", "/v1/prehire/me/submission"),
    ("POST", "/v1/prehire/me/submit"),
    ("GET", "/v1/files"),
    ("POST", "/v1/files"),
    ("GET", "/v1/files/{file_id}"),
    ("DELETE", "/v1/files/{file_id}"),
    ("PUT", "/v1/files/{file_id}/content"),
    ("POST", "/v1/files/{file_id}/links"),
    ("GET", "/v1/files/links/{token}"),
    ("GET", "/v1/auth/session"),
    ("POST", "/v1/auth/logout"),
    ("POST", "/v1/auth/switch"),
    ("POST", "/v1/auth/login"),
    ("POST", "/v1/auth/callback"),
    ("POST", "/v1/auth/invite"),
    ("GET", "/health"),
    ("GET", "/openapi.json"),
    ("GET", "/v1/letters/verify/{code}"),
];

/// Session layer (ADR-0017 D2.6; T-0040 AC-C1–C3, AC-S4/S5), on every documented route:
/// 1. a state-changing request (not GET/HEAD/OPTIONS) that carries one of our cookies, or that
///    targets a pre-session route, must send `Origin` equal to the configured web origin;
/// 2. a state-changing request with a session cookie must send the session's CSRF token in
///    `X-CSRF-Token` (except the pre-session routes, which check their own);
/// 3. a live session cookie becomes the request's [`access::Principal`] and
///    [`identity::CurrentSession`] (idle timeout extended); anything else adds nothing, and the
///    `Authenticated` extractor answers 401;
/// 4. a pre-hire session (T-0264) reaches only [`PREHIRE_ALLOWED`]: anything else is 403.
///
/// A request without our cookies cannot be a cross-site forgery of a signed-in user, so it passes
/// unchanged (and is unauthenticated). Without sign-in configured the layer does nothing.
///
/// Also: the pre-session routes are rate limited per source ([`crate::throttle`], 429), and every
/// `/v1/auth/*` answer carries `Cache-Control: no-store` (it may carry a CSRF token).
pub async fn session(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let Some(identity) = state.identity.clone() else {
        return next.run(request).await;
    };
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(|path| path.as_str().to_owned())
        .unwrap_or_default();
    let mut response = guarded(&state, &identity, &route, request, next).await;
    if route.starts_with("/v1/auth/") {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

async fn guarded(
    state: &AppState,
    identity: &identity::Identity,
    route: &str,
    mut request: Request,
    next: Next,
) -> Response {
    let pre_session_route = PRE_SESSION_ROUTES.contains(&route);
    if pre_session_route || THROTTLED_PUBLIC_ROUTES.contains(&route) {
        let peer = request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(address)| address.ip());
        if !state.sign_in_throttle.allow(peer, request.headers()) {
            // The address is personal data: not logged.
            tracing::warn!(route = %route, "public request refused: rate limit");
            let message = if pre_session_route {
                "Too many sign-in attempts. Wait a minute and try again."
            } else {
                "Too many requests. Wait a minute and try again."
            };
            return ApiError(AppError::new(ErrorCode::RateLimited, message)).into_response();
        }
    }
    let headers = request.headers();
    let session_token = cookie_value(headers, identity::SESSION_COOKIE);
    let has_our_cookie =
        session_token.is_some() || cookie_value(headers, identity::PRE_SESSION_COOKIE).is_some();
    let state_changing = !matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    );

    if state_changing && (has_our_cookie || pre_session_route) {
        let origin_ok = headers
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|origin| origin == identity.web_origin());
        if !origin_ok {
            tracing::warn!(route = %route, "state-changing request refused: Origin");
            return refused();
        }
    }
    if let Some(token) = &session_token
        && state_changing
        && !pre_session_route
    {
        let csrf_ok = headers
            .get(identity::CSRF_HEADER)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|csrf| identity::crypto::csrf_matches(token, csrf));
        if !csrf_ok {
            tracing::warn!(route = %route, "state-changing request refused: CSRF token");
            return refused();
        }
    }
    if let Some(token) = session_token {
        match identity.authenticate(&token).await {
            Ok(Some(session)) => {
                if session.membership_kind == identity::MembershipKind::Prehire
                    && !prehire_allowed(request.method(), route)
                {
                    tracing::warn!(route = %route, "pre-hire session refused outside its space");
                    return ApiError(AppError {
                        code: ErrorCode::Forbidden,
                        message: "A new hire's sign-in opens only his own pre-hire space."
                            .to_owned(),
                        details: vec![kernel::FieldError {
                            field: "session".to_owned(),
                            code: "PREHIRE_ONLY".to_owned(),
                        }],
                    })
                    .into_response();
                }
                request.extensions_mut().insert(session.principal());
                request.extensions_mut().insert(session);
            }
            Ok(None) => {}
            Err(error) => return ApiError(error).into_response(),
        }
    }
    next.run(request).await
}

/// The only routes a phone that is not bound reaches while the company's mode is `BLOCK_APP` (card T-0242 S3, security
/// F2 / S3-1): its own phones, the binding request and its withdrawal, and sign-out. Every other route, including one
/// added later, is refused; `tests/device_gate_api.rs` walks the whole router to prove it.
pub const DEVICE_GATE_ALLOWED: [(&str, &str); 4] = [
    ("GET", "/v1/me/devices"),
    ("POST", "/v1/me/devices/binding-requests"),
    ("DELETE", "/v1/me/devices/binding-requests/{request_id}"),
    ("POST", "/v1/auth/logout"),
];

/// Device gate (card T-0242 slice 3), inside the session layer on every documented route. Keyed on the session's
/// client kind, never on a header: no session → nothing (the route answers 401 itself); a `WEB` session → never bound
/// or checked; a `MOBILE_APP` session → [`attendance::devices::check_phone`] (the company's mode; the `X-Device-Key`
/// header; the first phone request of an employee with no bound phone binds it). In `BLOCK_APP` a phone that is not
/// bound gets 403 `x_device_key` DEVICE_NOT_BOUND / DEVICE_BOUND_TO_OTHER on every route outside
/// [`DEVICE_GATE_ALLOWED`]; in `BLOCK_PUNCH` the punch itself refuses. The verdict travels to the handlers as an
/// [`attendance::devices::DeviceCheck`] extension. The key is never logged.
pub async fn device_gate(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let Some(session) = request.extensions().get::<identity::CurrentSession>() else {
        return next.run(request).await;
    };
    if session.client_kind == ClientKind::Web {
        request
            .extensions_mut()
            .insert(attendance::devices::DeviceCheck::WEB);
        return next.run(request).await;
    }
    let principal = session.principal();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(|path| path.as_str().to_owned())
        .unwrap_or_default();
    let key = request
        .headers()
        .get(attendance::devices::DEVICE_KEY_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let meta = audit::RequestMeta {
        request_id: request
            .extensions()
            .get::<RequestId>()
            .and_then(|id| uuid::Uuid::try_parse(id.as_str()).ok()),
        ip: None,
    };
    let check =
        match attendance::devices::check_phone(&state.database, &principal, &meta, key.as_deref())
            .await
        {
            Ok(check) => check,
            Err(error) => return ApiError(error).into_response(),
        };
    let allowed = DEVICE_GATE_ALLOWED
        .iter()
        .any(|(method, path)| request.method().as_str() == *method && route == *path);
    if !allowed && let Some(refusal) = check.blocks_app() {
        tracing::warn!(route = %route, "phone request refused: phone not bound");
        return ApiError(refusal).into_response();
    }
    request.extensions_mut().insert(check);
    next.run(request).await
}

/// Whether a pre-hire session may call `method` `route` (HEAD counts as GET).
pub fn prehire_allowed(method: &Method, route: &str) -> bool {
    let method = if *method == Method::HEAD {
        "GET"
    } else {
        method.as_str()
    };
    PREHIRE_ALLOWED
        .iter()
        .any(|(allowed, path)| *allowed == method && *path == route)
}

fn refused() -> Response {
    ApiError(AppError::new(
        ErrorCode::Forbidden,
        "The request was refused.",
    ))
    .into_response()
}

/// The value of cookie `name` (the first one) from the `Cookie` headers.
pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_owned())
}

/// A handler panic becomes a normal 500 error body. The panic payload is not logged: it may
/// contain data from the request.
fn panic_response(_payload: Box<dyn Any + Send + 'static>) -> Response {
    tracing::error!("handler panicked");
    ApiError(AppError::internal()).into_response()
}
