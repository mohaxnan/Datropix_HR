//! T-0093 part 1: `/v1/auth/*` and the session layer through the real router, on a real
//! PostgreSQL (the T-0091 doors) and a fake Keycloak realm over real HTTP (ES256 tokens).
//! ADR-0017 D2 / D5 tests: KC-1 (callback refusals), KC-2 (MFA level from `acr`), KC-3 (absolute
//! bound from `auth_time`, one restart), AC-C1–C3 (CSRF + Origin), AC-S2/S3 (hashed token,
//! `__Host-` cookie), company switch, re-auth rotation, logout. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;

use access::{DefaultRole, Principal};
use api::throttle::SignInThrottle;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use common::{json_body, send};
use db::testing::TestDb;
use identity::testing::{FakeKeycloak, FakeLogin, WEB_ORIGIN, query};
use identity::{Identity, crypto};
use kernel::{SystemClock, TenantContext};
use serde_json::{Value, json};

struct Env {
    db: TestDb,
    kc: FakeKeycloak,
    app: Router,
}

impl Env {
    /// In-process requests have no TCP peer: they all share one rate-limit key, so the normal
    /// tests get a budget they never reach (the limit has its own test).
    async fn new() -> Self {
        Self::with_throttle(SignInThrottle::with_quota(
            std::num::NonZeroU32::new(10_000).unwrap(),
            std::time::Duration::from_millis(1),
            0,
        ))
        .await
    }

    async fn with_throttle(throttle: SignInThrottle) -> Self {
        let db = TestDb::create().await;
        let kc = FakeKeycloak::start().await;
        let identity =
            Identity::new(kc.config(), db.app_user().clone(), Arc::new(SystemClock)).unwrap();
        let app =
            api::build_router_with_identity(db.app_user().clone(), Arc::new(identity), throttle);
        Env { db, kc, app }
    }

    async fn tenant(&self) -> TenantContext {
        access::testing::tenant_with_roles(
            self.db.migrator(),
            self.db.app_user(),
            &api::routes::PERMISSION_REGISTRY,
        )
        .await
    }

    /// A member of `tenant` with `role`, linked to the Keycloak account `subject`.
    async fn member(&self, tenant: TenantContext, role: DefaultRole, subject: &str) -> Principal {
        let principal =
            access::testing::member_with_role(self.db.migrator(), self.db.app_user(), tenant, role)
                .await;
        self.link(&principal, subject).await;
        principal
    }

    /// Another membership of the same user.
    async fn also_member(&self, user: &Principal, tenant: TenantContext, role: &str) {
        let mut owner = db::testing::owner_tenant_tx(self.db.migrator(), &tenant)
            .await
            .unwrap();
        let membership: uuid::Uuid = sqlx::query_scalar(
            "INSERT INTO user_memberships (tenant_id, user_id, status) VALUES ($1, $2, 'active') RETURNING id",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(user.user_id.as_uuid())
        .fetch_one(&mut *owner)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO membership_roles (tenant_id, membership_id, role_code, scope) VALUES ($1, $2, $3, 'ALL')",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(membership)
        .bind(role)
        .execute(&mut *owner)
        .await
        .unwrap();
        owner.commit().await.unwrap();
    }

    async fn link(&self, principal: &Principal, subject: &str) {
        sqlx::query("UPDATE users SET kc_issuer = $1, kc_subject = $2 WHERE id = $3")
            .bind(self.kc.issuer.as_str())
            .bind(subject)
            .bind(principal.user_id.as_uuid())
            .execute(self.db.migrator())
            .await
            .unwrap();
    }

    async fn call(&self, request: Request<Body>) -> Response<Body> {
        send(self.app.clone(), request).await
    }

    /// `POST /v1/auth/login` from the web origin.
    async fn start(&self, purpose: &str, cookies: &str) -> Started {
        let response = self
            .call(post(
                "/v1/auth/login",
                json!({ "purpose": purpose }),
                cookies,
                None,
            ))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        let pre_session = set_cookie(&response, identity::PRE_SESSION_COOKIE).unwrap();
        let body = json_body(response).await;
        Started {
            authorize_url: body["authorize_url"].as_str().unwrap().to_owned(),
            csrf: body["csrf_token"].as_str().unwrap().to_owned(),
            pre_session,
        }
    }

    /// Keycloak login + `POST /v1/auth/callback` for `started`.
    async fn callback(
        &self,
        started: &Started,
        login: &FakeLogin,
        extra_cookies: &str,
        tenant: Option<TenantContext>,
    ) -> Response<Body> {
        let (code, state) = self.kc.authorize(&started.authorize_url, login);
        self.post_callback(started, &code, &state, extra_cookies, tenant)
            .await
    }

    async fn post_callback(
        &self,
        started: &Started,
        code: &str,
        state: &str,
        extra_cookies: &str,
        tenant: Option<TenantContext>,
    ) -> Response<Body> {
        let mut body = json!({ "code": code, "state": state });
        if let Some(tenant) = tenant {
            body["tenant_id"] = json!(tenant.tenant_id.as_uuid());
        }
        let cookies = format!(
            "{}={}; {extra_cookies}",
            identity::PRE_SESSION_COOKIE,
            started.pre_session
        );
        self.call(post(
            "/v1/auth/callback",
            body,
            &cookies,
            Some(&started.csrf),
        ))
        .await
    }

    /// A full sign-in; returns the session cookie value and the response body.
    async fn sign_in(&self, login: &FakeLogin) -> (String, Value) {
        let started = self.start("LOGIN", "").await;
        let response = self.callback(&started, login, "", None).await;
        assert_eq!(response.status(), StatusCode::OK);
        let token = set_cookie(&response, identity::SESSION_COOKIE).unwrap();
        let body = json_body(response).await;
        assert_eq!(body["result"], "SIGNED_IN", "{body}");
        (token, body)
    }

    async fn security_events(&self, kind: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM auth_security_events WHERE kind = $1")
            .bind(kind)
            .fetch_one(self.db.migrator())
            .await
            .unwrap()
    }

    /// Audit rows of `action` in `tenant` (read under RLS: FORCE RLS hides them from the owner).
    async fn audited(&self, tenant: TenantContext, action: &str) -> i64 {
        let mut tx = self.db.app_user().begin_tenant(&tenant).await.unwrap();
        sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action = $1")
            .bind(action)
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    }

    async fn live_sessions(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM sessions WHERE revoked_at IS NULL")
            .fetch_one(self.db.migrator())
            .await
            .unwrap()
    }
}

struct Started {
    authorize_url: String,
    csrf: String,
    pre_session: String,
}

fn post(uri: &str, body: Value, cookies: &str, csrf: Option<&str>) -> Request<Body> {
    let mut request = Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, WEB_ORIGIN);
    if !cookies.is_empty() {
        request = request.header(header::COOKIE, cookies);
    }
    if let Some(csrf) = csrf {
        request = request.header(identity::CSRF_HEADER, csrf);
    }
    request.body(Body::from(body.to_string())).unwrap()
}

