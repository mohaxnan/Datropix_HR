//! T-0264 S4 through the real router, session layer, PostgreSQL and a fake Keycloak realm over real HTTP: the
//! invitation tracker reads where the real invitations stand (an invitation past its 48 hours reads EXPIRED with
//! no job), its counters equal its lists, and its bulk actions go through the same functions as the
//! single-invitation routes: send (work e-mail only), re-send (accepted rows skipped and named), cancel; drafts
//! with their pre-hire invitation; a caller without the right of a row gets FORBIDDEN for that row and nothing
//! is sent; another company's ids answer like unknown ones; no address reaches the audit. Every default role per
//! route is in tests/permission_matrix.rs; the rules per state in crates/people tests/invitations_db.rs.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;

use access::{DataScope, DefaultRole, Principal};
use api::throttle::SignInThrottle;
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, Response, StatusCode, header};
use common::{json_body, send};
use db::testing::TestDb;
use files::{Backend, Files, Storage};
use identity::testing::{FakeKeycloak, FakeLogin, WEB_ORIGIN};
use identity::{Identity, crypto};
use kernel::{SystemClock, TenantContext};
use secrets::{Keyring, LocalKek};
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
        let keyring = Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(7))));
        let files = Files::new(
            db.app_user().clone(),
            api::file_owners(db.app_user()),
            Some(Backend {
                storage: Storage::in_memory(),
                keyring: keyring.clone(),
            }),
        );
        let app = api::build_app_with_files(
            db.app_user().clone(),
            Some(Arc::new(identity)),
            throttle,
            Some(keyring),
            files,
        );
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

    async fn member(&self, tenant: TenantContext, role: DefaultRole, subject: &str) -> Principal {
        let principal =
            access::testing::member_with_role(self.db.migrator(), self.db.app_user(), tenant, role)
                .await;
        sqlx::query("UPDATE users SET kc_issuer = $1, kc_subject = $2 WHERE id = $3")
            .bind(self.kc.issuer.as_str())
            .bind(subject)
            .bind(principal.user_id.as_uuid())
            .execute(self.db.migrator())
            .await
            .unwrap();
        principal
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
        started_of(response).await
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
        self.call(signed(Method::GET, uri, token, &Value::Null))
            .await
    }

    async fn post(&self, uri: &str, body: Value, token: &str) -> Response<Body> {
        self.call(signed(Method::POST, uri, token, &body)).await
    }

    async fn start_invite(&self, invite_token: &str) -> Response<Body> {
        self.call(anonymous_post(
            "/v1/auth/invite",
            json!({ "token": invite_token }),
        ))
        .await
    }

    async fn started_invite(&self, invite_token: &str) -> Started {
        let response = self.start_invite(invite_token).await;
        assert_eq!(response.status(), StatusCode::OK);
        started_of(response).await
    }

    fn mailed_token(&self, n: usize) -> String {
        self.kc.actions_emails()[n].invite_token()
    }

    /// A draft of the company (the first step only).
    async fn draft(&self, hr: &str) -> String {
        let response = self
            .post(
                "/v1/people/employee-drafts",
                json!({ "first_name_ar": "موظف", "first_name_en": "New" }),
                hr,
            )
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        json_body(response).await["id"].as_str().unwrap().to_owned()
    }

    async fn invite(&self, hr: &str, draft: &str, email: &str, sections: Value) -> Response<Body> {
        self.post(
            &format!("/v1/people/employee-drafts/{draft}/prehire/invite"),
            json!({ "email": email, "sections": sections }),
            hr,
        )
        .await
    }

    /// The person accepts the n-th mailed invitation with a verified `email`; his session cookie and the body.
    async fn accept(&self, n: usize, email: &str) -> (String, Value) {
        let started = self.started_invite(&self.mailed_token(n)).await;
        let account = self
            .kc
            .accounts()
            .into_iter()
            .find(|account| account.email == email)
            .unwrap()
            .id;
        let mut login = FakeLogin::new(&account, "loa2");
        login.email = Some(email.into());
        let (response, _) = self.finish(&started, &login, None).await;
        assert_eq!(response.status(), StatusCode::OK);
        let token = set_cookie(&response, identity::SESSION_COOKIE).unwrap();
        let body = json_body(response).await;
        assert_eq!(body["result"], "SIGNED_IN", "{body}");
        (token, body)
    }
}

