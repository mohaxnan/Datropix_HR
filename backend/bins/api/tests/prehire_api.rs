//! T-0264 S1 through the real router, session layer, PostgreSQL (migration 0090, the accept door) and a fake
//! Keycloak realm over real HTTP: HR invites a draft's person; he accepts into a pre-hire membership with no role;
//! his session reaches only `PREHIRE_ALLOWED` (a route added later fails
//! `a_new_hire_reaches_only_his_own_space` until it is refused or listed on purpose); his papers go through the
//! files module's content check and count only once checked; another new hire, an employee and another company
//! reach nothing; he opens his own papers and no other file; used, revoked, expired and replayed invitations open nothing; cancel ends his access; an inviter
//! who is deactivated loses his open invitations. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;

use access::{DefaultRole, Principal};
use api::throttle::SignInThrottle;
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, Response, StatusCode, header};
use common::{json_body, send};
use db::testing::TestDb;
use files::content::sha256_of;
use files::scan::SAMPLE_PDF;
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

    async fn put(&self, uri: &str, body: Value, token: &str) -> Response<Body> {
        self.call(signed(Method::PUT, uri, token, &body)).await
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

    /// The files module's verdict, as the scan job leaves it.
    async fn mark_clean(&self, tenant: TenantContext, file_id: &str) {
        let mut tx = db::testing::owner_tenant_tx(self.db.migrator(), &tenant)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE files SET status = 'CLEAN', scanned_at = now(), scanner = 'test' WHERE id = $1",
        )
        .bind(Uuid::parse_str(file_id).unwrap())
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}

impl Env {
    /// A checked file of record kind `owner_type` (a record that does not exist), sent in the name of
    /// the person of pre-hire space `space`: the worst case for the new hire's link routes.
    async fn clean_file_of(&self, tenant: TenantContext, owner_type: &str, space: &Value) -> Uuid {
        let space = Uuid::parse_str(space.as_str().unwrap()).unwrap();
        let mut tx = db::testing::owner_tenant_tx(self.db.migrator(), &tenant)
            .await
            .unwrap();
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
             status, uploaded_by_membership_id, uploaded_at, scanned_at, scanner) \
             SELECT tenant_id, $2, gen_random_uuid(), 'synthetic.pdf', 'application/pdf', $3, $4, 'CLEAN', \
             membership_id, now(), now(), 'test' FROM prehire_spaces WHERE id = $1 RETURNING id",
        )
        .bind(space)
        .bind(owner_type)
        .bind(i64::try_from(SAMPLE_PDF.len()).unwrap())
        .bind(sha256_of(SAMPLE_PDF))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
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

fn content(file_id: &str, token: &str, bytes: Vec<u8>) -> Request<Body> {
    Request::builder()
        .method(Method::PUT)
        .uri(format!("/v1/files/{file_id}/content"))
        .header(
            header::COOKIE,
            format!("{}={token}", identity::SESSION_COOKIE),
        )
        .header(header::ORIGIN, WEB_ORIGIN)
        .header(identity::CSRF_HEADER, crypto::csrf_token_for(token))
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from(bytes))
        .unwrap()
}