fn get_with(uri: &str, cookies: &str) -> Request<Body> {
    Request::get(uri)
        .header(header::COOKIE, cookies)
        .body(Body::empty())
        .unwrap()
}

fn session_cookie(token: &str) -> String {
    format!("{}={token}", identity::SESSION_COOKIE)
}

/// The value of `name` in the response's `Set-Cookie` headers (`None` if absent).
fn set_cookie(response: &Response<Body>, name: &str) -> Option<String> {
    set_cookie_line(response, name)
        .map(|line| line.split(';').next().unwrap()[name.len() + 1..].to_owned())
}

fn set_cookie_line(response: &Response<Body>, name: &str) -> Option<String> {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().to_owned())
        .find(|line| line.starts_with(&format!("{name}=")))
}

#[tokio::test]
async fn sign_in_session_and_logout() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    let member = env
        .member(tenant, DefaultRole::Employee, "kc-employee")
        .await;
    let login = FakeLogin::new("kc-employee", "loa1");

    let started = env.start("LOGIN", "").await;
    let params = query(&started.authorize_url);
    // T-0139: always at least loa2 (reached only by the user's own second factor; never enrols).
    assert_eq!(params["acr_values"], "loa2");
    // No session of ours: fresh credentials, never a silent Keycloak SSO answer (security B1).
    assert_eq!(params["prompt"], "login");
    assert_eq!(params["max_age"], "0");
    assert_eq!(params["scope"], "openid");
    assert_eq!(params["code_challenge_method"], "S256");
    let pre_line = set_cookie_line(
        &env.call(post(
            "/v1/auth/login",
            json!({"purpose": "LOGIN"}),
            "",
            None,
        ))
        .await,
        identity::PRE_SESSION_COOKIE,
    )
    .unwrap();
    assert!(pre_line.contains("Secure") && pre_line.contains("HttpOnly"));
    assert!(pre_line.contains("SameSite=Lax") && pre_line.contains("Max-Age=600"));

    let response = env.callback(&started, &login, "", None).await;
    assert_eq!(response.status(), StatusCode::OK);
    // AC-S3: __Host- cookie, Secure, HttpOnly, SameSite=Lax, Path=/, no Domain, no Max-Age.
    let line = set_cookie_line(&response, identity::SESSION_COOKIE).unwrap();
    assert!(line.starts_with("__Host-datropix_session="));
    for attribute in ["Path=/", "Secure", "HttpOnly", "SameSite=Lax"] {
        assert!(line.contains(attribute), "{line}");
    }
    assert!(
        !line.contains("Domain") && !line.contains("Max-Age"),
        "{line}"
    );
    let token = set_cookie(&response, identity::SESSION_COOKIE).unwrap();
    assert!(crypto::is_token_shape(&token));
    assert_eq!(
        set_cookie_line(&response, identity::PRE_SESSION_COOKIE).unwrap(),
        "__Host-datropix_login=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0"
    );
    let body = json_body(response).await;
    assert_eq!(body["result"], "SIGNED_IN");
    assert_eq!(
        body["session"]["tenant_id"],
        json!(tenant.tenant_id.as_uuid())
    );
    assert_eq!(
        body["session"]["membership_id"],
        json!(member.membership_id)
    );
    assert_eq!(
        body["session"]["csrf_token"],
        json!(crypto::csrf_token_for(&token))
    );
    assert!(
        !body.to_string().contains(&token),
        "the token never appears in a body"
    );

    // AC-S2: only the SHA-256 is stored; the Keycloak sid and auth_time are kept.
    let (stored_hash, kc_sid, mfa): (Vec<u8>, String, bool) =
        sqlx::query_as("SELECT token_hash, kc_sid, mfa_verified FROM sessions WHERE user_id = $1")
            .bind(member.user_id.as_uuid())
            .fetch_one(env.db.migrator())
            .await
            .unwrap();
    assert_eq!(stored_hash, crypto::sha256(token.as_bytes()).to_vec());
    assert_eq!(kc_sid, "sid-kc-employee");
    assert!(!mfa);
    assert_eq!(env.audited(tenant, "identity.session.create").await, 1);
    assert_eq!(env.security_events("login_succeeded").await, 1);

    // The session authenticates /v1 calls.
    let response = env
        .call(get_with("/v1/auth/session", &session_cookie(&token)))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["user_id"], json!(member.user_id.as_uuid()));
    assert_eq!(body["memberships"].as_array().unwrap().len(), 1);
    let response = env
        .call(get_with("/v1/tenancy/settings", &session_cookie(&token)))
        .await;
    assert_ne!(response.status(), StatusCode::UNAUTHORIZED);

    // Logout: CSRF + Origin, 204, cookie cleared, session dead.
    let csrf = crypto::csrf_token_for(&token);
    let response = env
        .call(post(
            "/v1/auth/logout",
            json!({}),
            &session_cookie(&token),
            Some(&csrf),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(set_cookie(&response, identity::SESSION_COOKIE).unwrap(), "");
    // The Keycloak sid is not readable yet (issue 2026-12-11_T-0093-logout-sid-door): the next
    // authorize from this browser must ask for credentials (D2.10 fallback).
    assert_eq!(
        set_cookie(&response, identity::FORCE_LOGIN_COOKIE).unwrap(),
        "1"
    );
    let response = env
        .call(get_with("/v1/auth/session", &session_cookie(&token)))
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(env.live_sessions().await, 0);
    // The revoke and its audit row commit together (QA m2).
    assert_eq!(env.audited(tenant, "identity.session.revoke").await, 1);

    // Logout with the now dead cookie: still 204, the cookie is cleared and the next sign-in
    // asks for credentials (QA m3, security B1 minimum). No second audit row.
    let response = env
        .call(post(
            "/v1/auth/logout",
            json!({}),
            &session_cookie(&token),
            Some(&csrf),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(set_cookie(&response, identity::SESSION_COOKIE).unwrap(), "");
    assert_eq!(
        set_cookie(&response, identity::FORCE_LOGIN_COOKIE).unwrap(),
        "1"
    );
    assert_eq!(env.audited(tenant, "identity.session.revoke").await, 1);

    let started = env
        .start("LOGIN", &format!("{}=1", identity::FORCE_LOGIN_COOKIE))
        .await;
    assert_eq!(query(&started.authorize_url)["prompt"], "login");
    env.db.drop_database().await;
}

#[tokio::test]
async fn csrf_and_origin_are_required_on_state_changing_requests() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Employee, "kc-csrf").await;
    let (token, _) = env.sign_in(&FakeLogin::new("kc-csrf", "loa1")).await;
    let cookie = session_cookie(&token);
    let csrf = crypto::csrf_token_for(&token);
    let foreign_csrf = crypto::csrf_token_for(&crypto::random_token().unwrap());

    let with_headers = |origin: Option<&str>, csrf: Option<&str>| {
        let mut request = Request::post("/v1/auth/logout").header(header::COOKIE, &cookie);
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin);
        }
        if let Some(csrf) = csrf {
            request = request.header(identity::CSRF_HEADER, csrf);
        }
        request.body(Body::empty()).unwrap()
    };
    for (origin, token_header, case) in [
        (Some(WEB_ORIGIN), None, "missing CSRF token"),
        (
            Some(WEB_ORIGIN),
            Some(foreign_csrf.as_str()),
            "foreign CSRF token",
        ),
        (Some(WEB_ORIGIN), Some(""), "empty CSRF token"),
        (None, Some(csrf.as_str()), "missing Origin"),
        (
            Some("https://evil.example"),
            Some(csrf.as_str()),
            "foreign Origin",
        ),
        (Some("null"), Some(csrf.as_str()), "opaque Origin"),
    ] {
        let response = env.call(with_headers(origin, token_header)).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{case}");
        assert_eq!(
            json_body(response).await["error"]["code"],
            "FORBIDDEN",
            "{case}"
        );
    }
    assert_eq!(
        env.live_sessions().await,
        1,
        "no refused request ended the session"
    );
    // The same request with both is accepted.
    let response = env.call(with_headers(Some(WEB_ORIGIN), Some(&csrf))).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    // Pre-session routes: Origin always; the callback needs the pre-session CSRF token.
    let mut request = post("/v1/auth/login", json!({"purpose": "LOGIN"}), "", None);
    request
        .headers_mut()
        .insert(header::ORIGIN, "https://evil.example".parse().unwrap());
    assert_eq!(env.call(request).await.status(), StatusCode::FORBIDDEN);
    let started = env.start("LOGIN", "").await;
    let (code, state) = env
        .kc
        .authorize(&started.authorize_url, &FakeLogin::new("kc-csrf", "loa1"));
    for csrf in [None, Some(foreign_csrf.as_str()), Some(token.as_str())] {
        let cookies = format!("{}={}", identity::PRE_SESSION_COOKIE, started.pre_session);
        let response = env
            .call(post(
                "/v1/auth/callback",
                json!({"code": code, "state": state}),
                &cookies,
                csrf,
            ))
            .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{csrf:?}");
    }
    // A GET needs neither.
    let response = env
        .call(get_with("/v1/auth/session", &session_cookie(&token)))
        .await;
    assert_eq!(
        response.status(),
        StatusCode::UNAUTHORIZED,
        "logged out above"
    );
    env.db.drop_database().await;
}

