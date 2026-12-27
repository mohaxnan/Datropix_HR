//! T-0242 slice 3 through the real router, session layer, device gate and PostgreSQL: the gate is keyed on the
//! session's client kind (a phone that drops its key is not "web"), `BLOCK_APP` refuses every documented route of an
//! unbound phone except the allow-list (a route added later fails `every_route_but_the_allow_list_refuses_an_unbound_phone`
//! until it is refused or listed on purpose), `BLOCK_PUNCH` refuses only the punch, a browser is never bound, and a
//! refusal names nobody. Synthetic data and keys only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;

use access::{Caller, DefaultRole, Principal, RoleAccess};
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, Response, StatusCode, header};
use common::send;
use db::testing::TestDb;
use identity::testing::{FakeKeycloak, WEB_ORIGIN};
use identity::{Identity, crypto};
use kernel::{SystemClock, TenantContext};
use serde_json::{Value, json};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;

struct Env {
    db: TestDb,
    _kc: FakeKeycloak,
    app: Router,
    tenant: TenantContext,
    owner: Principal,
}

/// A synthetic phone key (base64url, no padding, 32 bytes): 42 times one letter, then `A` (no trailing bits).
fn key(n: u8) -> String {
    let letter = char::from(b'A' + n);
    format!("{}A", letter.to_string().repeat(42))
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
        let tenant = access::testing::tenant_with_roles(
            db.migrator(),
            db.app_user(),
            &api::routes::PERMISSION_REGISTRY,
        )
        .await;
        let owner = access::testing::member_with_role(
            db.migrator(),
            db.app_user(),
            tenant,
            DefaultRole::Owner,
        )
        .await;
        Env {
            db,
            _kc: kc,
            app,
            tenant,
            owner,
        }
    }

    /// An employee (own employee record, linked) and a session of `client_kind`.
    async fn employee_session(&self, code: &str, client_kind: &str) -> (Principal, Uuid, String) {
        let principal = access::testing::member_with_role(
            self.db.migrator(),
            self.db.app_user(),
            self.tenant,
            DefaultRole::Employee,
        )
        .await;
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let entity: Uuid = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let employee: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) \
             RETURNING id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        people::directory::seed_user_link(&mut tx, employee, principal.membership_id)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let token = self.session(&principal, client_kind).await;
        (principal, employee, token)
    }

    async fn session(&self, principal: &Principal, client_kind: &str) -> String {
        let token = crypto::random_token().unwrap();
        sqlx::query(
            "INSERT INTO sessions (token_hash, user_id, tenant_id, expires_at, mfa_verified, client_kind)
             VALUES ($1, $2, $3, now() + interval '1 hour', true, $4)",
        )
        .bind(crypto::sha256(token.as_bytes()).as_slice())
        .bind(principal.user_id.as_uuid())
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(client_kind)
        .execute(self.db.migrator())
        .await
        .unwrap();
        token
    }

    async fn set(&self, key: &str, value: Value) {
        tenancy::settings::update_settings(
            self.db.app_user(),
            &Caller {
                principal: self.owner,
                access: &ACCESS,
            },
            &audit::RequestMeta::default(),
            &[tenancy::settings::SettingChange {
                key: key.into(),
                value: Some(value),
            }],
        )
        .await
        .unwrap();
    }

    async fn call(&self, request: Request<Body>) -> Response<Body> {
        send(self.app.clone(), request).await
    }

    /// Rows of the company (FORCE RLS: counted inside its tenant transaction).
    async fn devices(&self) -> i64 {
        let mut tx = db::testing::owner_tenant_tx(self.db.migrator(), &self.tenant)
            .await
            .unwrap();
        let count = sqlx::query_scalar("SELECT count(*) FROM time_devices")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        count
    }
}

