//! Integration-test harness: drive a router in-process and capture its JSON logs.

#![allow(dead_code)] // Each test file uses a different subset of these helpers.
#![allow(clippy::expect_used)] // Test-only helpers: a failed expectation is a test failure.

pub mod matrix;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response};
use http_body_util::BodyExt;
use runtime::telemetry::{CapturedLogs, JsonLogLayer};
use tower::ServiceExt;
use tracing_subscriber::layer::SubscriberExt;

/// A lazy pool pointing at a closed local port: nothing connects until `/health` pings it, and
/// then it fails fast (short acquire timeout). For tests that do not need a database.
pub fn unreachable_database() -> db::Database {
    let mut config = db::DbConfig::new("postgres://app_user:unused@127.0.0.1:1/unreachable")
        .expect("valid placeholder URL");
    config.acquire_timeout = std::time::Duration::from_millis(300);
    db::Database::connect_lazy(&config)
}

/// The full application router with an unreachable database.
pub fn app() -> Router {
    api::build_router(unreachable_database())
}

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
