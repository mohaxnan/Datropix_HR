//! T-0031: a route cannot be served without being in /openapi.json, and every documented
//! operation is served.

mod common;

use api::routes::DocumentedOperations;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use common::{json_body, send};

#[tokio::test]
async fn an_undocumented_route_fails_instead_of_being_served() {
    // Deliberately bypasses `routes!` (clippy forbids this outside tests) to prove the runtime
    // guard: the route is matched but answers 500, so any test touching it fails CI.
    #[allow(clippy::disallowed_methods)]
    let routes = api::routes::documented().route(
        "/v1/undocumented",
        axum::routing::get(|| async { "should never be served" }),
    );
    let router =
        api::middleware::apply(api::routes::finish(routes, common::unreachable_database()));

    let response = send(router.clone(), common::get("/v1/undocumented")).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let body = json_body(response).await;
    assert_eq!(body["error"]["code"], "INTERNAL");

    // The documented routes of the same router still work.
    let response = send(router, common::get("/openapi.json")).await;
    assert_eq!(response.status(), StatusCode::OK);
}

/// The route list has to fit half the stack of a test thread (2 MiB), so that it is this test that
/// stops when a group of routes got too long, and not an unrelated one (T-0170). An overflow aborts the
/// process and prints the name of the thread.
#[test]
fn the_route_list_needs_little_stack() {
    std::thread::Builder::new()
        .name("routes::documented() needs more than 1 MiB: split its longest group".to_owned())
        .stack_size(1024 * 1024)
        .spawn(|| drop(api::routes::documented()))
        .unwrap()
        .join()
        .unwrap();
}

#[tokio::test]
async fn every_documented_operation_is_served() {
    let document = api::openapi::document();
    let operations = DocumentedOperations::of(&document);
    assert!(operations.len() >= 2, "health + openapi.json at least");
    for (method, path) in operations.iter() {
        // Path parameters get a placeholder; a handler may then answer 400 or 404, but never
        // the router's 405, and a parameterless path never the router's 404. No database here,
        // so /health answers its documented 503.
        let uri = path
            .split('/')
            .map(|segment| {
                if segment.starts_with('{') {
                    "0"
                } else {
                    segment
                }
            })
            .collect::<Vec<_>>()
            .join("/");
        let request = Request::builder()
            .method(method.clone())
            .uri(&uri)
            .body(Body::empty())
            .unwrap();
        let status = send(common::app(), request).await.status();
        assert_ne!(status, StatusCode::METHOD_NOT_ALLOWED, "{method} {path}");
        assert_ne!(status, StatusCode::INTERNAL_SERVER_ERROR, "{method} {path}");
        if !path.contains('{') {
            assert_ne!(status, StatusCode::NOT_FOUND, "{method} {path}");
        }
    }
}

#[tokio::test]
async fn served_document_equals_the_dumped_document() {
    // GET /openapi.json and the `dump-openapi` bin (used by the contract check) must agree.
    let response = send(common::app(), common::get("/openapi.json")).await;
    let served = json_body(response).await;
    let dumped = serde_json::to_value(api::openapi::document()).unwrap();
    assert_eq!(served, dumped);
}

#[test]
fn head_is_covered_by_get() {
    let operations = DocumentedOperations::of(&api::openapi::document());
    assert!(operations.contains(&Method::GET, "/health"));
    assert!(operations.contains(&Method::HEAD, "/health"));
    assert!(!operations.contains(&Method::POST, "/health"));
    assert!(!operations.contains(&Method::GET, "/v1/undocumented"));
}