#[tokio::test]
async fn callback_refusals_issue_no_session() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Employee, "kc-refusal")
        .await;
    let login = FakeLogin::new("kc-refusal", "loa1");
    let mut refusals = 0;

    async fn refused(env: &Env, response: Response<Body>, case: &str) {
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{case}");
        assert!(
            set_cookie(&response, identity::SESSION_COOKIE).is_none(),
            "{case}"
        );
        let body = json_body(response).await;
        assert_eq!(body["error"]["code"], "UNAUTHENTICATED", "{case}");
        assert_eq!(env.live_sessions().await, 0, "{case}");
    }

    // Replayed state: single use.
    let started = env.start("LOGIN", "").await;
    let (code, state) = env.kc.authorize(&started.authorize_url, &login);
    let first = env.post_callback(&started, &code, &state, "", None).await;
    assert_eq!(first.status(), StatusCode::OK);
    let token = set_cookie(&first, identity::SESSION_COOKIE).unwrap();
    sqlx::query("UPDATE sessions SET revoked_at = now()")
        .execute(env.db.migrator())
        .await
        .unwrap();
    let (code2, _) = env.kc.authorize(&started.authorize_url, &login);
    refused(
        &env,
        env.post_callback(&started, &code2, &state, "", None).await,
        "replayed state",
    )
    .await;
    refusals += 1;
    assert!(!token.is_empty());

    // State of another browser (other pre-session cookie, its own CSRF token).
    let started = env.start("LOGIN", "").await;
    let (code, state) = env.kc.authorize(&started.authorize_url, &login);
    let other = env.start("LOGIN", "").await;
    let stolen = Started {
        authorize_url: started.authorize_url.clone(),
        csrf: other.csrf.clone(),
        pre_session: other.pre_session.clone(),
    };
    refused(
        &env,
        env.post_callback(&stolen, &code, &state, "", None).await,
        "other browser",
    )
    .await;
    refusals += 1;

    // Claim forgeries, each on a fresh round trip (KC-1).
    let cases: Vec<(&str, Vec<(&'static str, Value)>)> = vec![
        (
            "wrong issuer",
            vec![("iss", json!("http://127.0.0.1:1/realms/datropix"))],
        ),
        (
            "wrong audience",
            vec![
                ("aud", json!("other-client")),
                ("azp", json!("other-client")),
            ],
        ),
        (
            "expired",
            vec![("exp", json!(chrono::Utc::now().timestamp() - 600))],
        ),
        ("bad nonce", vec![("nonce", json!("n.not-the-one-we-sent"))]),
        ("unknown acr", vec![("acr", json!("gold"))]),
        ("no auth_time", vec![("auth_time", Value::Null)]),
        (
            "brokered login",
            vec![("identity_provider", json!("customer-entra"))],
        ),
    ];
    for (case, extra) in cases {
        let started = env.start("LOGIN", "").await;
        let mut forged = login.clone();
        forged.extra = extra;
        refused(&env, env.callback(&started, &forged, "", None).await, case).await;
        refusals += 1;
    }

    // Signed by a key the realm never published / with alg none.
    for (case, token) in [
        ("unknown kid", None),
        (
            "alg none",
            Some(json!({"alg": "none", "kid": "fake-key-1"})),
        ),
    ] {
        let started = env.start("LOGIN", "").await;
        let claims = env.kc.claims_for(&started.authorize_url, &login);
        let id_token = match token {
            None => identity::testing::SigningKey::generate("rogue").sign(&claims),
            Some(header) => env.kc.key().sign_with_header(&header, &claims),
        };
        let (code, state) = env.kc.register_code(&started.authorize_url, id_token);
        refused(
            &env,
            env.post_callback(&started, &code, &state, "", None).await,
            case,
        )
        .await;
        refusals += 1;
    }

    // A valid token for an account we do not know, and a code Keycloak refuses.
    let started = env.start("LOGIN", "").await;
    refused(
        &env,
        env.callback(&started, &FakeLogin::new("kc-unknown", "loa1"), "", None)
            .await,
        "unknown subject",
    )
    .await;
    refusals += 1;
    let started = env.start("LOGIN", "").await;
    let (_, state) = env.kc.authorize(&started.authorize_url, &login);
    refused(
        &env,
        env.post_callback(&started, "no-such-code", &state, "", None)
            .await,
        "bad code",
    )
    .await;
    refusals += 1;

    // A company the person is not a member of.
    let other_tenant = env.tenant().await;
    let started = env.start("LOGIN", "").await;
    refused(
        &env,
        env.callback(&started, &login, "", Some(other_tenant)).await,
        "foreign tenant",
    )
    .await;
    refusals += 1;

    assert_eq!(env.security_events("callback_refused").await, refusals);
    env.db.drop_database().await;
}

