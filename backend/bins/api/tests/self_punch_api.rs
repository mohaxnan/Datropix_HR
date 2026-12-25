//! T-0242 slice 2 through the real router, session layer and PostgreSQL: the CSRF check stays on both POSTs, the
//! `Idempotency-Key` header is required, the body cannot name an employee, the session (never the body) decides the
//! channel, a refusal is a 422 with its own body, and attempts are limited per membership. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;

use access::{DefaultRole, Principal};
use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use common::{json_body, send};
use db::testing::TestDb;
use identity::testing::{FakeKeycloak, WEB_ORIGIN};
use identity::{Identity, crypto};
use kernel::SystemClock;
use serde_json::{Value, json};
use uuid::Uuid;

struct Env {
    db: TestDb,
    _kc: FakeKeycloak,
    app: Router,
}

impl Env {
    async fn new() -> Self {
        let db = TestDb::create().await;
        let kc = FakeKeycloak::start().await;
        let identity =
            Identity::new(kc.config(), db.app_user().clone(), Arc::new(SystemClock)).unwrap();
        let app = api::build_router_with_identity(
            db.app_user().clone(),
            Arc::new(identity),
            api::throttle::SignInThrottle::new(0),
        );
        Env { db, _kc: kc, app }
    }

    /// An employee of a new company with his own employee record (linked), and a session of `client_kind`.
    async fn employee_session(&self, client_kind: &str) -> (Principal, String) {
        let tenant = access::testing::tenant_with_roles(
            self.db.migrator(),
            self.db.app_user(),
            &api::routes::PERMISSION_REGISTRY,
        )
        .await;
        let principal = access::testing::member_with_role(
            self.db.migrator(),
            self.db.app_user(),
            tenant,
            DefaultRole::Employee,
        )
        .await;
        let mut tx = self.db.app_user().begin_tenant(&tenant).await.unwrap();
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
             VALUES ($1, $2, $3, now() + interval '1 hour', true, $4)",
        )
        .bind(crypto::sha256(token.as_bytes()).as_slice())
        .bind(principal.user_id.as_uuid())
        .bind(tenant.tenant_id.as_uuid())
        .bind(client_kind)
        .execute(self.db.migrator())
        .await
        .unwrap();
        (principal, token)
    }

    async fn call(&self, request: Request<Body>) -> Response<Body> {
        send(self.app.clone(), request).await
    }
}

fn cookie(token: &str) -> String {
    format!("{}={token}", identity::SESSION_COOKIE)
}

/// A POST with the session cookie and Origin; the CSRF token and `Idempotency-Key` only when given.
fn post(uri: &str, body: &Value, token: &str, csrf: bool, key: Option<&str>) -> Request<Body> {
    let mut request = Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, WEB_ORIGIN)
        .header(header::COOKIE, cookie(token));
    if csrf {
        request = request.header(identity::CSRF_HEADER, crypto::csrf_token_for(token));
    }
    if let Some(key) = key {
        request = request.header("Idempotency-Key", key);
    }
    request.body(Body::from(body.to_string())).unwrap()
}

fn get(uri: &str, token: &str) -> Request<Body> {
    Request::get(uri)
        .header(header::COOKIE, cookie(token))
        .body(Body::empty())
        .unwrap()
}