impl Env {
    async fn entity(&self, tenant: TenantContext) -> Uuid {
        let mut tx = db::testing::owner_tenant_tx(self.db.migrator(), &tenant)
            .await
            .unwrap();
        let id = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Entity') RETURNING id",
        )
        .bind(tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// An active employee with this work e-mail (or none).
    async fn employee(
        &self,
        tenant: TenantContext,
        entity: Uuid,
        code: &str,
        email: Option<&str>,
    ) -> String {
        let mut tx = db::testing::owner_tenant_tx(self.db.migrator(), &tenant)
            .await
            .unwrap();
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
               family_name_en, nationality, gender, hire_date, legal_entity_id, status, work_email) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', $2, 'SAU', 'MALE', DATE '2024-01-01', $3, 'ACTIVE', $4) \
             RETURNING id",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(code)
        .bind(entity)
        .bind(email)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id.to_string()
    }

    /// A company invitation to `email` that ran out two days ago and that nobody touched since.
    async fn stale_invite(&self, tenant: TenantContext, email: &str) {
        let mut tx = db::testing::owner_tenant_tx(self.db.migrator(), &tenant)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, created_at, expires_at, kind) \
             VALUES ($1, $2, ARRAY['employee'], sha256(gen_random_uuid()::text::bytea), \
                     now() - interval '4 days', now() - interval '2 days', 'member')",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(email)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// A member holding exactly `permissions` for the whole company, signed in.
    async fn member_with(
        &self,
        tenant: TenantContext,
        role: &str,
        permissions: &[&str],
        subject: &str,
    ) -> String {
        let mut tx = self.db.app_user().begin_tenant(&tenant).await.unwrap();
        let role_id: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور', 'Custom') RETURNING id",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(role)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        for permission in permissions {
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
        let principal = access::testing::member(
            self.db.migrator(),
            self.db.app_user(),
            tenant,
            &[(role, DataScope::All)],
        )
        .await;
        sqlx::query("UPDATE users SET kc_issuer = $1, kc_subject = $2 WHERE id = $3")
            .bind(self.kc.issuer.as_str())
            .bind(subject)
            .bind(principal.user_id.as_uuid())
            .execute(self.db.migrator())
            .await
            .unwrap();
        self.sign_in(subject, tenant).await
    }

    async fn rows(&self, token: &str, query: &str) -> Vec<Value> {
        let response = self
            .get(&format!("/v1/people/invitations{query}"), token)
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = json_body(response).await;
        assert_eq!(body["page"]["has_more"], false);
        body["items"].as_array().unwrap().clone()
    }

    async fn counts(&self, token: &str) -> Value {
        let response = self.get("/v1/people/invitations/counts", token).await;
        assert_eq!(response.status(), StatusCode::OK);
        json_body(response).await
    }

    /// A bulk action; its answer.
    async fn bulk(&self, token: &str, action: &str, body: Value) -> Value {
        let response = self
            .post(&format!("/v1/people/invitations/{action}"), body, token)
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        json_body(response).await
    }

    /// Every counter equals the length of the list filtered by its state.
    async fn assert_counters_match(&self, token: &str) -> Value {
        let counts = self.counts(token).await;
        for (state, field) in [
            ("NEVER_INVITED", "never_invited"),
            ("WAITING", "waiting"),
            ("ACCEPTED", "accepted"),
            ("EXPIRED", "expired"),
        ] {
            let rows = self.rows(token, &format!("?state={state}")).await;
            assert!(rows.iter().all(|row| row["state"] == state));
            assert_eq!(counts[field], json!(rows.len()), "{state}");
        }
        counts
    }
}

async fn started_of(response: Response<Body>) -> Started {
    let pre_session = set_cookie(&response, identity::PRE_SESSION_COOKIE).unwrap();
    let body = json_body(response).await;
    Started {
        authorize_url: body["authorize_url"].as_str().unwrap().to_owned(),
        csrf: body["csrf_token"].as_str().unwrap().to_owned(),
        pre_session,
    }
}

fn anonymous_post(uri: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, WEB_ORIGIN)
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// A request of a signed-in browser: session cookie, Origin, CSRF token, an idempotency key.
fn signed(method: Method, uri: &str, token: &str, body: &Value) -> Request<Body> {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(
            header::COOKIE,
            format!("{}={token}", identity::SESSION_COOKIE),
        )
        .header(header::ORIGIN, WEB_ORIGIN)
        .header(identity::CSRF_HEADER, crypto::csrf_token_for(token))
        .header("Idempotency-Key", Uuid::now_v7().to_string());
    if body.is_null() {
        builder.body(Body::empty()).unwrap()
    } else {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }
}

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

