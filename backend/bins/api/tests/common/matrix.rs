//! The permission-matrix harness (spec platform-core §12 "every role × every endpoint", T-0040
//! AC-U2). Reused by every module's route tests:
//!
//! 1. describe each endpoint as a [`Case`]: method, route template (as in the OpenAPI document), a
//!    concrete request, and the roles that must be allowed;
//! 2. [`assert_covers_every_operation`]: the table lists EVERY documented operation (a new
//!    endpoint without a row fails the build's tests);
//! 3. [`check`] sends the request as a member of each default role (and as callers that must be
//!    refused everywhere) through the REAL router + [`access::RoleAccess`] + PostgreSQL, and
//!    asserts: allowed → 2xx (each case's request must fully succeed); not allowed → 403 FORBIDDEN.
//!
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use access::Principal;
use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use serde_json::Value;

use super::{json_body, send};

/// One endpoint of the matrix.
#[derive(Debug, Clone)]
pub struct Case {
    pub method: &'static str,
    /// The route template exactly as in the OpenAPI document, e.g. `/v1/access/users/{membership_id}/roles`.
    pub template: &'static str,
    /// The concrete URI to call (ids of the subject's own tenant).
    pub uri: String,
    /// A body that passes every extractor, so the request reaches the service.
    pub body: Option<Value>,
    /// Role codes that must be allowed; every other caller must get 403.
    pub allowed: &'static [&'static str],
}

/// The full app (real middleware, real `RoleAccess`) acting as `principal`. Plays the session
/// middleware of identity (T-0093): it inserts the principal authentication will insert.
pub fn app_as(database: db::Database, principal: Principal) -> Router {
    // With a test keyring: the people endpoints read and write encrypted identity numbers (T-0117).
    let keyring = std::sync::Arc::new(secrets::Keyring::new(std::sync::Arc::new(
        secrets::LocalKek::for_tests(3),
    )));
    api::build_router_with_keyring(database, std::sync::Arc::new(access::RoleAccess), keyring)
        .layer(axum::middleware::from_fn(
            move |mut request: Request, next: Next| async move {
                request.extensions_mut().insert(principal);
                next.run(request).await
            },
        ))
}

pub fn request(method: &str, uri: &str, body: Option<&Value>) -> Request<Body> {
    let builder = Request::builder()
        .method(Method::from_bytes(method.as_bytes()).unwrap())
        .uri(uri);
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    }
}

/// Every operation of the OpenAPI document except `public` ones (no authentication) must have
/// exactly one row in `cases`.
pub fn assert_covers_every_operation(cases: &[Case], public: &[(&str, &str)]) {
    let document = serde_json::to_value(api::openapi::document()).unwrap();
    let mut documented = BTreeSet::new();
    for (path, item) in document["paths"].as_object().unwrap() {
        for method in item.as_object().unwrap().keys() {
            documented.insert((method.to_ascii_uppercase(), path.clone()));
        }
    }
    for (method, path) in public {
        assert!(
            documented.remove(&((*method).to_owned(), (*path).to_owned())),
            "public operation {method} {path} is not documented"
        );
    }
    let mut listed = BTreeSet::new();
    for case in cases {
        assert!(
            listed.insert((case.method.to_owned(), case.template.to_owned())),
            "{} {} is listed twice",
            case.method,
            case.template
        );
    }
    let missing: Vec<_> = documented.difference(&listed).collect();
    let unknown: Vec<_> = listed.difference(&documented).collect();
    assert!(
        missing.is_empty() && unknown.is_empty(),
        "permission matrix out of date: missing {missing:?}, not documented {unknown:?}"
    );
}

/// Sends `case` as `principal` (label `who`, for messages) and asserts the verdict.
pub async fn check(
    database: &db::Database,
    who: &str,
    principal: Principal,
    case: &Case,
    allowed: bool,
) {
    let response = send(
        app_as(database.clone(), principal),
        request(case.method, &case.uri, case.body.as_ref()),
    )
    .await;
    let status = response.status();
    if allowed {
        // 2xx only: a 400/404/409 would mean the request never proved the permission check passed.
        assert!(
            status.is_success(),
            "{who} must be allowed {} {} but got {status}: {}",
            case.method,
            case.uri,
            json_body(response).await
        );
    } else {
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "{who} must be refused {} {}",
            case.method,
            case.uri
        );
        assert_eq!(json_body(response).await["error"]["code"], "FORBIDDEN");
    }
}

/// The caller holds the right for other people: a record out of his reach answers like an unknown one.
pub async fn check_hidden(database: &db::Database, who: &str, principal: Principal, case: &Case) {
    let response = send(
        app_as(database.clone(), principal),
        request(case.method, &case.uri, case.body.as_ref()),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::NOT_FOUND,
        "{who} must not see {} {}",
        case.method,
        case.uri
    );
}
