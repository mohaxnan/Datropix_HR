//! T-0093 part 3: invitations and membership deactivate through the real router, on a real
//! PostgreSQL (the T-0091 doors, migration 0088) and a fake Keycloak realm over real HTTP (the
//! provisioning Admin API and the login). ADR-0017 D4.5: grant ≤ own, delivery through the
//! provisioning client (same answer for new and existing addresses), accept through the accept
//! door (expired / revoked / used / wrong e-mail / replay refused), cross-tenant isolation, and a
//! deactivated membership loses access. Every default role per endpoint. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeSet;
use std::sync::Arc;

use access::{DataScope, DefaultRole, Principal};
use api::throttle::SignInThrottle;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use common::{json_body, send};
use db::testing::TestDb;
use identity::testing::{FakeKeycloak, FakeLogin, WEB_ORIGIN};
use identity::{Identity, crypto};
use kernel::{SystemClock, TenantContext};
use serde_json::{Value, json};
use uuid::Uuid;

struct Env {
    db: TestDb,
    kc: FakeKeycloak,
    app: Router,
}

struct Started {
    authorize_url: String,
    csrf: String,
    pre_session: String,
}

impl Env {
    /// In-process requests share one rate-limit key: a budget the tests never reach.
    async fn new() -> Self {
        let db = TestDb::create().await;
        let kc = FakeKeycloak::start().await;
        let identity =
            Identity::new(kc.config(), db.app_user().clone(), Arc::new(SystemClock)).unwrap();
        let throttle = SignInThrottle::with_quota(
            std::num::NonZeroU32::new(10_000).unwrap(),
            std::time::Duration::from_millis(1),
            0,
        );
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

    async fn member_with(
        &self,
        tenant: TenantContext,
        roles: &[(&str, DataScope)],
        subject: &str,
    ) -> Principal {
        let principal =
            access::testing::member(self.db.migrator(), self.db.app_user(), tenant, roles).await;
        self.link(&principal, subject).await;
        principal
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

    async fn email_of(&self, principal: &Principal) -> String {
        sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
            .bind(principal.user_id.as_uuid())
            .fetch_one(self.db.migrator())
            .await
            .unwrap()
    }

    /// A company role with exactly `codes` (no default role has `platform.role.assign` without
    /// everything else).
    async fn custom_role(&self, tenant: TenantContext, code: &str, codes: &[&str]) {
        let mut tx = self.db.app_user().begin_tenant(&tenant).await.unwrap();
        let role_id: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور', 'Custom') RETURNING id",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(code)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        for permission in codes {
            sqlx::query(
                "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)",
            )
            .bind(tenant.tenant_id.as_uuid())
            .bind(role_id)
            .bind(permission)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }

    async fn call(&self, request: Request<Body>) -> Response<Body> {
        send(self.app.clone(), request).await
    }

    async fn start_login(&self) -> Started {
        let response = self
            .call(anonymous_post(
                "/v1/auth/login",
                json!({ "purpose": "LOGIN" }),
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

    async fn post_callback(
        &self,
        started: &Started,
        code: &str,
        state: &str,
        tenant: Option<TenantContext>,
    ) -> Response<Body> {
        let mut body = json!({ "code": code, "state": state });
        if let Some(tenant) = tenant {
            body["tenant_id"] = json!(tenant.tenant_id.as_uuid());
        }
        let request = Request::post("/v1/auth/callback")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ORIGIN, WEB_ORIGIN)
            .header(
                header::COOKIE,
                format!("{}={}", identity::PRE_SESSION_COOKIE, started.pre_session),
            )
            .header(identity::CSRF_HEADER, &started.csrf)
            .body(Body::from(body.to_string()))
            .unwrap();
        self.call(request).await
    }

    /// Keycloak login of `login` for `started`, then the callback.
    async fn finish(
        &self,
        started: &Started,
        login: &FakeLogin,
        tenant: Option<TenantContext>,
    ) -> (Response<Body>, (String, String)) {
        let (code, state) = self.kc.authorize(&started.authorize_url, login);
        let response = self.post_callback(started, &code, &state, tenant).await;
        (response, (code, state))
    }

    /// Signs `subject` in at LoA 2 (never a step-up) into `tenant`; answers the session cookie.
    async fn sign_in(&self, subject: &str, tenant: TenantContext) -> String {
        let started = self.start_login().await;
        let (response, _) = self
            .finish(&started, &FakeLogin::new(subject, "loa2"), Some(tenant))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        let token = set_cookie(&response, identity::SESSION_COOKIE).unwrap();
        assert_eq!(json_body(response).await["result"], "SIGNED_IN");
        token
    }

    async fn get(&self, uri: &str, token: &str) -> Response<Body> {
        let request = Request::get(uri)
            .header(header::COOKIE, session_cookie(token))
            .body(Body::empty())
            .unwrap();
        self.call(request).await
    }

    /// A state-changing request of a signed-in browser (Origin + CSRF token).
    async fn post(&self, uri: &str, body: Value, token: &str) -> Response<Body> {
        let request = Request::post(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ORIGIN, WEB_ORIGIN)
            .header(header::COOKIE, session_cookie(token))
            .header(identity::CSRF_HEADER, crypto::csrf_token_for(token))
            .body(Body::from(body.to_string()))
            .unwrap();
        self.call(request).await
    }

    async fn invite(&self, token: &str, email: &str, roles: &[&str]) -> Response<Body> {
        self.post(
            "/v1/access/invites",
            json!({ "email": email, "role_codes": roles }),
            token,
        )
        .await
    }

    /// `POST /v1/auth/invite` from a browser with no cookie of ours.
    async fn start_invite(&self, invite_token: &str) -> Response<Body> {
        self.call(anonymous_post(
            "/v1/auth/invite",
            json!({ "token": invite_token }),
        ))
        .await
    }

    async fn started_invite(&self, invite_token: &str) -> (Started, Value) {
        let response = self.start_invite(invite_token).await;
        assert_eq!(response.status(), StatusCode::OK);
        let pre_session = set_cookie(&response, identity::PRE_SESSION_COOKIE).unwrap();
        let body = json_body(response).await;
        let started = Started {
            authorize_url: body["authorize_url"].as_str().unwrap().to_owned(),
            csrf: body["csrf_token"].as_str().unwrap().to_owned(),
            pre_session,
        };
        (started, body)
    }

    async fn list(&self, token: &str) -> Vec<Value> {
        let response = self.get("/v1/access/invites", token).await;
        assert_eq!(response.status(), StatusCode::OK);
        json_body(response).await["items"]
            .as_array()
            .unwrap()
            .clone()
    }

    /// The token of the n-th (0-based) actions e-mail the fake realm received.
    fn mailed_token(&self, n: usize) -> String {
        self.kc.actions_emails()[n].invite_token()
    }

    async fn audited(&self, tenant: TenantContext, action: &str) -> i64 {
        let mut tx = self.db.app_user().begin_tenant(&tenant).await.unwrap();
        sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action = $1")
            .bind(action)
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    }

    async fn security_events(&self, kind: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM auth_security_events WHERE kind = $1")
            .bind(kind)
            .fetch_one(self.db.migrator())
            .await
            .unwrap()
    }

    async fn invite_rows(&self, tenant: TenantContext) -> i64 {
        let mut tx = self.db.app_user().begin_tenant(&tenant).await.unwrap();
        sqlx::query_scalar("SELECT count(*) FROM user_invites")
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    }

    async fn live_sessions_of(&self, principal: &Principal) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM sessions WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(principal.user_id.as_uuid())
        .fetch_one(self.db.migrator())
        .await
        .unwrap()
    }
}

fn anonymous_post(uri: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, WEB_ORIGIN)
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn session_cookie(token: &str) -> String {
    format!("{}={token}", identity::SESSION_COOKIE)
}

/// The value of `name` in the response's `Set-Cookie` headers (`None` if absent).
fn set_cookie(response: &Response<Body>, name: &str) -> Option<String> {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|value| value.to_str().unwrap().to_owned())
        .find(|line| line.starts_with(&format!("{name}=")))
        .map(|line| line.split(';').next().unwrap()[name.len() + 1..].to_owned())
}

async fn error_code(response: Response<Body>) -> String {
    json_body(response).await["error"]["details"][0]["code"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

fn keys(value: &Value) -> BTreeSet<String> {
    value.as_object().unwrap().keys().cloned().collect()
}

#[tokio::test]
async fn owner_sends_lists_resends_and_revokes_invitations() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    let owner = env.member(tenant, DefaultRole::Owner, "kc-owner").await;
    let token = env.sign_in("kc-owner", tenant).await;

    // A new address: Keycloak creates the account with the three actions and e-mails the link.
    let response = env
        .invite(
            &token,
            " New.Person@Example.TEST ",
            &["employee", "employee"],
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let first = json_body(response).await;
    assert_eq!(first["state"], "PENDING");
    assert_eq!(first["kind"], "MEMBER");
    assert_eq!(first["email"], "new.person@example.test");
    assert_eq!(first["role_codes"], json!(["employee"]));
    assert_eq!(
        first["invited_by_membership_id"],
        json!(owner.membership_id)
    );
    assert!(first["accepted_at"].is_null() && first["revoked_at"].is_null());
    let accounts = env.kc.accounts();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].email, "new.person@example.test");
    let emails = env.kc.actions_emails();
    assert_eq!(emails.len(), 1);
    assert_eq!(
        emails[0].actions,
        vec!["VERIFY_EMAIL", "UPDATE_PASSWORD", "CONFIGURE_TOTP"]
    );
    assert_eq!(emails[0].client_id, identity::testing::INVITE_CLIENT);
    assert!(
        emails[0]
            .redirect_uri
            .starts_with(&format!("{WEB_ORIGIN}/invite/accept?token="))
    );
    assert_eq!(emails[0].lifespan, 48 * 3600);
    // The token is stored only as SHA-256.
    let first_token = env.mailed_token(0);
    let mut tx = env.db.app_user().begin_tenant(&tenant).await.unwrap();
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM user_invites WHERE token_hash = $1")
        .bind(crypto::sha256(first_token.as_bytes()).as_slice())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    drop(tx);
    assert_eq!(stored, 1);
    assert_eq!(env.audited(tenant, "identity.invite.create").await, 1);
    assert_eq!(
        env.audited(tenant, "security_alert.user_invite.create")
            .await,
        1
    );

    // Inviting the same address again revokes the open invitation (one open per address).
    let response = env
        .invite(&token, "new.person@example.test", &["employee"])
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let second = json_body(response).await;
    let listed = env.list(&token).await;
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0]["id"], second["id"], "newest first");
    assert_eq!(listed[1]["id"], first["id"]);
    assert_eq!(listed[1]["state"], "REVOKED");
    assert_eq!(
        env.kc.accounts().len(),
        1,
        "the account is found, not made twice"
    );
    assert_eq!(
        env.start_invite(&first_token).await.status(),
        StatusCode::NOT_FOUND
    );