fn punch(channel: &str) -> Value {
    json!({
        "direction": "IN",
        "channel": channel,
        "position": {
            "latitude": "24.7136",
            "longitude": "46.6753",
            "accuracy_m": 12,
            "captured_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        }
    })
}

fn new_key() -> String {
    Uuid::now_v7().to_string()
}

async fn status_and_body(response: Response<Body>) -> (StatusCode, Value) {
    let status = response.status();
    (status, json_body(response).await)
}

const PUNCHES: &str = "/v1/me/punches";
const ACK: &str = "/v1/me/privacy-notices/time.self_punch/acknowledgements";

#[tokio::test]
async fn a_web_session_keeps_csrf_needs_a_key_and_decides_the_channel() {
    let env = Env::new().await;
    let (_, token) = env.employee_session("WEB").await;

    // Both POSTs keep the CSRF check (no exemption).
    let response = env
        .call(post(
            PUNCHES,
            &punch("WEB"),
            &token,
            false,
            Some(&new_key()),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let response = env
        .call(post(
            ACK,
            &json!({"version": "0123456789abcdef", "channel": "WEB"}),
            &token,
            false,
            None,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // The body cannot name an employee or an instant; the 400 names no value.
    let employee_id = Uuid::now_v7().to_string();
    let mut naming = punch("WEB");
    naming["employee_id"] = json!(employee_id);
    let (status, body) = status_and_body(
        env.call(post(PUNCHES, &naming, &token, true, Some(&new_key())))
            .await,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!body.to_string().contains(&employee_id), "{body}");

    // The Idempotency-Key header: required, a uuid.
    let (status, body) = status_and_body(
        env.call(post(PUNCHES, &punch("WEB"), &token, true, None))
            .await,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["details"][0]["field"], "idempotency_key");
    assert_eq!(body["error"]["details"][0]["code"], "REQUIRED");
    let (status, body) = status_and_body(
        env.call(post(
            PUNCHES,
            &punch("WEB"),
            &token,
            true,
            Some("not-a-uuid"),
        ))
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["details"][0]["code"], "INVALID_VALUE");

    // The body's channel must be the session's: a web session claiming the phone is refused.
    let (status, body) = status_and_body(
        env.call(post(
            PUNCHES,
            &punch("MOBILE"),
            &token,
            true,
            Some(&new_key()),
        ))
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "CHANNEL_NOT_ALLOWED");

    // A good request while the company has not switched self-punch on: 422 SELF_PUNCH_OFF, nothing stored.
    let (status, body) = status_and_body(
        env.call(post(PUNCHES, &punch("WEB"), &token, true, Some(&new_key())))
            .await,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "SELF_PUNCH_OFF");
    assert_eq!(body["nearest"], Value::Null);
    assert!(body["message"].as_str().is_some_and(|m| !m.is_empty()));
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM time_punches")
        .fetch_one(env.db.migrator())
        .await
        .unwrap();
    assert_eq!(stored, 0);

    // His screen: the session's channel, self-punch off, the notice not yet acknowledged.
    let (status, body) = status_and_body(env.call(get("/v1/me/punch-status", &token)).await).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["session_channel"], "WEB");
    assert_eq!(body["enabled"], false);
    assert_eq!(body["notice"]["acknowledged"], false);
    let version = body["notice"]["version"].as_str().unwrap().to_owned();

    // The acknowledgement: an unknown notice is 404, another channel than the session's 400, then 201.
    let response = env
        .call(post(
            "/v1/me/privacy-notices/some.other_notice/acknowledgements",
            &json!({"version": version, "channel": "WEB"}),
            &token,
            true,
            None,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let (status, body) = status_and_body(
        env.call(post(
            ACK,
            &json!({"version": version, "channel": "MOBILE"}),
            &token,
            true,
            None,
        ))
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["details"][0]["code"], "NOT_SESSION_CHANNEL");
    let (status, body) = status_and_body(
        env.call(post(
            ACK,
            &json!({"version": version, "channel": "WEB"}),
            &token,
            true,
            None,
        ))
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["acknowledged"], true);

    // Attempts are limited per membership: four were counted above (two 400 + two 422); the seventh is 429.
    for _ in 0..2 {
        let response = env
            .call(post(PUNCHES, &punch("WEB"), &token, true, Some(&new_key())))
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
    let response = env
        .call(post(PUNCHES, &punch("WEB"), &token, true, Some(&new_key())))
        .await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    env.db.drop_database().await;
}

#[tokio::test]
async fn a_phone_session_punches_on_the_phone_channel_only() {
    let env = Env::new().await;
    let (_, token) = env.employee_session("MOBILE_APP").await;
    // Since slice 3 a phone session reaches the company rules (here: self-punch off); claiming the web is refused.
    for (channel, code) in [("MOBILE", "SELF_PUNCH_OFF"), ("WEB", "CHANNEL_NOT_ALLOWED")] {
        let (status, body) = status_and_body(
            env.call(post(
                PUNCHES,
                &punch(channel),
                &token,
                true,
                Some(&new_key()),
            ))
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{channel}");
        assert_eq!(body["code"], code, "{channel}");
    }
    let (status, body) = status_and_body(env.call(get("/v1/me/punch-status", &token)).await).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["session_channel"], "MOBILE");
    env.db.drop_database().await;
}

#[tokio::test]
async fn only_hr_reads_a_kept_position() {
    let env = Env::new().await;
    let (_, token) = env.employee_session("WEB").await;
    let response = env
        .call(get(
            &format!("/v1/time/punches/{}/position", Uuid::now_v7()),
            &token,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    env.db.drop_database().await;
}
