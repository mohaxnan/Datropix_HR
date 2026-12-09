//! T-0035: `GET /health` checks the database. Real PostgreSQL (db test harness: one throwaway
//! database per test, logged in as the real `app_user` role).

mod common;

use axum::http::{StatusCode, header};
use common::{get, json_body, send};
use db::testing::TestDb;
use db::{Database, DbConfig, roles};

#[tokio::test]
async fn health_is_200_when_the_database_answers() {
    let test_db = TestDb::create().await;
    let response = send(
        api::build_router(test_db.app_user().clone()),
        get("/health"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    assert_eq!(
        json_body(response).await,
        serde_json::json!({
            "status": "OK",
            "version": api::build_info::APP_VERSION,
            "database": "OK"
        })
    );
    test_db.drop_database().await;
}

#[tokio::test]
async fn health_turns_503_when_the_database_goes_away() {
    let test_db = TestDb::create().await;
    // The api's own pool, logged in as app_user exactly like production (lazy, as in main.rs).
    let mut config = DbConfig::new(test_db.url_as(roles::USER)).unwrap();
    config.acquire_timeout = std::time::Duration::from_secs(1);
    let database = Database::connect_lazy(&config);
    let router = api::build_router(database);

    let up = send(router.clone(), get("/health")).await;
    assert_eq!(up.status(), StatusCode::OK);

    // FORCE terminates the pool's connections; reconnecting then fails (no such database).
    let name = test_db.name().to_owned();
    test_db.drop_database().await;

    let down = send(router, get("/health")).await;
    assert_unavailable_without_detail(down, &[&name, roles::USER, "127.0.0.1", "localhost"]).await;
}

#[tokio::test]
async fn health_is_503_when_the_database_is_unreachable() {
    let response = send(common::app(), get("/health")).await;
    assert_unavailable_without_detail(
        response,
        &["127.0.0.1", "unreachable", "unused", "app_user"],
    )
    .await;
}

async fn assert_unavailable_without_detail(
    response: axum::http::Response<axum::body::Body>,
    must_not_contain: &[&str],
) {
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = json_body(response).await;
    assert_eq!(body["error"]["code"], "SERVICE_UNAVAILABLE");
    assert_eq!(
        body["error"]["details"],
        serde_json::json!([{"field": "database", "code": "UNAVAILABLE"}])
    );
    let text = body.to_string();
    for secret in must_not_contain {
        assert!(!text.contains(secret), "response leaks {secret}: {text}");
    }
}
