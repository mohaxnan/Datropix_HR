//! HTTP behavior of the API skeleton: health, request IDs, error format, OpenAPI, logging.

mod common;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::get;
use common::{get as get_request, json_body, send};

const REQUEST_ID_HEADER: &str = api::middleware::REQUEST_ID_HEADER;

#[tokio::test]
async fn health_returns_200_json() {
    let response = send(api::build_router(), get_request("/health")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    let body = json_body(response).await;
    assert_eq!(body["status"], "OK");
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn generates_a_request_id_when_none_is_sent() {
    let response = send(api::build_router(), get_request("/health")).await;
    let id = response.headers()[REQUEST_ID_HEADER].to_str().unwrap();
    assert!(
        uuid::Uuid::parse_str(id).is_ok(),
        "expected a generated UUID, got {id}"
    );
}

#[tokio::test]
async fn echoes_a_safe_client_request_id_and_replaces_an_unsafe_one() {
    let safe = Request::get("/health")
        .header(REQUEST_ID_HEADER, "client-abc_1")
        .body(Body::empty())
        .unwrap();
    let response = send(api::build_router(), safe).await;
    assert_eq!(response.headers()[REQUEST_ID_HEADER], "client-abc_1");

    let unsafe_id = "x".repeat(65);
    let request = Request::get("/health")
        .header(REQUEST_ID_HEADER, &unsafe_id)
        .body(Body::empty())
        .unwrap();
    let response = send(api::build_router(), request).await;
    assert_ne!(response.headers()[REQUEST_ID_HEADER], unsafe_id.as_str());
}

#[tokio::test]
async fn unknown_path_uses_the_standard_error_format() {
    let request = Request::get("/no/such/path")
        .header(REQUEST_ID_HEADER, "req-404")
        .body(Body::empty())
        .unwrap();
    let response = send(api::build_router(), request).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    let body = json_body(response).await;
    assert_eq!(
        body,
        serde_json::json!({
            "error": {
                "code": "NOT_FOUND",
                "message": "The requested resource was not found.",
                "request_id": "req-404",
                "details": []
            }
        })
    );
}

#[tokio::test]
async fn wrong_method_uses_the_standard_error_format() {
    let request = Request::post("/health").body(Body::empty()).unwrap();
    let response = send(api::build_router(), request).await;
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    let body = json_body(response).await;
    assert_eq!(body["error"]["code"], "METHOD_NOT_ALLOWED");
    assert!(body["error"]["request_id"].is_string());
}

#[tokio::test]
#[allow(clippy::disallowed_methods)] // A probe route for the middleware, not an API route.
async fn handler_panic_becomes_a_500_in_the_standard_format() {
    async fn boom() -> &'static str {
        panic!("synthetic failure")
    }
    let router = api::middleware::apply(Router::new().route("/boom", get(boom)));
    let request = Request::get("/boom")
        .header(REQUEST_ID_HEADER, "req-500")
        .body(Body::empty())
        .unwrap();
    let response = send(router, request).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.headers()[REQUEST_ID_HEADER], "req-500");
    let body = json_body(response).await;
    assert_eq!(body["error"]["code"], "INTERNAL");
    assert_eq!(body["error"]["request_id"], "req-500");
}

#[tokio::test]
async fn serves_the_generated_openapi_document() {
    let response = send(api::build_router(), get_request("/openapi.json")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let doc = json_body(response).await;
    assert!(
        doc["openapi"].as_str().unwrap().starts_with("3."),
        "openapi version: {}",
        doc["openapi"]
    );
    assert_eq!(doc["info"]["title"], "Datropix HR API");
    assert_eq!(doc["paths"]["/health"]["get"]["operationId"], "getHealth");
    assert!(doc["paths"]["/openapi.json"]["get"].is_object());
    for schema in [
        "HealthResponse",
        "ErrorResponse",
        "ErrorBody",
        "ErrorCode",
        "FieldError",
    ] {
        assert!(
            doc["components"]["schemas"][schema].is_object(),
            "missing schema {schema}"
        );
    }
}
