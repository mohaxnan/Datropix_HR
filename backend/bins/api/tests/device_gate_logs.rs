//! T-0242 slice 3: phone requests (a first bind, a refusal by the gate, a binding request and a malformed key) write
//! neither the device key nor its stored hash into the logs. Own test file: tracing caches callsite interest per
//! process, so log capture must not share a binary with parallel tests. Synthetic data and keys only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::fmt::Write as _;
use std::sync::Arc;

use access::{Caller, DefaultRole, RoleAccess};
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{capture_logs, send};
use db::testing::TestDb;
use identity::testing::{FakeKeycloak, WEB_ORIGIN};
use identity::{Identity, crypto};
use kernel::SystemClock;
use serde_json::{Value, json};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;

/// Two synthetic keys (base64url, no padding, 32 bytes) and a malformed one.
const BOUND_KEY: &str = "QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI";
const OTHER_KEY: &str = "Q0NDQ0NDQ0NDQ0NDQ0NDQ0NDQ0NDQ0NDQ0NDQ0NDQ0M";
const MALFORMED_KEY: &str = "zzzz-zzzz-zzzz-zzzz-zzzz";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

#[tokio::test]
async fn phone_requests_log_no_device_key() {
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
    let owner =
        access::testing::member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner)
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
         VALUES ($1, 'DL1', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $2) \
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
    tenancy::settings::update_settings(
        db.app_user(),
        &Caller {
            principal: owner,
            access: &ACCESS,
        },
        &audit::RequestMeta::default(),
        &[tenancy::settings::SettingChange {
            key: tenancy::settings::DEVICE_BINDING_MODE.into(),
            value: Some(json!("BLOCK_APP")),
        }],
    )
    .await
    .unwrap();
    let token = crypto::random_token().unwrap();
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, tenant_id, expires_at, mfa_verified, client_kind)
         VALUES ($1, $2, $3, now() + interval '1 hour', true, 'MOBILE_APP')",
    )
    .bind(crypto::sha256(token.as_bytes()).as_slice())
    .bind(principal.user_id.as_uuid())
    .bind(tenant.tenant_id.as_uuid())
    .execute(db.migrator())
    .await
    .unwrap();
    let cookie = format!("{}={token}", identity::SESSION_COOKIE);
    let csrf = crypto::csrf_token_for(&token);
    let call = |method: Method, uri: &str, key: &str, body: &Value| {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ORIGIN, WEB_ORIGIN)
            .header(header::COOKIE, &cookie)
            .header(identity::CSRF_HEADER, &csrf)
            .header("X-Device-Key", key)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let binding = json!({"label": "Synthetic phone", "platform": "ANDROID"});

    let (logs, _guard) = capture_logs();
    // First bind (200), the gate's refusal of another phone (403), a malformed key on the binding request (400),
    // then the binding request of the other phone (201).
    let response = send(
        app.clone(),
        call(Method::GET, "/v1/me/devices", BOUND_KEY, &Value::Null),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = send(
        app.clone(),
        call(Method::GET, "/v1/me/punch-status", OTHER_KEY, &Value::Null),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let response = send(
        app.clone(),
        call(
            Method::POST,
            "/v1/me/devices/binding-requests",
            MALFORMED_KEY,
            &binding,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let response = send(
        app.clone(),
        call(
            Method::POST,
            "/v1/me/devices/binding-requests",
            OTHER_KEY,
            &binding,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let text = logs.text();
    assert!(!text.is_empty(), "the requests were logged");
    let mut secrets = vec![
        BOUND_KEY.to_owned(),
        OTHER_KEY.to_owned(),
        MALFORMED_KEY.to_owned(),
    ];
    for key in [BOUND_KEY, OTHER_KEY] {
        let hash = attendance::devices::DeviceKey::parse(key)
            .unwrap()
            .hash_in(*tenant.tenant_id.as_uuid());
        secrets.push(hex(&hash));
        // A part of the hash, too (a truncated hex print).
        secrets.push(hex(&hash[..8]));
    }
    for secret in &secrets {
        assert!(
            !text.contains(secret.as_str()),
            "a device key or its hash in the logs"
        );
    }
    db.drop_database().await;
}
