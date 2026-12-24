//! T-0245: the session's client kind (WEB / MOBILE_APP) through the real session layer, on a real
//! PostgreSQL and a fake Keycloak realm. The kind is written at sign-in from the OIDC client the ID
//! token was checked against and read by handlers with [`api::auth::SessionClient`]; a request
//! that claims another kind (header, query) changes nothing. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;

use access::{DefaultRole, Principal};
use api::auth::SessionClient;
use api::error::ApiError;
use api::throttle::SignInThrottle;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use common::{json_body, send};
use db::testing::TestDb;
use identity::testing::{FakeKeycloak, FakeLogin, LOGIN_CLIENT, WEB_ORIGIN};
use identity::{ClientKinds, Identity, crypto};
use kernel::{ClientKind, SystemClock};
use serde_json::json;
use utoipa_axum::routes;

/// A probe that answers the kind the handler sees (test only; documented so the route guard serves it).
#[utoipa::path(
    get,
    path = "/v1/test/client-kind",
    responses(
        (status = 200, description = "The session's client kind.", body = String),
        (status = "default", description = "Any error.", body = api::error::ErrorResponse)
    )
)]
async fn probe(SessionClient(kind): SessionClient) -> Result<String, ApiError> {
    Ok(kind.code().to_owned())
}

struct Env {
    db: TestDb,
    kc: FakeKeycloak,
    app: Router,
}

impl Env {
    /// The fake realm's config with `kinds` as the client map.
    async fn with_kinds(kinds: ClientKinds) -> Self {
        let db = TestDb::create().await;
        let kc = FakeKeycloak::start().await;
        let mut config = kc.config();
        config.client_kinds = kinds;
        let identity = Identity::new(config, db.app_user().clone(), Arc::new(SystemClock)).unwrap();
        let throttle = SignInThrottle::with_quota(
            std::num::NonZeroU32::new(10_000).unwrap(),
            std::time::Duration::from_millis(1),
            0,
        );
        let app = api::middleware::apply(api::routes::finish_with(
            api::routes::documented().routes(routes!(probe)),
            db.app_user().clone(),
            Arc::new(access::RoleAccess),
            Some(Arc::new(identity)),
            throttle,
        ));
        Env { db, kc, app }
    }