/// (outcome, code) of every result, in order.
fn outcomes(answer: &Value) -> Vec<(String, Option<String>)> {
    answer["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|result| {
            (
                result["outcome"].as_str().unwrap().to_owned(),
                result["code"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

fn outcome(outcome: &str, code: Option<&str>) -> (String, Option<String>) {
    (outcome.to_owned(), code.map(str::to_owned))
}

fn state_of<'a>(rows: &'a [Value], id: &str) -> &'a Value {
    rows.iter().find(|row| row["id"] == id).unwrap()
}

#[tokio::test]
async fn employees_are_sent_resent_and_cancelled_and_the_counters_follow() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Owner, "kc-owner").await;
    let owner = env.sign_in("kc-owner", tenant).await;
    let entity = env.entity(tenant).await;
    let first = env
        .employee(tenant, entity, "E-001", Some("first@example.test"))
        .await;
    let second = env
        .employee(tenant, entity, "E-002", Some("second@example.test"))
        .await;
    let no_address = env.employee(tenant, entity, "E-003", None).await;
    let stale = env
        .employee(tenant, entity, "E-004", Some("stale@example.test"))
        .await;
    let unknown = Uuid::now_v7().to_string();

    let counts = env.assert_counters_match(&owner).await;
    assert_eq!(counts["never_invited"], 4);
    assert_eq!(counts["limited"], false);

    // An invitation that ran out reads EXPIRED by itself: no job, no write since it was sent.
    env.stale_invite(tenant, "stale@example.test").await;
    let rows = env.rows(&owner, "").await;
    let row = state_of(&rows, &stale);
    assert_eq!(row["state"], "EXPIRED");
    assert_eq!(row["invite"]["standing"], "EXPIRED");
    assert_eq!(row["invite"]["kind"], "MEMBER");
    assert_eq!(env.assert_counters_match(&owner).await["expired"], 1);

    // Send: the work e-mail only; a row without one and an unknown id are skipped with their codes.
    let answer = env
        .bulk(
            &owner,
            "send",
            json!({ "ids": [first, second, no_address, unknown], "role_codes": ["employee"] }),
        )
        .await;
    assert_eq!(
        outcomes(&answer),
        [
            outcome("DONE", None),
            outcome("DONE", None),
            outcome("SKIPPED", Some("NO_WORK_EMAIL")),
            outcome("SKIPPED", Some("NOT_FOUND")),
        ]
    );
    assert_eq!(
        (&answer["done"], &answer["skipped"], &answer["failed"]),
        (&json!(2), &json!(2), &json!(0))
    );
    assert_eq!(answer["results"][3]["id"], unknown);
    assert_eq!(env.kc.actions_emails().len(), 2);
    let counts = env.assert_counters_match(&owner).await;
    assert_eq!(
        (
            &counts["never_invited"],
            &counts["waiting"],
            &counts["expired"]
        ),
        (&json!(1), &json!(2), &json!(1))
    );
    // A second send does not invite twice.
    let answer = env
        .bulk(
            &owner,
            "send",
            json!({ "ids": [first], "role_codes": ["employee"] }),
        )
        .await;
    assert_eq!(
        outcomes(&answer),
        [outcome("SKIPPED", Some("ALREADY_WAITING"))]
    );
    // A role the company does not have: the invitation route's own refusal, per row.
    let answer = env
        .bulk(
            &owner,
            "send",
            json!({ "ids": [stale], "role_codes": ["no_such_role"] }),
        )
        .await;
    assert_eq!(outcomes(&answer), [outcome("FAILED", Some("UNKNOWN_ROLE"))]);
    assert_eq!(env.kc.actions_emails().len(), 2);

    // The first person accepts: by default he leaves the list; ACCEPTED finds him, not linked yet.
    env.accept(0, "first@example.test").await;
    assert!(
        env.rows(&owner, "")
            .await
            .iter()
            .all(|row| row["id"] != first)
    );
    let accepted = env.rows(&owner, "?state=ACCEPTED").await;
    let row = state_of(&accepted, &first);
    assert_eq!(row["linked"], false);
    assert_eq!(row["invite"]["standing"], "ACCEPTED");

    // Re-send: accepted rows are skipped and named; the expired one gets a new link.
    let answer = env
        .bulk(
            &owner,
            "resend",
            json!({ "ids": [first, second, stale, no_address] }),
        )
        .await;
    assert_eq!(
        outcomes(&answer),
        [
            outcome("SKIPPED", Some("ALREADY_ACCEPTED")),
            outcome("DONE", None),
            outcome("DONE", None),
            outcome("SKIPPED", Some("NOT_INVITED")),
        ]
    );
    assert_eq!(
        (&answer["done"], &answer["skipped"], &answer["failed"]),
        (&json!(2), &json!(2), &json!(0))
    );
    assert_eq!(env.kc.actions_emails().len(), 4);
    let rows = env.rows(&owner, "?state=WAITING").await;
    assert_eq!(rows.len(), 2);
    assert_eq!(state_of(&rows, &stale)["invite"]["standing"], "PENDING");

    // Cancel: the link stops working; the row reads never invited and shows the cancelled invitation.
    let answer = env
        .bulk(&owner, "cancel", json!({ "ids": [second, first] }))
        .await;
    assert_eq!(
        outcomes(&answer),
        [
            outcome("DONE", None),
            outcome("SKIPPED", Some("ALREADY_ACCEPTED")),
        ]
    );
    let response = env.start_invite(&env.mailed_token(2)).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let rows = env.rows(&owner, "?state=NEVER_INVITED").await;
    assert_eq!(state_of(&rows, &second)["invite"]["standing"], "REVOKED");
    let counts = env.assert_counters_match(&owner).await;
    assert_eq!(
        (
            &counts["never_invited"],
            &counts["waiting"],
            &counts["accepted"],
            &counts["expired"]
        ),
        (&json!(2), &json!(1), &json!(1), &json!(0))
    );

    // No address in the answers of the bulk actions, nor in any audit row.
    assert!(!answer.to_string().contains("example.test"));
    let mut tx = db::testing::owner_tenant_tx(env.db.migrator(), &tenant)
        .await
        .unwrap();
    let (rows, with_address): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE coalesce(before_data::text, '') || coalesce(after_data::text, '') \
           LIKE '%example.test%') FROM audit_events WHERE action LIKE 'identity.invite.%'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(rows >= 5);
    assert_eq!(with_address, 0);

    // 400 for no id at all; unknown fields are refused.
    let response = env
        .post(
            "/v1/people/invitations/resend",
            json!({ "ids": [] }),
            &owner,
        )
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(error_code(response).await, "COUNT_OUT_OF_RANGE");
}