#[tokio::test]
async fn company_needing_mfa_steps_up_once() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Owner, "kc-owner").await;

    // KC-2: an OWNER login at LoA 1 gets no session, but a step-up round trip to LoA 2.
    let started = env.start("LOGIN", "").await;
    let response = env
        .callback(&started, &FakeLogin::new("kc-owner", "loa1"), "", None)
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(set_cookie(&response, identity::SESSION_COOKIE).is_none());
    let body = json_body(response).await;
    assert_eq!(body["result"], "REDIRECT");
    assert_eq!(env.live_sessions().await, 0);
    let step_up = Started {
        authorize_url: body["authorize_url"].as_str().unwrap().into(),
        csrf: body["csrf_token"].as_str().unwrap().into(),
        pre_session: started.pre_session.clone(),
    };
    let params = query(&step_up.authorize_url);
    assert_eq!(params["acr_values"], "loa2-required");
    assert!(params["max_age"].parse::<i64>().unwrap() > 0);

    // Keycloak still answering LoA 1 to the step-up: refused, no second redirect.
    let response = env
        .callback(&step_up, &FakeLogin::new("kc-owner", "loa1"), "", None)
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // A fresh login that reaches LoA 2 directly gets the session with mfa_verified.
    let started = env.start("LOGIN", "").await;
    let response = env
        .callback(&started, &FakeLogin::new("kc-owner", "loa2"), "", None)
        .await;
    assert_eq!(json_body(response).await["result"], "SIGNED_IN");
    let mfa: bool =
        sqlx::query_scalar("SELECT mfa_verified FROM sessions WHERE revoked_at IS NULL")
            .fetch_one(env.db.migrator())
            .await
            .unwrap();
    assert!(mfa);

    // The mirror (user has OTP) asks for LoA 2 even for an employee (KC-2b, our side).
    let employee = env
        .member(tenant, DefaultRole::Employee, "kc-otp-user")
        .await;
    sqlx::query("UPDATE users SET mfa_enabled = true WHERE id = $1")
        .bind(employee.user_id.as_uuid())
        .execute(env.db.migrator())
        .await
        .unwrap();
    let started = env.start("LOGIN", "").await;
    let response = env
        .callback(&started, &FakeLogin::new("kc-otp-user", "loa1"), "", None)
        .await;
    let body = json_body(response).await;
    assert_eq!(body["result"], "REDIRECT");

    // T-0139: the step-up level (acr loa2-required) is MFA: the step-up answer opens the session.
    let step_up = Started {
        authorize_url: body["authorize_url"].as_str().unwrap().into(),
        csrf: body["csrf_token"].as_str().unwrap().into(),
        pre_session: started.pre_session.clone(),
    };
    assert_eq!(query(&step_up.authorize_url)["acr_values"], "loa2-required");
    let response = env
        .callback(
            &step_up,
            &FakeLogin::new("kc-otp-user", "loa2-required"),
            "",
            None,
        )
        .await;
    assert_eq!(json_body(response).await["result"], "SIGNED_IN");
    env.db.drop_database().await;
}