    // Resend: a NEW invitation (new link), the old one revoked.
    let response = env
        .post(
            &format!(
                "/v1/access/invites/{}/resend",
                second["id"].as_str().unwrap()
            ),
            json!({}),
            &token,
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let third = json_body(response).await;
    assert_ne!(third["id"], second["id"]);
    assert_eq!(third["state"], "PENDING");
    assert_eq!(third["role_codes"], json!(["employee"]));
    assert_eq!(env.kc.actions_emails().len(), 3);
    assert_ne!(env.mailed_token(2), env.mailed_token(1));
    let listed = env.list(&token).await;
    assert_eq!(listed[1]["state"], "REVOKED");
    assert_eq!(env.audited(tenant, "identity.invite.resend").await, 1);
    // A revoked invitation is not sent again.
    let response = env
        .post(
            &format!(
                "/v1/access/invites/{}/resend",
                second["id"].as_str().unwrap()
            ),
            json!({}),
            &token,
        )
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(error_code(response).await, "INVITE_REVOKED");

    // Revoke: the link stops working; a second revoke changes nothing.
    let revoke = format!(
        "/v1/access/invites/{}/revoke",
        third["id"].as_str().unwrap()
    );
    let response = env.post(&revoke, json!({}), &token).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["state"], "REVOKED");
    let response = env.post(&revoke, json!({}), &token).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(env.audited(tenant, "identity.invite.revoke").await, 1);
    assert_eq!(
        env.start_invite(&env.mailed_token(2)).await.status(),
        StatusCode::NOT_FOUND
    );