#[tokio::test]
async fn drafts_follow_their_pre_hire_invitation_and_each_row_needs_its_own_right() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::HrAdmin, "kc-hr").await;
    let hr = env.sign_in("kc-hr", tenant).await;
    let entity = env.entity(tenant).await;
    let employee = env
        .employee(tenant, entity, "E-001", Some("staff@example.test"))
        .await;
    let invited = env.draft(&hr).await;
    let untouched = env.draft(&hr).await;
    let response = env
        .invite(&hr, &invited, "new.hire@example.test", json!(["PERSONAL"]))
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    // Drafts first, last saved first; then the employee.
    let rows = env.rows(&hr, "").await;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2]["id"], employee);
    let row = state_of(&rows, &invited);
    assert_eq!(row["subject"], "DRAFT");
    assert_eq!(row["state"], "WAITING");
    assert_eq!(row["invite"]["kind"], "PREHIRE");
    assert!(row["work_email"].is_null());
    assert_eq!(state_of(&rows, &untouched)["state"], "NEVER_INVITED");
    assert!(!json!(rows).to_string().contains("new.hire@example.test"));
    env.assert_counters_match(&hr).await;

    // HR may enter employees but not hand out roles: the employee row is refused, nothing is sent;
    // the first invitation of a draft is sent from the draft.
    let answer = env
        .bulk(
            &hr,
            "send",
            json!({ "ids": [employee, untouched], "role_codes": ["employee"] }),
        )
        .await;
    assert_eq!(
        outcomes(&answer),
        [
            outcome("FAILED", Some("FORBIDDEN")),
            outcome("SKIPPED", Some("PREHIRE_FROM_DRAFT")),
        ]
    );
    assert_eq!(answer["failed"], 1);
    assert_eq!(env.kc.actions_emails().len(), 1);

    // Re-send and cancel of a draft are the draft's own routes.
    let answer = env
        .bulk(&hr, "resend", json!({ "ids": [invited, untouched] }))
        .await;
    assert_eq!(
        outcomes(&answer),
        [
            outcome("DONE", None),
            outcome("SKIPPED", Some("NOT_INVITED"))
        ]
    );
    assert_eq!(env.kc.actions_emails().len(), 2);
    let response = env.start_invite(&env.mailed_token(0)).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let answer = env.bulk(&hr, "cancel", json!({ "ids": [invited] })).await;
    assert_eq!(outcomes(&answer), [outcome("DONE", None)]);
    let response = env.start_invite(&env.mailed_token(1)).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = env
        .get(
            &format!("/v1/people/employee-drafts/{invited}/prehire"),
            &hr,
        )
        .await;
    assert_eq!(json_body(response).await["space"]["status"], "CLOSED");
    let rows = env.rows(&hr, "?state=NEVER_INVITED").await;
    assert_eq!(rows.len(), 3);
    env.assert_counters_match(&hr).await;
}

