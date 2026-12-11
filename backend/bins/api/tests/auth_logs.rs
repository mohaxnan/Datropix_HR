//! T-0093 AC-A7 / KC-9: a whole sign-in (with a refused callback, a step-up redirect, a session
//! call and a logout) writes no token, code, state, nonce, PKCE verifier, CSRF token, Keycloak
//! sid or e-mail address into the logs. Own test file: tracing caches callsite interest per
//! process, so log capture must not share a binary with parallel tests.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;

use access::DefaultRole;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::{capture_logs, json_body, send};
use db::testing::TestDb;
use identity::testing::{FakeKeycloak, FakeLogin, WEB_ORIGIN, query};
use identity::{Identity, crypto};
use kernel::SystemClock;
use serde_json::{Value, json};

fn post(uri: &str, body: Value, cookies: &str, csrf: Option<&str>) -> Request<Body> {
    let mut request = Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, WEB_ORIGIN)
        .header(header::COOKIE, cookies);
    if let Some(csrf) = csrf {
        request = request.header(identity::CSRF_HEADER, csrf);
    }
    request.body(Body::from(body.to_string())).unwrap()
}

fn cookie(response: &axum::http::Response<Body>, name: &str) -> Option<String> {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().to_owned())
        .find(|line| line.starts_with(&format!("{name}=")))
        .map(|line| line.split(';').next().unwrap()[name.len() + 1..].to_owned())
}

#[tokio::test]
async fn sign_in_logs_no_secret_and_no_email() {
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
    let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(owner.user_id.as_uuid())
        .fetch_one(db.migrator())
        .await
        .unwrap();
    sqlx::query("UPDATE users SET kc_issuer = $1, kc_subject = 'kc-logged' WHERE id = $2")
        .bind(kc.issuer.as_str())
        .bind(owner.user_id.as_uuid())
        .execute(db.migrator())
        .await
        .unwrap();

    let (logs, _guard) = capture_logs();
    let mut secrets: Vec<String> = vec![email.clone(), "changed-mail@example.test".into()];

    // Start, then a LoA 1 login for an OWNER: step-up redirect.
    let response = send(
        app.clone(),
        post("/v1/auth/login", json!({"purpose": "LOGIN"}), "", None),
    )
    .await;
    let pre = cookie(&response, identity::PRE_SESSION_COOKIE).unwrap();
    let body = json_body(response).await;
    let authorize_url = body["authorize_url"].as_str().unwrap().to_owned();
    let csrf = body["csrf_token"].as_str().unwrap().to_owned();
    let params = query(&authorize_url);
    secrets.extend([
        pre.clone(),
        csrf.clone(),
        params["state"].clone(),
        params["nonce"].clone(),
    ]);
    let mut login = FakeLogin::new("kc-logged", "loa1");
    login.sid = "sid-secret-value-for-log-scan".into();
    login.email = Some("changed-mail@example.test".into());
    secrets.push(login.sid.clone());
    let (code, state) = kc.authorize(&authorize_url, &login);
    secrets.push(code.clone());
    let pre_cookie = format!("{}={pre}", identity::PRE_SESSION_COOKIE);
    let response = send(
        app.clone(),
        post(
            "/v1/auth/callback",
            json!({"code": code, "state": state}),
            &pre_cookie,
            Some(&csrf),
        ),
    )
    .await;
    let body = json_body(response).await;
    assert_eq!(body["result"], "REDIRECT");
    let step_up_url = body["authorize_url"].as_str().unwrap().to_owned();
    let step_up = query(&step_up_url);
    secrets.extend([step_up["state"].clone(), step_up["nonce"].clone()]);

    // A refused callback (replayed state).
    let response = send(
        app.clone(),
        post(
            "/v1/auth/callback",
            json!({"code": code, "state": state}),
            &pre_cookie,
            Some(&csrf),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // The step-up at LoA 2: signed in.
    login.acr = "loa2";
    let (code, state) = kc.authorize(&step_up_url, &login);
    secrets.push(code.clone());
    let response = send(
        app.clone(),
        post(
            "/v1/auth/callback",
            json!({"code": code, "state": state}),
            &pre_cookie,
            Some(&csrf),
        ),
    )
    .await;
    let token = cookie(&response, identity::SESSION_COOKIE).unwrap();
    assert_eq!(json_body(response).await["result"], "SIGNED_IN");
    let session_csrf = crypto::csrf_token_for(&token);
    secrets.extend([token.clone(), session_csrf.clone()]);

    let session_cookie = format!("{}={token}", identity::SESSION_COOKIE);
    let request = Request::get("/v1/auth/session")
        .header(header::COOKIE, &session_cookie)
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(app.clone(), request).await.status(), StatusCode::OK);
    // A refused CSRF, then the logout.
    let response = send(
        app.clone(),
        post("/v1/auth/logout", json!({}), &session_cookie, Some("wrong")),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let response = send(
        app.clone(),
        post(
            "/v1/auth/logout",
            json!({}),
            &session_cookie,
            Some(&session_csrf),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let text = logs.text();
    assert!(text.contains("request completed"), "logs were captured");
    for secret in &secrets {
        assert!(!secret.is_empty());
        assert!(
            !text.contains(secret.as_str()),
            "a secret or an e-mail reached the logs"
        );
    }
    assert!(!text.contains('@'), "no e-mail address in the logs");
    db.drop_database().await;
}