    // Unknown ids answer 404.
    let missing = format!("/v1/access/invites/{}/revoke", Uuid::now_v7());
    assert_eq!(
        env.post(&missing, json!({}), &token).await.status(),
        StatusCode::NOT_FOUND
    );
    env.db.drop_database().await;
}

#[tokio::test]
async fn answers_are_the_same_for_new_and_existing_addresses_and_input_is_checked() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Owner, "kc-owner").await;
    let token = env.sign_in("kc-owner", tenant).await;

    // AC-I3: an address that already has a Keycloak account gets the same answer; Keycloak is only
    // asked for the mailbox proof (no account made, no credential touched).
    env.kc.add_account("kc-existing", "existing@example.test");
    let new = json_body(
        env.invite(&token, "fresh@example.test", &["employee"])
            .await,
    )
    .await;
    let existing = json_body(
        env.invite(&token, "existing@example.test", &["employee"])
            .await,
    )
    .await;
    assert_eq!(keys(&new), keys(&existing));
    assert_eq!(new["state"], existing["state"]);
    let emails = env.kc.actions_emails();
    assert_eq!(emails[1].user_id, "kc-existing");
    assert_eq!(emails[1].actions, vec!["VERIFY_EMAIL"]);
    assert_eq!(env.kc.accounts().len(), 2);

    // Shape checks (400) before anything is written.
    let before = env.invite_rows(tenant).await;
    for (body, code) in [
        (
            json!({ "email": "not-an-address", "role_codes": ["employee"] }),
            "INVALID_EMAIL",
        ),
        (
            json!({ "email": "p@example.test", "role_codes": [] }),
            "COUNT_OUT_OF_RANGE",
        ),
        (
            json!({ "email": "p@example.test", "role_codes": ["owner"] }),
            "OWNER_NOT_INVITABLE",
        ),
        (
            json!({ "email": "p@example.test", "role_codes": ["no_such_role"] }),
            "UNKNOWN_ROLE",
        ),
    ] {
        let response = env.post("/v1/access/invites", body, &token).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{code}");
        assert_eq!(error_code(response).await, code);
    }
    let response = env
        .post(
            "/v1/access/invites",
            json!({ "email": "p@example.test", "role_codes": ["employee"], "extra": 1 }),
            &token,
        )
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(env.invite_rows(tenant).await, before);

    // Keycloak down: 503 and no invitation row (the row commits only after the e-mail order).
    env.kc.fail_users_api(Some(503));
    let response = env
        .invite(&token, "later@example.test", &["employee"])
        .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(env.invite_rows(tenant).await, before);
    env.kc.fail_users_api(None);
    env.db.drop_database().await;
}

