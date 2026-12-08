//! T-0008 review #2: rejected request input must not reach the logs at ANY level.
//! The capture here has NO level filter (everything down to TRACE is recorded). Kept in its own
//! test binary for the same reason as logging.rs. Keep exactly ONE test in this file.

// Probe routers test extractors in isolation; they are not API routes (T-0031 route lint).
// The `raw` probe uses axum::Json ON PURPOSE (T-0025 lint) to prove its logging is compiled out.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

mod common;

use api::extract::ApiJson;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::post;
use common::{capture_logs, send};

const FAKE_ID: &str = "1000000001";

#[derive(serde::Deserialize, utoipa::ToSchema)]
#[allow(dead_code)]
struct Payload {
    n: u64,
}

#[tokio::test]
async fn rejected_input_never_reaches_logs_even_at_trace() {
    async fn wrapped(ApiJson(_): ApiJson<Payload>) -> StatusCode {
        StatusCode::NO_CONTENT
    }
    // Plain axum::Json on purpose: proves axum's own rejection logging is compiled out.
    async fn raw(axum::Json(_): axum::Json<Payload>) -> StatusCode {
        StatusCode::NO_CONTENT
    }
    let router = || {
        api::middleware::apply(
            Router::new()
                .route("/wrapped", post(wrapped))
                .route("/raw", post(raw)),
        )
    };
    let (logs, _guard) = capture_logs();

    for path in ["/wrapped", "/raw"] {
        for body in [
            format!(r#"{{"n":"{FAKE_ID}"}}"#),
            format!(r#"{{"n":{FAKE_ID}"#),
            format!(r#"{{"n":"{FAKE_ID}","extra":1}}"#),
        ] {
            let request = Request::post(path)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body))
                .unwrap();
            let response = send(router(), request).await;
            assert!(
                response.status().is_client_error(),
                "{path}: {}",
                response.status()
            );
        }
    }

    let text = logs.text();
    let lines = logs.lines();
    assert!(
        lines
            .iter()
            .filter(|l| l["message"] == "request completed")
            .count()
            == 6,
        "expected 6 access lines: {text}"
    );
    assert!(
        !text.contains(FAKE_ID),
        "rejected input leaked into logs: {text}"
    );
    assert!(
        lines.iter().all(|l| l["target"] != "axum::rejection"),
        "axum rejection events must be compiled out: {text}"
    );
}
