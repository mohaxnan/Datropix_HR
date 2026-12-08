//! Request logging. Kept in its own test binary (its own process) on purpose: tracing caches
//! per-callsite interest process-wide, so a capturing subscriber in one test can miss events
//! when other tests run in parallel without one. Keep exactly ONE test in this file.

mod common;

use axum::body::Body;
use axum::http::Request;
use common::{capture_logs, get, send};

const REQUEST_ID_HEADER: &str = api::middleware::REQUEST_ID_HEADER;

#[tokio::test]
async fn every_request_log_line_has_the_request_id_and_no_personal_data() {
    let (logs, _guard) = capture_logs();
    // Synthetic value shaped like a national ID, sent in the query string.
    let request = Request::get("/openapi.json?national_id=1000000001")
        .header(REQUEST_ID_HEADER, "req-log-1")
        .body(Body::empty())
        .unwrap();
    send(common::app(), request).await;
    send(common::app(), get("/missing")).await;

    let lines = logs.lines();
    assert!(
        lines.len() >= 3,
        "expected access + error lines, got {lines:?}"
    );
    for line in &lines {
        assert!(
            line["request_id"].is_string(),
            "line without request_id: {line}"
        );
    }
    let access = lines
        .iter()
        .find(|l| l["request_id"] == "req-log-1" && l["message"] == "request completed")
        .expect("access line for req-log-1");
    assert_eq!(access["fields"]["route"], "/openapi.json");
    assert_eq!(access["fields"]["status"], 200);
    let missing = lines
        .iter()
        .find(|l| l["message"] == "request completed" && l["fields"]["status"] == 404)
        .expect("access line for the unknown path");
    assert_eq!(missing["fields"]["route"], "UNMATCHED");
    assert!(
        !logs.text().contains("1000000001"),
        "query string leaked into logs"
    );
    assert!(
        !logs.text().contains("/missing"),
        "raw path leaked into logs"
    );
}