#[tokio::test]
async fn an_inviter_never_grants_more_than_he_holds() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Owner, "kc-owner").await;
    let owner = env.sign_in("kc-owner", tenant).await;
    env.custom_role(
        tenant,
        "invite_admin",
        &[
            "platform.role.assign",
            "platform.role.read",
            "platform.user.read",
        ],
    )
    .await;
    env.custom_role(tenant, "viewer", &["platform.role.read"])
        .await;
    env.member_with(tenant, &[("invite_admin", DataScope::All)], "kc-delegate")
        .await;
    let delegate = env.sign_in("kc-delegate", tenant).await;
    env.member(tenant, DefaultRole::HrAdmin, "kc-hr-admin")
        .await;
    let hr_admin = env.sign_in("kc-hr-admin", tenant).await;

    // T-0040 AC-I1: within his own grants, yes; a role granting more, never (no row written).
    let response = env
        .invite(&delegate, "viewer@example.test", &["viewer"])
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let before = env.invite_rows(tenant).await;
    for roles in [vec!["hr_admin"], vec!["viewer", "hr_admin"]] {
        let response = env.invite(&delegate, "more@example.test", &roles).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{roles:?}");
    }
    assert_eq!(env.invite_rows(tenant).await, before);
    // Without `platform.role.assign` nothing is sent (HR admin by default).
    let response = env
        .invite(&hr_admin, "viewer2@example.test", &["viewer"])
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // Resending re-checks the roles against the one who resends.
    let high = json_body(env.invite(&owner, "high@example.test", &["hr_admin"]).await).await;
    let response = env
        .post(
            &format!("/v1/access/invites/{}/resend", high["id"].as_str().unwrap()),
            json!({}),
            &delegate,
        )
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // Deactivate follows the same rule: not a member holding more than the caller.
    let hr = env
        .member(tenant, DefaultRole::HrAdmin, "kc-hr-admin-2")
        .await;
    let owner_member = env.member(tenant, DefaultRole::Owner, "kc-owner-2").await;
    let viewer = env
        .member_with(tenant, &[("viewer", DataScope::All)], "kc-viewer")
        .await;
    for target in [&hr, &owner_member] {
        let response = env
            .post(
                &format!("/v1/access/users/{}/deactivate", target.membership_id),
                json!({}),
                &delegate,
            )
            .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    let response = env
        .post(
            &format!("/v1/access/users/{}/deactivate", viewer.membership_id),
            json!({}),
            &delegate,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    // The refusals leave a denial alert (the T-0107 limiter keeps one row per actor and window).
    assert_eq!(
        env.audited(tenant, "security_alert.role_assignment.denied")
            .await,
        1
    );
    env.db.drop_database().await;
}

#[tokio::test]
async fn every_default_role_per_endpoint() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    // Anonymous: 401.
    let request = Request::get("/v1/access/invites")
        .body(Body::empty())
        .unwrap();
    assert_eq!(env.call(request).await.status(), StatusCode::UNAUTHORIZED);
    for (n, role) in DefaultRole::ALL.into_iter().enumerate() {
        let subject = format!("kc-role-{n}");
        env.member(tenant, role, &subject).await;
        let token = env.sign_in(&subject, tenant).await;
        let reads = matches!(role, DefaultRole::Owner | DefaultRole::HrAdmin);
        let writes = role == DefaultRole::Owner;
        let expect = |allowed: bool, ok: StatusCode| {
            if allowed { ok } else { StatusCode::FORBIDDEN }
        };

        let status = env.get("/v1/access/invites", &token).await.status();
        assert_eq!(status, expect(reads, StatusCode::OK), "{role:?} list");
        let response = env
            .invite(&token, &format!("person-{n}@example.test"), &["employee"])
            .await;
        assert_eq!(
            response.status(),
            expect(writes, StatusCode::CREATED),
            "{role:?} create"
        );
        let target = env
            .member(tenant, DefaultRole::Employee, &format!("kc-target-{n}"))
            .await;
        let deactivate = format!("/v1/access/users/{}/deactivate", target.membership_id);
        let response = env.post(&deactivate, json!({}), &token).await;
        assert_eq!(
            response.status(),
            expect(writes, StatusCode::OK),
            "{role:?} deactivate"
        );
        let reactivate = format!("/v1/access/users/{}/reactivate", target.membership_id);
        let response = env.post(&reactivate, json!({}), &token).await;
        assert_eq!(
            response.status(),
            expect(writes, StatusCode::OK),
            "{role:?} reactivate"
        );
    }
    env.db.drop_database().await;
}