#[tokio::test]
async fn absolute_bound_counts_from_auth_time_with_one_restart() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Employee, "kc-stale").await;
    // Default absolute bound: 720 min. A Keycloak SSO session reused 11 h 57 min later leaves
    // 3 min: no session, one restart with prompt=login and max_age=0 (D2.8, KC-3).
    let stale = chrono::Utc::now().timestamp() - (12 * 3600 - 180);
    let mut login = FakeLogin::new("kc-stale", "loa1");
    login.auth_time = Some(stale);

    let started = env.start("LOGIN", "").await;
    let body = json_body(env.callback(&started, &login, "", None).await).await;
    assert_eq!(body["result"], "REDIRECT");
    assert_eq!(env.live_sessions().await, 0);
    let restart = Started {
        authorize_url: body["authorize_url"].as_str().unwrap().into(),
        csrf: body["csrf_token"].as_str().unwrap().into(),
        pre_session: started.pre_session.clone(),
    };
    let params = query(&restart.authorize_url);
    assert_eq!(params["prompt"], "login");
    assert_eq!(params["max_age"], "0");

    // A second short result is an error, never a seconds-long session.
    let response = env.callback(&restart, &login, "", None).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // Fresh credentials after the restart: a session whose expiry counts from the new auth_time.
    let started = env.start("LOGIN", "").await;
    let body = json_body(env.callback(&started, &login, "", None).await).await;
    let restart = Started {
        authorize_url: body["authorize_url"].as_str().unwrap().into(),
        csrf: body["csrf_token"].as_str().unwrap().into(),
        pre_session: started.pre_session.clone(),
    };
    let response = env
        .callback(&restart, &FakeLogin::new("kc-stale", "loa1"), "", None)
        .await;
    let body = json_body(response).await;
    assert_eq!(body["result"], "SIGNED_IN");
    let (authenticated_at, expires_at): (
        chrono::DateTime<chrono::Utc>,
        chrono::DateTime<chrono::Utc>,
    ) = sqlx::query_as(
        "SELECT authenticated_at, expires_at FROM sessions WHERE revoked_at IS NULL",
    )
    .fetch_one(env.db.migrator())
    .await
    .unwrap();
    assert_eq!((expires_at - authenticated_at).num_minutes(), 720);
    env.db.drop_database().await;
}

