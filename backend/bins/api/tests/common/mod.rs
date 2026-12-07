//! Integration-test harness: drive a router in-process and capture its JSON logs.

#![allow(dead_code)] // Each test file uses a different subset of these helpers.
#![allow(clippy::expect_used)] // Test-only helpers: a failed expectation is a test failure.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response};
use http_body_util::BodyExt;
use runtime::telemetry::{CapturedLogs, JsonLogLayer};
use tower::ServiceExt;
use tracing_subscriber::layer::SubscriberExt;

/// Sends one request through `router` (no network) and returns the response.
pub async fn send(router: Router, request: Request<Body>) -> Response<Body> {
    router.oneshot(request).await.expect("router is infallible")
}

pub fn get(uri: &str) -> Request<Body> {
    Request::get(uri)
        .body(Body::empty())
        .expect("valid request")
}

/// Reads the whole body as JSON.
pub async fn json_body(response: Response<Body>) -> serde_json::Value {
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body readable")
        .to_bytes();
    serde_json::from_slice(&bytes).expect("body is JSON")
}

/// Routes all logs of the current thread into a buffer until the guard is dropped.
/// Use with `#[tokio::test]` (current-thread runtime) so every await stays on this thread.
pub fn capture_logs() -> (CapturedLogs, tracing::subscriber::DefaultGuard) {
    let logs = CapturedLogs::default();
    let subscriber = tracing_subscriber::registry().with(JsonLogLayer::new(logs.clone()));
    let guard = tracing::subscriber::set_default(subscriber);
    (logs, guard)
}