#[tokio::test]
async fn a_new_person_accepts_once_and_signs_in() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Owner, "kc-owner").await;
    let owner = env.sign_in("kc-owner", tenant).await;
    let invite = json_body(
        env.invite(&owner, "new.person@example.test", &["employee"])
            .await,
    )
    .await;
    let invite_token = env.mailed_token(0);
    let account = env.kc.accounts()[0].id.clone();

    // The link: the company and address, and a round trip with fresh credentials.
    let (started, body) = env.started_invite(&invite_token).await;
    assert_eq!(body["tenant_name_en"], "Synthetic Co");
    assert_eq!(body["email"], "new.person@example.test");
    let params = identity::testing::query(&started.authorize_url);
    assert_eq!(params["prompt"], "login");
    assert_eq!(params["max_age"], "0");

    // Keycloak: the person finished the actions (verified mailbox) and signs in.
    let mut login = FakeLogin::new(&account, "loa2");
    login.email = Some("new.person@example.test".into());
    let (response, (code, state)) = env.finish(&started, &login, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let session = set_cookie(&response, identity::SESSION_COOKIE).unwrap();
    let body = json_body(response).await;
    assert_eq!(body["result"], "SIGNED_IN", "{body}");
    assert_eq!(
        body["session"]["tenant_id"],
        json!(tenant.tenant_id.as_uuid())
    );
    assert_eq!(
        body["session"]["memberships"][0]["role_codes"],
        json!(["employee"])
    );
    let linked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM users WHERE kc_subject = $1 AND email = 'new.person@example.test'",
    )
    .bind(&account)
    .fetch_one(env.db.migrator())
    .await
    .unwrap();
    assert_eq!(linked, 1);
    assert_eq!(env.audited(tenant, "identity.invite.accept").await, 1);
    assert_eq!(env.security_events("invite_accepted").await, 1);
    assert_eq!(
        env.get("/v1/auth/session", &session).await.status(),
        StatusCode::OK
    );
    let listed = env.list(&owner).await;
    assert_eq!(listed[0]["id"], invite["id"]);
    assert_eq!(listed[0]["state"], "ACCEPTED");

    // Replay of the same callback: the login state was used once.
    let response = env.post_callback(&started, &code, &state, None).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    // The used link opens nothing any more.
    let refused_before = env.security_events("invite_accept_refused").await;
    assert_eq!(
        env.start_invite(&invite_token).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        env.security_events("invite_accept_refused").await,
        refused_before + 1
    );
    // An accepted invitation is neither resent nor revoked.
    let id = invite["id"].as_str().unwrap();
    for action in ["resend", "revoke"] {
        let response = env
            .post(
                &format!("/v1/access/invites/{id}/{action}"),
                json!({}),
                &owner,
            )
            .await;
        assert_eq!(response.status(), StatusCode::CONFLICT, "{action}");
        assert_eq!(error_code(response).await, "INVITE_ACCEPTED");
    }
    env.db.drop_database().await;
}

