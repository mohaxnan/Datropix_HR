//! T-0242 slice 2: self-punch requests (a refusal with a position, a rejected body, a missing key and the screen)
//! write no coordinate into the logs. Own test file: tracing caches callsite interest per process, so log capture
//! must not share a binary with parallel tests. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;

use access::DefaultRole;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::{capture_logs, send};
use db::testing::TestDb;
use identity::testing::{FakeKeycloak, WEB_ORIGIN};
use identity::{Identity, crypto};
use kernel::SystemClock;
use serde_json::{Value, json};
use uuid::Uuid;

/// Synthetic coordinates with digits that appear nowhere else in a request.
const LATITUDE: &str = "24.718293";
const LONGITUDE: &str = "46.671829";

#[tokio::test]
async fn self_punch_requests_log_no_coordinates() {
    let db = TestDb::create().await;
    let kc = FakeKeycloak::start().await;
    let identity =
        Identity::new(kc.config(), db.app_user().clone(), Arc::new(SystemClock)).unwrap();
    let app = api::build_router_with_identity(
        db.app_user().clone(),
        Arc::new(identity),
        api::throttle::SignInThrottle::new(0),
    );
    let tenant = access::testing::tenant_with_roles(
        db.migrator(),
        db.app_user(),
        &api::routes::PERMISSION_REGISTRY,
    )
    .await;
    let principal = access::testing::member_with_role(
        db.migrator(),
        db.app_user(),
        tenant,
        DefaultRole::Employee,
    )
    .await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'SP1', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $2) \
         RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    people::directory::seed_user_link(&mut tx, employee, principal.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let token = crypto::random_token().unwrap();
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, tenant_id, expires_at, mfa_verified, client_kind)
         VALUES ($1, $2, $3, now() + interval '1 hour', true, 'WEB')",
    )
    .bind(crypto::sha256(token.as_bytes()).as_slice())
    .bind(principal.user_id.as_uuid())
    .bind(tenant.tenant_id.as_uuid())
    .execute(db.migrator())
    .await
    .unwrap();
    let cookie = format!("{}={token}", identity::SESSION_COOKIE);
    let csrf = crypto::csrf_token_for(&token);
    let post = |body: &Value, key: Option<String>| {
        let mut request = Request::post("/v1/me/punches")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ORIGIN, WEB_ORIGIN)
            .header(header::COOKIE, &cookie)
            .header(identity::CSRF_HEADER, &csrf);
        if let Some(key) = key {
            request = request.header("Idempotency-Key", key);
        }
        request.body(Body::from(body.to_string())).unwrap()
    };
    let punch = json!({
        "direction": "IN",
        "channel": "WEB",
        "position": {
            "latitude": LATITUDE,
            "longitude": LONGITUDE,
            "accuracy_m": 12,
            "captured_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        }
    });

    let (logs, _guard) = capture_logs();
    // 422 (self-punch is off), 400 (no key), 400 (an unknown field next to the position), 422 (out-of-range
    // latitude), then the screen.
    let response = send(app.clone(), post(&punch, Some(Uuid::now_v7().to_string()))).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let response = send(app.clone(), post(&punch, None)).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let mut unknown = punch.clone();
    unknown["position"]["altitude"] = json!(LATITUDE);
    let response = send(
        app.clone(),
        post(&unknown, Some(Uuid::now_v7().to_string())),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let mut wrong = punch.clone();
    wrong["position"]["latitude"] = json!("124.718293");
    let response = send(app.clone(), post(&wrong, Some(Uuid::now_v7().to_string()))).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let response = send(
        app.clone(),
        Request::get("/v1/me/punch-status")
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let text = logs.text();
    assert!(!text.is_empty(), "the requests were logged");
    for secret in ["24.718", "46.671", "718293", "671829"] {
        assert!(!text.contains(secret), "a coordinate in the logs: {secret}");
    }
    db.drop_database().await;
}