fn declaration(paper: &str, bytes: &[u8]) -> Value {
    let sha256: String = sha256_of(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    json!({
        "owner_type": "prehire_paper",
        "owner_id": paper,
        "file_name": "synthetic-id-copy.pdf",
        "content_type": "application/pdf",
        "size_bytes": bytes.len(),
        "sha256": sha256,
    })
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

async fn error_code(response: Response<Body>) -> String {
    json_body(response).await["error"]["details"][0]["code"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

#[tokio::test]
async fn a_new_hire_reaches_only_his_own_space() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::HrAdmin, "kc-hr").await;
    let hr = env.sign_in("kc-hr", tenant).await;

    // The company asks for the IBAN and one paper.
    let response = env
        .put(
            "/v1/people/prehire-form",
            json!({
                "fields": [{ "code": "iban", "required": true }],
                "papers": [{ "name_ar": "صورة الهوية", "name_en": "ID copy", "required": true }],
            }),
            &hr,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let draft = env.draft(&hr).await;
    let response = env
        .invite(
            &hr,
            &draft,
            "new.hire@example.test",
            json!(["BANK", "PAPERS"]),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let sent = json_body(response).await;
    assert_eq!(sent["invite"]["kind"], "PREHIRE");
    assert_eq!(sent["invite"]["role_codes"], json!([]));
    assert_eq!(sent["space"]["status"], "OPEN");
    assert_eq!(sent["space"]["joined"], false);
    let paper = sent["space"]["papers"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        env.kc.actions_emails()[0].client_id,
        identity::testing::INVITE_CLIENT
    );

    // He accepts: a pre-hire membership with no role and no permission.
    let (me, body) = env.accept(0, "new.hire@example.test").await;
    assert_eq!(body["session"]["membership_kind"], "PREHIRE");
    assert_eq!(body["session"]["permissions"], json!([]));
    assert_eq!(body["session"]["memberships"][0]["role_codes"], json!([]));

    // Every documented route outside the allow-list refuses his session before it runs.
    let (_, document) = api::routes::documented().split_for_parts();
    let operations = api::routes::DocumentedOperations::of(&document);
    let mut refused = 0;
    for (method, template) in operations.iter() {
        if api::middleware::prehire_allowed(method, template) {
            continue;
        }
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
        let (status, body) = status_and_body(
            env.call(signed(method.clone(), &path, &me, &json!({})))
                .await,
        )
        .await;
        assert_eq!(
            (status, body["error"]["details"][0]["code"].as_str()),
            (StatusCode::FORBIDDEN, Some("PREHIRE_ONLY")),
            "{method} {template} answered {status} {body}: refuse it for a new hire or list it on purpose"
        );
        refused += 1;
    }
    assert!(refused > 100, "only {refused} routes walked");

    // His own space: the notice first (naming the company once it has a display name), then his entries.
    let response = env.get("/v1/prehire/me", &me).await;
    assert_eq!(response.status(), StatusCode::OK);
    let own = json_body(response).await;
    assert_eq!(own["space"]["id"], sent["space"]["id"]);
    assert_eq!(own["company_name_ar"], Value::Null);
    let response = env
        .put(
            "/v1/tenancy/company-profile",
            json!({ "display_name_ar": "شركة تجريبية للاختبار", "display_name_en": "Synthetic Test Co" }),
            &hr,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let own = json_body(env.get("/v1/prehire/me", &me).await).await;
    assert_eq!(own["company_name_ar"], "شركة تجريبية للاختبار");
    assert_eq!(own["company_name_en"], "Synthetic Test Co");
    let notice = own["space"]["privacy_notice_version"].clone();
    let response = env
        .post("/v1/prehire/me/privacy", json!({ "version": notice }), &me)
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let version = json_body(response).await["space"]["version"].clone();
    let response = env
        .put(
            "/v1/prehire/me/submission",
            json!({ "version": version, "data": { "iban": "SA0380000000608010167519" } }),
            &me,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let version = json_body(response).await["space"]["version"].clone();

    // A file whose bytes are not the declared PDF is refused by the content check.
    let fake = b"GIF89a synthetic, not a PDF".to_vec();
    let response = env.post("/v1/files", declaration(&paper, &fake), &me).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let fake_id = json_body(response).await["id"].as_str().unwrap().to_owned();
    let response = env.call(content(&fake_id, &me, fake)).await;
    assert!(!response.status().is_success(), "{}", response.status());
    // The real one goes in, waits for its check, and only then counts.
    let response = env
        .post("/v1/files", declaration(&paper, SAMPLE_PDF), &me)
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let file_id = json_body(response).await["id"].as_str().unwrap().to_owned();
    let response = env.call(content(&file_id, &me, SAMPLE_PDF.to_vec())).await;
    assert!(response.status().is_success(), "{}", response.status());
    let response = env
        .post("/v1/prehire/me/submit", json!({ "version": version }), &me)
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(error_code(response).await, "BEING_CHECKED");
    env.mark_clean(tenant, &file_id).await;
    let response = env
        .post("/v1/prehire/me/submit", json!({ "version": version }), &me)
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["space"]["status"], "SUBMITTED");

    // Another new hire of the same company: his own space, never the first one's papers.
    let second_draft = env.draft(&hr).await;
    let response = env
        .invite(
            &hr,
            &second_draft,
            "second.hire@example.test",
            json!(["PERSONAL"]),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let (other, _) = env.accept(1, "second.hire@example.test").await;
    let response = env.get("/v1/prehire/me", &other).await;
    assert_eq!(
        json_body(response).await["space"]["draft_id"],
        json!(second_draft)
    );
    let list = format!("/v1/files?owner_type=prehire_paper&owner_id={paper}");
    assert_eq!(env.get(&list, &other).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        env.get(&format!("/v1/files/{file_id}"), &other)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let response = env
        .post("/v1/files", declaration(&paper, SAMPLE_PDF), &other)
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    // He opens his own paper, also once it is sent; another new hire gets no link to it.
    let links = format!("/v1/files/{file_id}/links");
    let response = env.post(&links, Value::Null, &me).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let url = json_body(response).await["url"]
        .as_str()
        .unwrap()
        .to_owned();
    let response = env.get(&url, &me).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = http_body_util::BodyExt::collect(response.into_body())
        .await
        .unwrap()
        .to_bytes();
    assert_eq!(bytes.as_ref(), SAMPLE_PDF);
    assert_eq!(
        env.post(&links, Value::Null, &other).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(env.get(&url, &other).await.status(), StatusCode::NOT_FOUND);
    // A file of an employee's record, even one he is named as the sender of: no link.
    let foreign = env
        .clean_file_of(tenant, "employment_event_paper", &sent["space"]["id"])
        .await;
    let response = env
        .post(&format!("/v1/files/{foreign}/links"), Value::Null, &me)
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    // HR sees the state and the papers, never adds one.
    let response = env
        .get(&format!("/v1/people/employee-drafts/{draft}/prehire"), &hr)
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let status = json_body(response).await;
    assert_eq!(status["space"]["status"], "SUBMITTED");
    assert_eq!(status["invite"]["state"], "ACCEPTED");
    assert_eq!(env.get(&list, &hr).await.status(), StatusCode::OK);
    assert_eq!(
        env.post(&links, Value::Null, &hr).await.status(),
        StatusCode::CREATED
    );
    let response = env
        .post("/v1/files", declaration(&paper, SAMPLE_PDF), &hr)
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // An employee of the company reaches none of it; another company does not learn the draft exists.
    env.member(tenant, DefaultRole::Employee, "kc-employee")
        .await;
    let employee = env.sign_in("kc-employee", tenant).await;
    for uri in [
        "/v1/people/prehire-form".to_owned(),
        format!("/v1/people/employee-drafts/{draft}/prehire"),
    ] {
        assert_eq!(
            env.get(&uri, &employee).await.status(),
            StatusCode::FORBIDDEN,
            "{uri}"
        );
    }
    assert_eq!(
        env.get(&list, &employee).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        env.get("/v1/prehire/me", &employee).await.status(),
        StatusCode::NOT_FOUND
    );
    let tenant_b = env.tenant().await;
    env.member(tenant_b, DefaultRole::HrAdmin, "kc-hr-b").await;
    let hr_b = env.sign_in("kc-hr-b", tenant_b).await;
    assert_eq!(
        env.get(
            &format!("/v1/people/employee-drafts/{draft}/prehire"),
            &hr_b
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        env.post(
            &format!("/v1/people/employee-drafts/{draft}/prehire/cancel"),
            json!({}),
            &hr_b
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(env.get(&list, &hr_b).await.status(), StatusCode::NOT_FOUND);

    // HR cancels the second space: his access ends now.
    let response = env
        .post(
            &format!("/v1/people/employee-drafts/{second_draft}/prehire/cancel"),
            json!({}),
            &hr,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["space"]["status"], "CLOSED");
    assert_eq!(
        env.get("/v1/prehire/me", &other).await.status(),
        StatusCode::UNAUTHORIZED
    );
    env.db.drop_database().await;
}

#[tokio::test]
async fn used_revoked_expired_and_replayed_invitations_open_nothing() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Owner, "kc-owner").await;
    let owner = env.sign_in("kc-owner", tenant).await;

    // The company invitation routes never send a pre-hire one.
    let response = env
        .post(
            "/v1/access/invites",
            json!({ "email": "x@example.test", "role_codes": ["employee"], "kind": "PREHIRE" }),
            &owner,
        )
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(error_code(response).await, "PREHIRE_INVITE");

    // Used: the link opens nothing any more; the replayed callback is refused; no resend.
    let first = env.draft(&owner).await;
    let response = env
        .invite(&owner, &first, "used@example.test", json!(["PERSONAL"]))
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let token = env.mailed_token(0);
    let started = env.started_invite(&token).await;
    let account = env.kc.accounts()[0].id.clone();
    let mut login = FakeLogin::new(&account, "loa2");
    login.email = Some("used@example.test".into());
    let (response, (code, state)) = env.finish(&started, &login, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        env.post_callback(&started, &code, &state, None)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        env.start_invite(&token).await.status(),
        StatusCode::NOT_FOUND
    );
    let response = env
        .post(
            &format!("/v1/people/employee-drafts/{first}/prehire/resend"),
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(error_code(response).await, "INVITE_ACCEPTED");
    let response = env
        .invite(&owner, &first, "used@example.test", json!(["BANK"]))
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(error_code(response).await, "ALREADY_JOINED");

    // Resent: the old link stops working. Another open invitation to the address: refused.
    let second = env.draft(&owner).await;
    let response = env
        .invite(&owner, &second, "late@example.test", json!(["PERSONAL"]))
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let third = env.draft(&owner).await;
    let response = env
        .invite(&owner, &third, "late@example.test", json!(["PERSONAL"]))
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(error_code(response).await, "INVITE_OPEN");
    let response = env
        .post(
            &format!("/v1/people/employee-drafts/{second}/prehire/resend"),
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let old = env.mailed_token(1);
    let new = env.mailed_token(2);
    assert_ne!(old, new);
    assert_eq!(env.start_invite(&old).await.status(), StatusCode::NOT_FOUND);

    // Cancelled between the link and the login: the accept door refuses.
    let started = env.started_invite(&new).await;
    let response = env
        .post(
            &format!("/v1/people/employee-drafts/{second}/prehire/cancel"),
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["invite"]["state"], "REVOKED");
    let account = env
        .kc
        .accounts()
        .into_iter()
        .find(|account| account.email == "late@example.test")
        .unwrap()
        .id;
    let mut login = FakeLogin::new(&account, "loa2");
    login.email = Some("late@example.test".into());
    let (response, _) = env.finish(&started, &login, None).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // Expired: the invitation of the space is closed and a newer one whose 48 hours are over takes its place
    // (written as the owner: the API never back-dates, and an invitation row is never edited but closed once).
    let response = env
        .invite(&owner, &third, "expired@example.test", json!(["PERSONAL"]))
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let space_id =
        Uuid::parse_str(json_body(response).await["space"]["id"].as_str().unwrap()).unwrap();
    let expired = crypto::random_token().unwrap();
    let mut tx = db::testing::owner_tenant_tx(env.db.migrator(), &tenant)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE user_invites SET revoked_at = clock_timestamp() WHERE prehire_space_id = $1",
    )
    .bind(space_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, created_at, expires_at, \
         invited_by_membership_id, kind, prehire_space_id) \
         SELECT tenant_id, email, '{}', $2, created_at + interval '1 millisecond', created_at + interval '2 milliseconds', \
         invited_by_membership_id, 'prehire', prehire_space_id FROM user_invites WHERE prehire_space_id = $1",
    )
    .bind(space_id)
    .bind(crypto::sha256(expired.as_bytes()).as_slice())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        env.start_invite(&expired).await.status(),
        StatusCode::NOT_FOUND
    );
    let response = env
        .get(
            &format!("/v1/people/employee-drafts/{third}/prehire"),
            &owner,
        )
        .await;
    assert_eq!(json_body(response).await["invite"]["state"], "EXPIRED");
    let response = env
        .post(
            &format!("/v1/people/employee-drafts/{third}/prehire/resend"),
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(
        env.start_invite(&env.mailed_token(4)).await.status(),
        StatusCode::OK
    );
    env.db.drop_database().await;
}

#[tokio::test]
async fn a_deactivated_inviter_loses_his_open_invitations() {
    let env = Env::new().await;
    let tenant = env.tenant().await;
    env.member(tenant, DefaultRole::Owner, "kc-owner").await;
    let owner = env.sign_in("kc-owner", tenant).await;
    let inviter = env.member(tenant, DefaultRole::HrAdmin, "kc-hr").await;
    let hr = env.sign_in("kc-hr", tenant).await;
    let draft = env.draft(&hr).await;
    let response = env
        .invite(&hr, &draft, "waiting@example.test", json!(["PERSONAL"]))
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let token = env.mailed_token(0);
    assert_eq!(env.start_invite(&token).await.status(), StatusCode::OK);

    let response = env
        .post(
            &format!("/v1/access/users/{}/deactivate", inviter.membership_id),
            json!({}),
            &owner,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        env.start_invite(&token).await.status(),
        StatusCode::NOT_FOUND
    );
    let response = env
        .get(
            &format!("/v1/people/employee-drafts/{draft}/prehire"),
            &owner,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["invite"]["state"], "REVOKED");
    env.db.drop_database().await;
}