    /// An employee of a new company, linked to the Keycloak account `subject`.
    async fn member(&self, subject: &str) -> Principal {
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

    /// `POST /v1/auth/login`, the fake Keycloak page, then `POST /v1/auth/callback`.
    async fn callback(&self, subject: &str) -> Response<Body> {
        let response = self
            .call(post(
                "/v1/auth/login",
                json!({ "purpose": "LOGIN" }),
                "",
                None,
            ))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        let pre_session = set_cookie(&response, identity::PRE_SESSION_COOKIE).unwrap();
        let body = json_body(response).await;
        let authorize_url = body["authorize_url"].as_str().unwrap();
        let csrf = body["csrf_token"].as_str().unwrap();
        let (code, state) = self
            .kc
            .authorize(authorize_url, &FakeLogin::new(subject, "loa1"));
        let cookies = format!("{}={pre_session}", identity::PRE_SESSION_COOKIE);
        self.call(post(
            "/v1/auth/callback",
            json!({ "code": code, "state": state }),
            &cookies,
            Some(csrf),
        ))
        .await
    }

    /// A full sign-in; the session cookie value.
    async fn sign_in(&self, subject: &str) -> String {
        let response = self.callback(subject).await;
        assert_eq!(response.status(), StatusCode::OK);
        set_cookie(&response, identity::SESSION_COOKIE).unwrap()
    }

    /// `GET` the probe with `token`, claiming to be the phone app in a header and in the query.
    async fn probe_claiming_mobile(&self, token: Option<&str>) -> Response<Body> {
        let mut request = Request::get("/v1/test/client-kind?client_kind=MOBILE_APP")
            .header("x-client-kind", "MOBILE_APP")
            .header("x-device-key", "synthetic-device-key");
        if let Some(token) = token {
            request = request.header(
                header::COOKIE,
                format!("{}={token}", identity::SESSION_COOKIE),
            );
        }
        self.call(request.body(Body::empty()).unwrap()).await
    }

    async fn stored_kinds(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT client_kind FROM sessions ORDER BY created_at")
            .fetch_all(self.db.migrator())
            .await
            .unwrap()
    }
}

fn post(uri: &str, body: serde_json::Value, cookies: &str, csrf: Option<&str>) -> Request<Body> {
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

/// The value of `name` in the response's `Set-Cookie` headers (`None` if absent or cleared).
fn set_cookie(response: &Response<Body>, name: &str) -> Option<String> {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().to_owned())
        .find(|line| line.starts_with(&format!("{name}=")))
        .map(|line| line.split(';').next().unwrap()[name.len() + 1..].to_owned())
        .filter(|value| !value.is_empty())
}

async fn text(response: Response<Body>) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn a_web_sign_in_is_web_and_a_claimed_kind_changes_nothing() {
    let env = Env::with_kinds(ClientKinds::web_only(LOGIN_CLIENT)).await;
    env.member("kc-web").await;
    let token = env.sign_in("kc-web").await;
    assert_eq!(env.stored_kinds().await, ["WEB"]);

    let response = env.probe_claiming_mobile(Some(&token)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(text(response).await, "WEB");
    env.db.drop_database().await;
}

#[tokio::test]
async fn a_sign_in_through_an_app_client_is_mobile_app() {
    // Test-only mapping: the fake realm has one client; here it stands for the phone app's client.
    let kinds = ClientKinds::new([(LOGIN_CLIENT.to_owned(), ClientKind::MobileApp)]);
    let env = Env::with_kinds(kinds).await;
    env.member("kc-app").await;
    let token = env.sign_in("kc-app").await;
    assert_eq!(env.stored_kinds().await, ["MOBILE_APP"]);

    let response = env.probe_claiming_mobile(Some(&token)).await;
    assert_eq!(text(response).await, "MOBILE_APP");
    env.db.drop_database().await;
}

#[tokio::test]
async fn a_client_without_a_configured_kind_is_refused_and_opens_no_session() {
    let env = Env::with_kinds(ClientKinds::new([(
        "another-client".to_owned(),
        ClientKind::Web,
    )]))
    .await;
    env.member("kc-unknown").await;
    let response = env.callback("kc-unknown").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(set_cookie(&response, identity::SESSION_COOKIE), None);
    let body = json_body(response).await;
    assert_eq!(body["error"]["code"], "UNAUTHENTICATED");
    assert!(env.stored_kinds().await.is_empty(), "no session row");
    env.db.drop_database().await;
}

#[tokio::test]
async fn a_session_from_before_the_kind_existed_reads_as_web() {
    let env = Env::with_kinds(ClientKinds::web_only(LOGIN_CLIENT)).await;
    let member = env.member("kc-legacy").await;
    // Written the way sessions were before 0075: no client_kind column given.
    let token = crypto::random_token().unwrap();
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, tenant_id, expires_at, mfa_verified)
         VALUES ($1, $2, $3, now() + interval '1 hour', true)",
    )
    .bind(crypto::sha256(token.as_bytes()).as_slice())
    .bind(member.user_id.as_uuid())
    .bind(member.tenant.tenant_id.as_uuid())
    .execute(env.db.migrator())
    .await
    .unwrap();

    let response = env.probe_claiming_mobile(Some(&token)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(text(response).await, "WEB");
    env.db.drop_database().await;
}

#[tokio::test]
async fn without_a_session_a_claimed_kind_is_unauthenticated() {
    let env = Env::with_kinds(ClientKinds::web_only(LOGIN_CLIENT)).await;
    let response = env.probe_claiming_mobile(None).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    env.db.drop_database().await;
}