#[tokio::test]
async fn a_person_who_joined_his_space_is_accepted_and_never_cut_off_from_here() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::HrAdmin, "kc-hr").await;
    let hr = env.sign_in("kc-hr", tenant).await;
    let draft = env.draft(&hr).await;
    let response = env
        .invite(&hr, &draft, "new.hire@example.test", json!(["PERSONAL"]))
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let (me, _) = env.accept(0, "new.hire@example.test").await;

    assert!(env.rows(&hr, "").await.is_empty());
    let rows = env.rows(&hr, "?state=ACCEPTED").await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["linked"], true);
    for action in ["resend", "cancel"] {
        let answer = env.bulk(&hr, action, json!({ "ids": [draft] })).await;
        assert_eq!(
            outcomes(&answer),
            [outcome("SKIPPED", Some("ALREADY_ACCEPTED"))]
        );
    }
    // His session still works, and the tracker is not his to read.
    assert_eq!(
        env.get("/v1/prehire/me", &me).await.status(),
        StatusCode::OK
    );
    let response = env.get("/v1/people/invitations", &me).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn reading_alone_changes_nothing_and_another_company_is_unknown() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Owner, "kc-owner").await;
    let owner = env.sign_in("kc-owner", tenant).await;
    let entity = env.entity(tenant).await;
    let employee = env
        .employee(tenant, entity, "E-001", Some("staff@example.test"))
        .await;
    let draft = env.draft(&owner).await;

    // The read right alone: the employees, no draft, and no bulk action at all.
    let reader = env
        .member_with(tenant, "c_reader", &["people.employee.read"], "kc-reader")
        .await;
    let rows = env.rows(&reader, "").await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], employee);
    assert_eq!(env.counts(&reader).await["never_invited"], 1);
    for (action, body) in [
        (
            "send",
            json!({ "ids": [employee], "role_codes": ["employee"] }),
        ),
        ("resend", json!({ "ids": [employee, draft] })),
        ("cancel", json!({ "ids": [employee, draft] })),
    ] {
        let response = env
            .post(&format!("/v1/people/invitations/{action}"), body, &reader)
            .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{action}");
    }
    // Without any people right: nothing.
    env.member(tenant, DefaultRole::Employee, "kc-employee")
        .await;
    let plain = env.sign_in("kc-employee", tenant).await;
    for uri in ["/v1/people/invitations", "/v1/people/invitations/counts"] {
        assert_eq!(env.get(uri, &plain).await.status(), StatusCode::FORBIDDEN);
    }

    // Another company: this company's ids are unknown there, and its lists are empty.
    let other = env.tenant().await;
    env.member(other, DefaultRole::Owner, "kc-other").await;
    let stranger = env.sign_in("kc-other", other).await;
    assert!(env.rows(&stranger, "?state=NEVER_INVITED").await.is_empty());
    let answer = env
        .bulk(
            &stranger,
            "send",
            json!({ "ids": [employee, draft], "role_codes": ["employee"] }),
        )
        .await;
    assert_eq!(
        outcomes(&answer),
        [
            outcome("SKIPPED", Some("NOT_FOUND")),
            outcome("SKIPPED", Some("NOT_FOUND")),
        ]
    );
    assert!(env.kc.actions_emails().is_empty());
    assert_eq!(env.rows(&owner, "").await.len(), 2);
}