#[tokio::test]
async fn an_existing_person_joins_a_second_company() {
    let env = Env::new().await;
    let first = env.tenant().await;
    let second = env.tenant().await;
    let person = env.member(first, DefaultRole::Employee, "kc-person").await;
    let email = env.email_of(&person).await;
    env.kc.add_account("kc-person", &email);
    env.member(second, DefaultRole::Owner, "kc-owner").await;
    let owner = env.sign_in("kc-owner", second).await;
    let response = env.invite(&owner, &email, &["manager"]).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(env.kc.actions_emails()[0].actions, vec!["VERIFY_EMAIL"]);

    let (started, _) = env.started_invite(&env.mailed_token(0)).await;
    let mut login = FakeLogin::new("kc-person", "loa2");
    login.email = Some(email.clone());
    let (response, _) = env.finish(&started, &login, None).await;
    let body = json_body(response).await;
    assert_eq!(body["result"], "SIGNED_IN", "{body}");
    assert_eq!(
        body["session"]["tenant_id"],
        json!(second.tenant_id.as_uuid())
    );
    assert_eq!(body["session"]["memberships"].as_array().unwrap().len(), 2);
    env.db.drop_database().await;
}

#[tokio::test]
async fn expired_revoked_and_mismatched_acceptances_are_refused() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Owner, "kc-owner").await;
    let owner = env.sign_in("kc-owner", tenant).await;

    // Expired: a row past its 48 hours (written as the owner; the API never back-dates).
    let expired_token = crypto::random_token().unwrap();
    let mut tx = db::testing::owner_tenant_tx(env.db.migrator(), &tenant)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, created_at, expires_at) \
         VALUES ($1, 'late@example.test', ARRAY['employee'], $2, now() - interval '3 days', now() - interval '1 day')",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(crypto::sha256(expired_token.as_bytes()).as_slice())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        env.start_invite(&expired_token).await.status(),
        StatusCode::NOT_FOUND
    );
    let listed = env.list(&owner).await;
    assert_eq!(listed[0]["state"], "EXPIRED");
    // An expired one may be sent again (a new link).
    let response = env
        .post(
            &format!(
                "/v1/access/invites/{}/resend",
                listed[0]["id"].as_str().unwrap()
            ),
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    // Unknown or malformed tokens: the same 404.
    for token in ["", "short", &crypto::random_token().unwrap()] {
        assert_eq!(
            env.start_invite(token).await.status(),
            StatusCode::NOT_FOUND
        );
    }

    // Revoked between the link and the login: the accept door refuses.
    let pending = json_body(env.invite(&owner, "a@example.test", &["employee"]).await).await;
    let token_a = env.mailed_token(1);
    let (started, _) = env.started_invite(&token_a).await;
    let response = env
        .post(
            &format!(
                "/v1/access/invites/{}/revoke",
                pending["id"].as_str().unwrap()
            ),
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let account_a = env.kc.accounts()[1].id.clone();
    let mut login = FakeLogin::new(&account_a, "loa2");
    login.email = Some("a@example.test".into());
    let refused_before = env.security_events("invite_accept_refused").await;
    let (response, _) = env.finish(&started, &login, None).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        env.security_events("invite_accept_refused").await,
        refused_before + 1
    );

    // Another e-mail at the login, or an unverified mailbox: refused, the invitation stays open.
    let open = json_body(env.invite(&owner, "b@example.test", &["employee"]).await).await;
    let token_b = env.mailed_token(2);
    let account_b = env.kc.accounts()[2].id.clone();
    let mut other_email = FakeLogin::new(&account_b, "loa2");
    other_email.email = Some("someone.else@example.test".into());
    let mut unverified = FakeLogin::new(&account_b, "loa2");
    unverified.email = Some("b@example.test".into());
    unverified.extra = vec![("email_verified", json!(false))];
    let mut no_email = FakeLogin::new(&account_b, "loa2");
    no_email.email = None;
    for login in [other_email, unverified, no_email] {
        let (started, _) = env.started_invite(&token_b).await;
        let (response, _) = env.finish(&started, &login, None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let listed = env.list(&owner).await;
    let row = listed.iter().find(|row| row["id"] == open["id"]).unwrap();
    assert_eq!(row["state"], "PENDING");
    // A brokered login never accepts (D4.5: no SSO connection yet).
    let mut brokered = FakeLogin::new(&account_b, "loa2");
    brokered.email = Some("b@example.test".into());
    brokered.extra = vec![("identity_provider", json!("customer-idp"))];
    let (started, _) = env.started_invite(&token_b).await;
    let (response, _) = env.finish(&started, &brokered, None).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    env.db.drop_database().await;
}

#[tokio::test]
async fn one_company_never_reaches_the_invitations_or_users_of_another() {
    let env = Env::new().await;
    let a = env.tenant().await;
    let b = env.tenant().await;
    env.member(a, DefaultRole::Owner, "kc-owner-a").await;
    env.member(b, DefaultRole::Owner, "kc-owner-b").await;
    let member_a = env.member(a, DefaultRole::Employee, "kc-member-a").await;
    let owner_a = env.sign_in("kc-owner-a", a).await;
    let owner_b = env.sign_in("kc-owner-b", b).await;
    let invite = json_body(env.invite(&owner_a, "x@example.test", &["employee"]).await).await;
    let id = invite["id"].as_str().unwrap();

    assert!(env.list(&owner_b).await.is_empty());
    for action in ["resend", "revoke"] {
        let response = env
            .post(
                &format!("/v1/access/invites/{id}/{action}"),
                json!({}),
                &owner_b,
            )
            .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{action}");
    }
    for action in ["deactivate", "reactivate"] {
        let response = env
            .post(
                &format!("/v1/access/users/{}/{action}", member_a.membership_id),
                json!({}),
                &owner_b,
            )
            .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{action}");
    }
    // Company A's invitation is untouched and its link still opens company A only.
    let listed = env.list(&owner_a).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["state"], "PENDING");
    let (_, body) = env.started_invite(&env.mailed_token(0)).await;
    assert_eq!(body["email"], "x@example.test");
    env.db.drop_database().await;
}

#[tokio::test]
async fn a_deactivated_membership_loses_access() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    let owner_member = env.member(tenant, DefaultRole::Owner, "kc-owner").await;
    let employee = env
        .member(tenant, DefaultRole::Employee, "kc-employee")
        .await;
    let owner = env.sign_in("kc-owner", tenant).await;
    let session = env.sign_in("kc-employee", tenant).await;
    assert_eq!(
        env.get("/v1/auth/session", &session).await.status(),
        StatusCode::OK
    );

    let deactivate = format!("/v1/access/users/{}/deactivate", employee.membership_id);
    let response = env.post(&deactivate, json!({}), &owner).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["status"], "SUSPENDED");
    assert_eq!(body["membership_id"], json!(employee.membership_id));
    // The live session ends at once (revoked, not just refused) and no new one opens.
    assert_eq!(env.live_sessions_of(&employee).await, 0);
    assert_eq!(
        env.get("/v1/auth/session", &session).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let started = env.start_login().await;
    let (response, _) = env
        .finish(&started, &FakeLogin::new("kc-employee", "loa2"), None)
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(env.audited(tenant, "access.membership.deactivate").await, 1);
    assert_eq!(
        env.audited(tenant, "security_alert.membership.deactivate")
            .await,
        1
    );
    // Again: answered as is, nothing written.
    let response = env.post(&deactivate, json!({}), &owner).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(env.audited(tenant, "access.membership.deactivate").await, 1);

    // Reactivated: the old session stays dead, a new sign-in works.
    let reactivate = format!("/v1/access/users/{}/reactivate", employee.membership_id);
    let response = env.post(&reactivate, json!({}), &owner).await;
    assert_eq!(json_body(response).await["status"], "ACTIVE");
    assert_eq!(
        env.get("/v1/auth/session", &session).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let again = env.sign_in("kc-employee", tenant).await;
    assert_eq!(
        env.get("/v1/auth/session", &again).await.status(),
        StatusCode::OK
    );

    // Not one's own membership; unknown ids 404.
    let own = format!("/v1/access/users/{}/deactivate", owner_member.membership_id);
    let response = env.post(&own, json!({}), &owner).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(error_code(response).await, "OWN_MEMBERSHIP");
    let unknown = format!("/v1/access/users/{}/deactivate", Uuid::now_v7());
    assert_eq!(
        env.post(&unknown, json!({}), &owner).await.status(),
        StatusCode::NOT_FOUND
    );
    env.db.drop_database().await;
}