/// A request with the session cookie, Origin and CSRF token; `X-Device-Key` only when given.
fn request(
    method: &Method,
    uri: &str,
    token: &str,
    device: Option<&str>,
    body: &Value,
) -> Request<Body> {
    let mut request = Request::builder()
        .method(method.clone())
        .uri(uri)
        .header(
            header::COOKIE,
            format!("{}={token}", identity::SESSION_COOKIE),
        )
        .header(header::ORIGIN, WEB_ORIGIN)
        .header(identity::CSRF_HEADER, crypto::csrf_token_for(token))
        .header(header::CONTENT_TYPE, "application/json")
        .header("Idempotency-Key", Uuid::now_v7().to_string());
    if let Some(device) = device {
        request = request.header("X-Device-Key", device);
    }
    request.body(Body::from(body.to_string())).unwrap()
}

async fn status_and_body(response: Response<Body>) -> (StatusCode, Value) {
    let status = response.status();
    let bytes = http_body_util::BodyExt::collect(response.into_body())
        .await
        .unwrap()
        .to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// The device refusal code of an answer, if it is one.
fn device_refusal(status: StatusCode, body: &Value) -> Option<String> {
    if status != StatusCode::FORBIDDEN {
        return None;
    }
    let code = body["error"]["details"][0]["code"].as_str()?;
    (body["error"]["details"][0]["field"] == "x_device_key").then(|| code.to_owned())
}

#[tokio::test]
async fn every_route_but_the_allow_list_refuses_an_unbound_phone() {
    let env = Env::new().await;
    env.set("time.device_binding.mode", json!("BLOCK_APP"))
        .await;
    let (_, _, token) = env.employee_session("DG1", "MOBILE_APP").await;
    // His first phone request binds key 1 (an allow-listed read).
    let (status, body) = status_and_body(
        env.call(request(
            &Method::GET,
            "/v1/me/devices",
            &token,
            Some(&key(1)),
            &Value::Null,
        ))
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["mode"], "BLOCK_APP");
    assert!(body["this_device_id"].is_string());

    // Now the same session without its key, with a malformed key and with another phone's key: not bound.
    let (_, document) = api::routes::documented().split_for_parts();
    let operations = api::routes::DocumentedOperations::of(&document);
    let allowed = api::middleware::DEVICE_GATE_ALLOWED;
    let mut refused = 0;
    for (method, template) in operations.iter() {
        let path: String = template
            .split('/')
            .map(|segment| {
                if segment.starts_with('{') {
                    Uuid::now_v7().to_string()
                } else {
                    segment.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("/");
        let listed = allowed
            .iter()
            .any(|(m, p)| method.as_str() == *m && template == p);
        if listed {
            // Not called here (sign-out would end the session); the other tests reach them unbound.
            continue;
        }
        let (status, body) = status_and_body(
            env.call(request(method, &path, &token, None, &json!({})))
                .await,
        )
        .await;
        assert_eq!(
            device_refusal(status, &body).as_deref(),
            Some("DEVICE_NOT_BOUND"),
            "{method} {template} answered {status} {body}: refuse it for an unbound phone or list it on purpose"
        );
        refused += 1;
    }
    assert!(refused > 100, "only {refused} routes walked");
    for device in [Some("not-a-key".to_owned()), Some(key(2))] {
        let (status, body) = status_and_body(
            env.call(request(
                &Method::GET,
                "/v1/me/punch-status",
                &token,
                device.as_deref(),
                &Value::Null,
            ))
            .await,
        )
        .await;
        assert_eq!(
            device_refusal(status, &body).as_deref(),
            Some("DEVICE_NOT_BOUND"),
            "{body}"
        );
    }
    // The bound phone passes.
    let response = env
        .call(request(
            &Method::GET,
            "/v1/me/punch-status",
            &token,
            Some(&key(1)),
            &Value::Null,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    env.db.drop_database().await;
}

#[tokio::test]
async fn block_punch_and_block_app_refuse_what_they_say_and_never_a_browser() {
    let env = Env::new().await;
    // Self-punch on, a phone-and-web policy for everybody: a punch that passes the device check is refused later (the
    // notice), never DEVICE_*.
    env.set("time.self_punch.enabled", json!(true)).await;
    let module = attendance::Attendance::new(
        env.db.app_user().clone(),
        Arc::new(SystemClock),
        Arc::new(leave::calendar::LeaveCalendar),
    );
    attendance::policies::manage::create(
        &module,
        &Caller {
            principal: env.owner,
            access: &ACCESS,
        },
        &audit::RequestMeta::default(),
        &attendance::policies::manage::TimePolicyInput {
            kind: attendance::policies::TimePolicyKind::PunchLocation,
            name: "Phones and browsers".into(),
            applies_to_all: true,
            org_unit_ids: Vec::new(),
            employee_ids: Vec::new(),
            group_ids: Vec::new(),
            overtime: None,
            excuse: None,
            punch_correction: None,
            punch_location: Some(attendance::punch_location::PunchLocationRules {
                mode: attendance::punch_location::PunchLocationMode::Anywhere,
                channels: vec![
                    attendance::punch_location::PunchChannel::Mobile,
                    attendance::punch_location::PunchChannel::Web,
                ],
                location_group_id: None,
                keep_outside_position: false,
            }),
            is_default: None,
            expected_version: None,
        },
    )
    .await
    .unwrap();
    let (phone_user, _, phone) = env.employee_session("DG2", "MOBILE_APP").await;
    let browser = env.session(&phone_user, "WEB").await;

    // A browser never binds, even when it sends a key.
    env.set("time.device_binding.mode", json!("BLOCK_APP"))
        .await;
    let response = env
        .call(request(
            &Method::GET,
            "/v1/me/punch-status",
            &browser,
            Some(&key(9)),
            &Value::Null,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(env.devices().await, 0);
    // The phone binds key 3 on its first request.
    let response = env
        .call(request(
            &Method::GET,
            "/v1/me/devices",
            &phone,
            Some(&key(3)),
            &Value::Null,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(env.devices().await, 1);

    let punch = |channel: &str| {
        json!({"direction": "IN", "channel": channel, "position": {"latitude": "24.7136", "longitude": "46.6753",
            "accuracy_m": 10, "captured_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)}})
    };
    // (read, request, punch) × (bound, unbound) × (phone, browser) × (BLOCK_PUNCH, BLOCK_APP).
    for mode in ["BLOCK_PUNCH", "BLOCK_APP"] {
        env.set("time.device_binding.mode", json!(mode)).await;
        for (who, token, device, channel) in [
            ("phone bound", &phone, Some(key(3)), "MOBILE"),
            ("phone unbound", &phone, None, "MOBILE"),
            ("browser", &browser, None, "WEB"),
        ] {
            let unbound_phone = who == "phone unbound";
            let read = status_and_body(
                env.call(request(
                    &Method::GET,
                    "/v1/me/punch-status",
                    token,
                    device.as_deref(),
                    &Value::Null,
                ))
                .await,
            )
            .await;
            let ask = status_and_body(
                env.call(request(
                    &Method::POST,
                    "/v1/time/short-absences",
                    token,
                    device.as_deref(),
                    &json!({}),
                ))
                .await,
            )
            .await;
            let tap = status_and_body(
                env.call(request(
                    &Method::POST,
                    "/v1/me/punches",
                    token,
                    device.as_deref(),
                    &punch(channel),
                ))
                .await,
            )
            .await;
            let blocked_app = mode == "BLOCK_APP" && unbound_phone;
            for (what, (status, body)) in [("read", &read), ("request", &ask)] {
                let expected = blocked_app.then(|| "DEVICE_NOT_BOUND".to_owned());
                assert_eq!(
                    device_refusal(*status, body),
                    expected,
                    "{mode} {who} {what}: {body}"
                );
            }
            let (status, body) = &tap;
            if blocked_app {
                assert_eq!(
                    device_refusal(*status, body).as_deref(),
                    Some("DEVICE_NOT_BOUND"),
                    "{mode} {who}"
                );
            } else if unbound_phone {
                assert_eq!(
                    *status,
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "{mode} {who}: {body}"
                );
                assert_eq!(body["code"], "DEVICE_NOT_BOUND", "{mode} {who}");
            } else {
                assert_eq!(
                    body["code"], "PRIVACY_NOTICE_REQUIRED",
                    "{mode} {who}: {body}"
                );
            }
        }
    }
    env.db.drop_database().await;
}

#[tokio::test]
async fn a_key_of_another_employee_is_refused_without_naming_him() {
    let env = Env::new().await;
    env.set("time.device_binding.mode", json!("BLOCK_APP"))
        .await;
    let (_, first_employee, first) = env.employee_session("DG3", "MOBILE_APP").await;
    let (second_user, _, second) = env.employee_session("DG4", "MOBILE_APP").await;
    let response = env
        .call(request(
            &Method::GET,
            "/v1/me/devices",
            &first,
            Some(&key(5)),
            &Value::Null,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    // The colleague's phone on his account: refused on every route but the allow-list, nobody named.
    let (status, body) = status_and_body(
        env.call(request(
            &Method::GET,
            "/v1/me/punch-status",
            &second,
            Some(&key(5)),
            &Value::Null,
        ))
        .await,
    )
    .await;
    assert_eq!(
        device_refusal(status, &body).as_deref(),
        Some("DEVICE_BOUND_TO_OTHER")
    );
    let text = body.to_string();
    assert!(
        !text.contains(&first_employee.to_string()) && !text.contains("DG3"),
        "{text}"
    );
    // His own phone (key 7) binds on its first request; a binding request is for a replacement.
    let response = env
        .call(request(
            &Method::GET,
            "/v1/me/devices",
            &second,
            Some(&key(7)),
            &Value::Null,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    // His binding request with the colleague's key: 409, nobody named.
    let (status, body) = status_and_body(
        env.call(request(
            &Method::POST,
            "/v1/me/devices/binding-requests",
            &second,
            Some(&key(5)),
            &json!({"label": "Synthetic phone", "platform": "IOS"}),
        ))
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["details"][0]["code"], "DEVICE_BOUND_TO_OTHER");
    assert!(!body.to_string().contains(&first_employee.to_string()));
    // A malformed key on the binding request: 400 that echoes nothing; a good one: 201 PENDING, no key in the answer.
    let (status, body) = status_and_body(
        env.call(request(
            &Method::POST,
            "/v1/me/devices/binding-requests",
            &second,
            Some("bad-key-text"),
            &json!({"label": "Synthetic phone", "platform": "IOS"}),
        ))
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!body.to_string().contains("bad-key-text"));
    let (status, body) = status_and_body(
        env.call(request(
            &Method::POST,
            "/v1/me/devices/binding-requests",
            &second,
            Some(&key(6)),
            &json!({"label": "Synthetic phone", "platform": "IOS"}),
        ))
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["status"], "PENDING");
    assert!(!body.to_string().contains(&key(6)));
    // Key 6 waits for its decision: on that phone the gate refuses everything outside the allow-list.
    let response = env
        .call(request(
            &Method::GET,
            &format!("/v1/time/employees/{first_employee}/devices"),
            &second,
            Some(&key(6)),
            &Value::Null,
        ))
        .await;
    let (status, body) = status_and_body(response).await;
    assert_eq!(
        device_refusal(status, &body).as_deref(),
        Some("DEVICE_NOT_BOUND")
    );
    // HR's list needs time.device.manage, which an employee does not hold (403).
    let browser = env.session(&second_user, "WEB").await;
    let response = env
        .call(request(
            &Method::GET,
            &format!("/v1/time/employees/{first_employee}/devices"),
            &browser,
            None,
            &Value::Null,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    env.db.drop_database().await;
}