#[tokio::test]
async fn switch_company_issues_a_new_session() {
    let env = Env::new().await;
    let first = env.tenant().await;
    let second = env.tenant().await;
    let owner_tenant = env.tenant().await;
    let user = env.member(first, DefaultRole::Employee, "kc-switch").await;
    env.also_member(&user, second, "employee").await;
    env.also_member(&user, owner_tenant, "owner").await;

    let started = env.start("LOGIN", "").await;
    let response = env
        .callback(
            &started,
            &FakeLogin::new("kc-switch", "loa1"),
            "",
            Some(first),
        )
        .await;
    let token = set_cookie(&response, identity::SESSION_COOKIE).unwrap();
    let body = json_body(response).await;
    assert_eq!(body["session"]["memberships"].as_array().unwrap().len(), 3);

    let switch = |token: &str, tenant: TenantContext| {
        post(
            "/v1/auth/switch",
            json!({"tenant_id": tenant.tenant_id.as_uuid()}),
            &session_cookie(token),
            Some(&crypto::csrf_token_for(token)),
        )
    };
    let response = env.call(switch(&token, second)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let new_token = set_cookie(&response, identity::SESSION_COOKIE).unwrap();
    assert_ne!(new_token, token);
    let body = json_body(response).await;
    assert_eq!(
        body["session"]["tenant_id"],
        json!(second.tenant_id.as_uuid())
    );
    // The old session is ended; the new one works.
    assert_eq!(
        env.call(get_with("/v1/auth/session", &session_cookie(&token)))
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let body = json_body(
        env.call(get_with("/v1/auth/session", &session_cookie(&new_token)))
            .await,
    )
    .await;
    assert_eq!(body["tenant_id"], json!(second.tenant_id.as_uuid()));

    // Into a company where the user is OWNER (MFA) with a LoA 1 session: step-up first.
    let response = env.call(switch(&new_token, owner_tenant)).await;
    assert!(set_cookie(&response, identity::PRE_SESSION_COOKIE).is_some());
    let body = json_body(response).await;
    assert_eq!(body["result"], "REDIRECT");
    assert_eq!(
        query(body["authorize_url"].as_str().unwrap())["acr_values"],
        "loa2-required"
    );

    // A company the user does not belong to.
    let stranger = env.tenant().await;
    assert_eq!(
        env.call(switch(&new_token, stranger)).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(env.audited(second, "identity.session.switch").await, 1);
    env.db.drop_database().await;
}

#[tokio::test]
async fn reauth_rotates_the_session_and_needs_fresh_credentials() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Employee, "kc-reauth").await;
    let (token, _) = env.sign_in(&FakeLogin::new("kc-reauth", "loa1")).await;
    let cookie = session_cookie(&token);

    // Re-auth needs a session.
    let response = env
        .call(post(
            "/v1/auth/login",
            json!({"purpose": "REAUTH"}),
            "",
            None,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let started = env.start("REAUTH", &cookie).await;
    let params = query(&started.authorize_url);
    assert_eq!(params["prompt"], "login");
    assert_eq!(params["max_age"], "0");

    // auth_time older than 5 min: refused (D2.9).
    let mut old = FakeLogin::new("kc-reauth", "loa1");
    old.auth_time = Some(chrono::Utc::now().timestamp() - 400);
    let response = env.callback(&started, &old, &cookie, None).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(env.security_events("reauth_refused").await, 1);

    // Another person's fresh login cannot re-authenticate this session.
    let other = env.member(tenant, DefaultRole::Employee, "kc-other").await;
    let started = env.start("REAUTH", &cookie).await;
    let response = env
        .callback(&started, &FakeLogin::new("kc-other", "loa1"), &cookie, None)
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(other.user_id != kernel::UserId::generate());

    // Fresh credentials: a new token, the old one is revoked (AC-S1).
    let started = env.start("REAUTH", &cookie).await;
    let response = env
        .callback(
            &started,
            &FakeLogin::new("kc-reauth", "loa1"),
            &cookie,
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let rotated = set_cookie(&response, identity::SESSION_COOKIE).unwrap();
    assert_ne!(rotated, token);
    assert_eq!(
        env.call(get_with("/v1/auth/session", &cookie))
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(env.live_sessions().await, 1);
    assert_eq!(env.security_events("reauth_succeeded").await, 1);
    env.db.drop_database().await;
}

#[tokio::test]
async fn token_email_is_never_copied() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    let member = env.member(tenant, DefaultRole::Employee, "kc-mail").await;
    let mut login = FakeLogin::new("kc-mail", "loa1");
    login.email = Some("changed@example.test".into());
    env.sign_in(&login).await;
    // KC-13: users.email unchanged, a mismatch event recorded.
    let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(member.user_id.as_uuid())
        .fetch_one(env.db.migrator())
        .await
        .unwrap();
    assert_ne!(email, "changed@example.test");
    assert_eq!(env.security_events("email_mismatch").await, 1);
    env.db.drop_database().await;
}

/// The session's idle end as stored.
async fn idle_expires_at(env: &Env) -> chrono::DateTime<chrono::Utc> {
    sqlx::query_scalar("SELECT idle_expires_at FROM sessions WHERE revoked_at IS NULL")
        .fetch_one(env.db.migrator())
        .await
        .unwrap()
}

#[tokio::test]
async fn idle_timeout_is_extended_per_request_and_enforced() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Employee, "kc-idle").await;
    let (token, _) = env.sign_in(&FakeLogin::new("kc-idle", "loa1")).await;
    let cookie = session_cookie(&token);

    // QA M1 (AC N5): the last request was 2 min ago and the idle end is 1 min away. One
    // authenticated request moves it forward by the tenant's idle timeout (default 30 min).
    sqlx::query(
        "UPDATE sessions SET last_seen_at = now() - interval '2 minutes', \
         idle_expires_at = now() + interval '1 minute' WHERE revoked_at IS NULL",
    )
    .execute(env.db.migrator())
    .await
    .unwrap();
    let before = idle_expires_at(&env).await;
    let response = env.call(get_with("/v1/auth/session", &cookie)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let after = idle_expires_at(&env).await;
    assert!(
        (after - before).num_minutes() >= 25,
        "the request must extend the idle end: {before} -> {after}"
    );
    let body = json_body(response).await;
    let answered = chrono::DateTime::parse_from_rfc3339(body["idle_expires_at"].as_str().unwrap())
        .unwrap()
        .with_timezone(&chrono::Utc);
    assert!(
        (answered - after).num_seconds().abs() <= 1,
        "{answered} vs {after}"
    );

    // A live session may re-enter through Keycloak SSO (no forced prompt).
    let started = env.start("LOGIN", &cookie).await;
    assert!(!query(&started.authorize_url).contains_key("prompt"));

    // Idle end passed: the cookie is dead.
    sqlx::query("UPDATE sessions SET idle_expires_at = now() - interval '1 second'")
        .execute(env.db.migrator())
        .await
        .unwrap();
    let response = env.call(get_with("/v1/auth/session", &cookie)).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // Security B1: signing in again with that dead cookie must not be answered silently by the
    // still-alive Keycloak SSO session — fresh credentials, max_age=0.
    let started = env.start("LOGIN", &cookie).await;
    let params = query(&started.authorize_url);
    assert_eq!(params["prompt"], "login");
    assert_eq!(params["max_age"], "0");
    env.db.drop_database().await;
}

#[tokio::test]
async fn every_state_changing_route_needs_origin_and_csrf() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Employee, "kc-routes").await;
    let (token, _) = env.sign_in(&FakeLogin::new("kc-routes", "loa1")).await;
    let cookie = session_cookie(&token);
    let csrf = crypto::csrf_token_for(&token);

    // QA m1: every documented operation that is not GET, read from the OpenAPI document.
    let (_, document) = api::routes::documented().split_for_parts();
    let operations = api::routes::DocumentedOperations::of(&document);
    let mut checked = 0;
    for (method, template) in operations.iter() {
        if matches!(*method, axum::http::Method::GET | axum::http::Method::HEAD) {
            continue;
        }
        // Path parameters filled with a random id (the refusal happens before any lookup).
        let path: String = template
            .split('/')
            .map(|segment| {
                if segment.starts_with('{') {
                    uuid::Uuid::now_v7().to_string()
                } else {
                    segment.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("/");
        for (origin, csrf_header, case) in [
            (Some(WEB_ORIGIN), None, "missing CSRF token"),
            (None, Some(csrf.as_str()), "missing Origin"),
            (
                Some("https://evil.example"),
                Some(csrf.as_str()),
                "foreign Origin",
            ),
        ] {
            // The pre-session routes check their own CSRF token (tested above): only the Origin
            // rule of the session layer applies there.
            if api::middleware::PRE_SESSION_ROUTES.contains(&template.as_str())
                && origin == Some(WEB_ORIGIN)
            {
                continue;
            }
            let mut request = Request::builder()
                .method(method.clone())
                .uri(&path)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &cookie);
            if let Some(origin) = origin {
                request = request.header(header::ORIGIN, origin);
            }
            if let Some(value) = csrf_header {
                request = request.header(identity::CSRF_HEADER, value);
            }
            let response = env.call(request.body(Body::from("{}")).unwrap()).await;
            assert_eq!(
                response.status(),
                StatusCode::FORBIDDEN,
                "{method} {template}: {case}"
            );
            assert_eq!(
                json_body(response).await["error"]["message"],
                "The request was refused.",
                "{method} {template}: {case}"
            );
            checked += 1;
        }
    }
    assert!(checked >= 20, "only {checked} checks ran");
    assert_eq!(env.live_sessions().await, 1, "nothing was changed");
    env.db.drop_database().await;
}

#[tokio::test]
async fn sign_in_routes_are_rate_limited_per_source() {
    let env = Env::with_throttle(SignInThrottle::with_quota(
        std::num::NonZeroU32::new(3).unwrap(),
        std::time::Duration::from_secs(60),
        0,
    ))
    .await;
    for _ in 0..3 {
        let response = env
            .call(post(
                "/v1/auth/login",
                json!({"purpose": "LOGIN"}),
                "",
                None,
            ))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        // Security m1: no cache may keep an auth answer (it carries a CSRF token).
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    }
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM auth_login_states")
        .fetch_one(env.db.migrator())
        .await
        .unwrap();
    // Security G2: the fourth start from the same source writes nothing.
    let response = env
        .call(post(
            "/v1/auth/login",
            json!({"purpose": "LOGIN"}),
            "",
            None,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(json_body(response).await["error"]["code"], "RATE_LIMITED");
    let response = env
        .call(post(
            "/v1/auth/callback",
            json!({"code": "c", "state": "s"}),
            "",
            None,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM auth_login_states")
        .fetch_one(env.db.migrator())
        .await
        .unwrap();
    assert_eq!(after, rows);
    // Other routes are not limited.
    let response = env
        .call(get_with(
            "/v1/auth/session",
            &session_cookie(&"a".repeat(43)),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    env.db.drop_database().await;
}

#[tokio::test]
async fn auth_routes_answer_503_without_sign_in_configured() {
    let response = send(
        common::app(),
        post("/v1/auth/login", json!({"purpose": "LOGIN"}), "", None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    // And a session cookie is never accepted then.
    let response = send(
        common::app(),
        get_with("/v1/auth/session", &session_cookie(&"a".repeat(43))),
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}
