//! Extractor rejections (T-0008 review #1): every bad JSON body, content type, oversize body,
//! path or query value answers in the standard error format and never echoes the input.

// Probe routers test extractors in isolation; they are not API routes (T-0031 route lint).
#![allow(clippy::disallowed_methods)]

mod common;

use api::extract::{ApiJson, ApiPath, ApiQuery};
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use axum::routing::{get, post};
use common::send;
use http_body_util::BodyExt;
use serde::Deserialize;

/// Synthetic value shaped like a national ID (not a real person's).
const FAKE_ID: &str = "1000000001";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct Payload {
    n: u64,
    name: String,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct Params {
    employee_id: u64,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct Paging {
    page: u32,
}

fn router() -> Router {
    async fn create(ApiJson(_): ApiJson<Payload>) -> StatusCode {
        StatusCode::NO_CONTENT
    }
    async fn show(ApiPath(_): ApiPath<Params>) -> StatusCode {
        StatusCode::NO_CONTENT
    }
    async fn list(ApiQuery(_): ApiQuery<Paging>) -> StatusCode {
        StatusCode::NO_CONTENT
    }
    api::middleware::apply(
        Router::new()
            .route("/probe", post(create).get(list))
            .route("/probe/{employee_id}", get(show)),
    )
}

#[allow(clippy::unwrap_used)] // Test helper: a failure here is a test failure.
fn post_json(body: impl Into<Body>) -> Request<Body> {
    Request::post("/probe")
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.into())
        .unwrap()
}

/// Asserts the standard error shape and that `FAKE_ID` is nowhere in the body. Returns the body.
#[allow(clippy::unwrap_used)] // Test helper: a failure here is a test failure.
async fn standard_error(response: Response, status: StatusCode, code: &str) -> serde_json::Value {
    assert_eq!(response.status(), status);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(!text.contains(FAKE_ID), "input echoed back: {text}");
    let body: serde_json::Value = serde_json::from_str(&text).unwrap();
    let error = &body["error"];
    assert_eq!(error["code"], code, "{text}");
    assert!(error["message"].is_string(), "{text}");
    assert!(error["request_id"].is_string(), "{text}");
    assert!(error["details"].is_array(), "{text}");
    body
}

#[tokio::test]
async fn ok_requests_pass_through() {
    let response = send(router(), post_json(r#"{"n":1,"name":"x"}"#)).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let response = send(
        router(),
        Request::get("/probe/42").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let response = send(
        router(),
        Request::get("/probe?page=2").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn wrong_json_type_names_the_field_not_the_value() {
    let body = format!(r#"{{"n":"{FAKE_ID}","name":"x"}}"#);
    let response = send(router(), post_json(body)).await;
    let body = standard_error(response, StatusCode::BAD_REQUEST, "VALIDATION_FAILED").await;
    assert_eq!(
        body["error"]["details"],
        serde_json::json!([{"field": "n", "code": "INVALID_VALUE"}])
    );
}

#[tokio::test]
async fn malformed_json_is_invalid_json() {
    let response = send(router(), post_json(format!(r#"{{"n":{FAKE_ID}"#))).await;
    let body = standard_error(response, StatusCode::BAD_REQUEST, "VALIDATION_FAILED").await;
    assert_eq!(
        body["error"]["details"],
        serde_json::json!([{"field": "body", "code": "INVALID_JSON"}])
    );
}

#[tokio::test]
async fn missing_field_is_named() {
    let response = send(router(), post_json(format!(r#"{{"n":{FAKE_ID}}}"#))).await;
    let body = standard_error(response, StatusCode::BAD_REQUEST, "VALIDATION_FAILED").await;
    assert_eq!(
        body["error"]["details"],
        serde_json::json!([{"field": "name", "code": "MISSING_FIELD"}])
    );
}

#[tokio::test]
async fn unknown_client_key_is_never_echoed() {
    let body = format!(r#"{{"n":1,"name":"x","{FAKE_ID}":true}}"#);
    let response = send(router(), post_json(body)).await;
    let body = standard_error(response, StatusCode::BAD_REQUEST, "VALIDATION_FAILED").await;
    assert_eq!(
        body["error"]["details"],
        serde_json::json!([{"field": "body", "code": "UNKNOWN_FIELD"}])
    );
}

#[tokio::test]
async fn missing_content_type_is_unsupported_media_type() {
    let request = Request::post("/probe")
        .body(Body::from(format!(r#"{{"n":{FAKE_ID},"name":"x"}}"#)))
        .unwrap();
    let response = send(router(), request).await;
    standard_error(
        response,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "UNSUPPORTED_MEDIA_TYPE",
    )
    .await;
}

#[tokio::test]
async fn oversize_body_is_payload_too_large() {
    // axum's default body limit is 2 MiB; send a bit more, full of the synthetic ID.
    let filler = FAKE_ID.repeat(2 * 1024 * 1024 / FAKE_ID.len() + 1024);
    let response = send(
        router(),
        post_json(format!(r#"{{"n":1,"name":"{filler}"}}"#)),
    )
    .await;
    standard_error(response, StatusCode::PAYLOAD_TOO_LARGE, "PAYLOAD_TOO_LARGE").await;
}

#[tokio::test]
async fn bad_path_parameter_names_the_parameter_not_the_value() {
    let request = Request::get(format!("/probe/{FAKE_ID}x"))
        .body(Body::empty())
        .unwrap();
    let response = send(router(), request).await;
    let body = standard_error(response, StatusCode::BAD_REQUEST, "VALIDATION_FAILED").await;
    assert_eq!(
        body["error"]["details"],
        serde_json::json!([{"field": "employee_id", "code": "INVALID_VALUE"}])
    );
}

#[tokio::test]
async fn bad_query_value_is_rejected_without_echo() {
    let request = Request::get(format!("/probe?page={FAKE_ID}x"))
        .body(Body::empty())
        .unwrap();
    let response = send(router(), request).await;
    let body = standard_error(response, StatusCode::BAD_REQUEST, "VALIDATION_FAILED").await;
    assert_eq!(
        body["error"]["details"],
        serde_json::json!([{"field": "query", "code": "INVALID_VALUE"}])
    );
}

#[tokio::test]
async fn missing_query_parameter_is_named() {
    let request = Request::get(format!("/probe?other={FAKE_ID}"))
        .body(Body::empty())
        .unwrap();
    let response = send(router(), request).await;
    let body = standard_error(response, StatusCode::BAD_REQUEST, "VALIDATION_FAILED").await;
    assert_eq!(
        body["error"]["details"],
        serde_json::json!([{"field": "page", "code": "MISSING_FIELD"}])
    );
}
