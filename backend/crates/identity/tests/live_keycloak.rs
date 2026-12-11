//! LIVE smoke test against a real Keycloak 26.8.2 running the T-0104 realm baseline
//! (`infra/keycloak/realms/datropix-realm.json`, test stack `tests/keycloak-config/compose.yml`).
//! Ignored by default; run with:
//!
//!   cargo test -p identity --test live_keycloak -- --ignored
//!     --config 'env.LIVE_KC_BASE="http://localhost:58181"'
//!     --config 'env.LIVE_KC_ENV_FILE="<path of the stack .env holding KCT_ADMIN_PASSWORD>"'
//!
//! It creates a synthetic user through the master admin, signs in through the real login form
//! (authorization code + PKCE S256, `acr_values=loa1`), exchanges the code with the crate's client,
//! validates the RS256 ID token with the crate's checks, ends the Keycloak session through the
//! provisioning client (Admin API, D2.10) and proves it is gone (KC-12, server side). The user is
//! deleted at the end. The admin password is read from a file, never from the command line.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::collections::HashMap;
use std::sync::Arc;

use chrono::Utc;
use identity::config::{ClientCredentials, IdentityConfig, Secret};
use identity::crypto::{pkce_challenge, random_token};
use identity::id_token::{self, Expected, Loa};
use identity::keycloak::{Keycloak, KeycloakError};
use serde_json::{Value, json};
use url::Url;

const REDIRECT_URI: &str = "http://localhost:5173/auth/callback";

struct Admin {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl Admin {
    async fn connect(base: &str, password: &str) -> Self {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let response = http
            .post(format!(
                "{base}/realms/master/protocol/openid-connect/token"
            ))
            .form(&[
                ("grant_type", "password"),
                ("client_id", "admin-cli"),
                ("username", "kct-admin"),
                ("password", password),
            ])
            .send()
            .await
            .unwrap();
        let status = response.status();
        let response: Value = response
            .json()
            .await
            .unwrap_or_else(|_| panic!("master admin token: HTTP {status}"));
        Admin {
            http,
            base: base.to_owned(),
            token: response["access_token"]
                .as_str()
                .expect("admin token")
                .to_owned(),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}/admin/realms/datropix{path}", self.base)
    }

    async fn get(&self, path: &str) -> Value {
        self.http
            .get(self.url(path))
            .bearer_auth(&self.token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }

    async fn client_secret(&self, client_id: &str) -> String {
        let clients = self.get(&format!("/clients?clientId={client_id}")).await;
        let id = clients[0]["id"].as_str().unwrap().to_owned();
        let secret = self.get(&format!("/clients/{id}/client-secret")).await;
        secret["value"].as_str().unwrap().to_owned()
    }
}

fn admin_password() -> String {
    let path = std::env::var("LIVE_KC_ENV_FILE").expect("LIVE_KC_ENV_FILE");
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("KCT_ADMIN_PASSWORD="))
        .expect("KCT_ADMIN_PASSWORD in the env file")
        .trim()
        .to_owned()
}

/// `name=value` pairs of every Set-Cookie, merged into one Cookie header value.
fn collect_cookies(response: &reqwest::Response, jar: &mut HashMap<String, String>) {
    for value in response.headers().get_all("set-cookie") {
        let line = value.to_str().unwrap();
        if let Some((name, rest)) = line.split_once('=') {
            jar.insert(name.to_owned(), rest.split(';').next().unwrap().to_owned());
        }
    }
}

fn cookie_header(jar: &HashMap<String, String>) -> String {
    jar.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

#[tokio::test]
#[ignore = "needs a running Keycloak with the T-0104 realm (see the file header)"]
async fn live_login_token_checks_and_admin_logout() {
    let base = std::env::var("LIVE_KC_BASE").expect("LIVE_KC_BASE");
    let admin = Admin::connect(&base, &admin_password()).await;
    let config = IdentityConfig {
        issuer: Url::parse(&format!("{base}/realms/datropix")).unwrap(),
        login_client: ClientCredentials {
            client_id: "datropix-api".into(),
            client_secret: Secret::new(admin.client_secret("datropix-api").await),
        },
        provisioning_client: ClientCredentials {
            client_id: "datropix-provisioning".into(),
            client_secret: Secret::new(admin.client_secret("datropix-provisioning").await),
        },
        redirect_uri: Url::parse(REDIRECT_URI).unwrap(),
        web_origin: "http://localhost:5173".into(),
    };
    config.validate().unwrap();
    let keycloak = Keycloak::new(Arc::new(config.clone())).unwrap();

    // A synthetic user (no OTP: LoA 1 is password only).
    let tag = random_token().unwrap()[..10]
        .to_lowercase()
        .replace(['-', '_'], "x");
    let username = format!("live-t0093-{tag}");
    let password = format!("Synthetic-{}-9a", random_token().unwrap());
    let created = admin
        .http
        .post(admin.url("/users"))
        .bearer_auth(&admin.token)
        .json(&json!({
            "username": username, "email": format!("{username}@example.test"), "emailVerified": true,
            "enabled": true, "firstName": "Synthetic", "lastName": "User",
            "credentials": [{"type": "password", "value": password, "temporary": false}],
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), 201, "create user");
    let user_id = created.headers()["location"]
        .to_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_owned();

    // Authorize exactly as the crate does (code + PKCE S256, nonce, acr_values, max_age).
    let state = random_token().unwrap();
    let nonce = format!("n.{}", random_token().unwrap());
    let verifier = random_token().unwrap();
    let mut authorize = Url::parse(&format!(
        "{base}/realms/datropix/protocol/openid-connect/auth"
    ))
    .unwrap();
    authorize
        .query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", "datropix-api")
        .append_pair("redirect_uri", REDIRECT_URI)
        .append_pair("scope", "openid")
        .append_pair("state", &state)
        .append_pair("nonce", &nonce)
        .append_pair("code_challenge", &pkce_challenge(&verifier))
        .append_pair("code_challenge_method", "S256")
        .append_pair("acr_values", "loa1")
        .append_pair("max_age", "86400");
    let mut jar = HashMap::new();
    let page = admin.http.get(authorize.as_str()).send().await.unwrap();
    assert_eq!(page.status(), 200, "login page");
    collect_cookies(&page, &mut jar);
    let html = page.text().await.unwrap();
    let action = html
        .split("id=\"kc-form-login\"")
        .nth(1)
        .and_then(|rest| rest.split("action=\"").nth(1))
        .and_then(|rest| rest.split('"').next())
        .expect("login form action")
        .replace("&amp;", "&");
    let posted = admin
        .http
        .post(&action)
        .header("cookie", cookie_header(&jar))
        .form(&[
            ("username", username.as_str()),
            ("password", password.as_str()),
            ("credentialId", ""),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(
        posted.status(),
        302,
        "login accepted with a redirect to our callback"
    );
    let location = Url::parse(posted.headers()["location"].to_str().unwrap()).unwrap();
    assert!(location.as_str().starts_with(REDIRECT_URI));
    let params: HashMap<String, String> = location.query_pairs().into_owned().collect();
    assert_eq!(params["state"], state);

    // The crate's code exchange + every D2.3 check against the realm JWKS (RS256).
    let id_token = keycloak
        .exchange_code(&params["code"], &verifier)
        .await
        .unwrap();
    let claims = id_token::validate(
        &keycloak,
        &id_token,
        &Expected {
            issuer: config.issuer.as_str().trim_end_matches('/'),
            client_id: "datropix-api",
            nonce: &nonce,
            now: Utc::now(),
        },
    )
    .await
    .unwrap();
    assert_eq!(claims.acr, Loa::Password);
    assert_eq!(claims.subject, user_id);
    assert!((Utc::now() - claims.auth_time).num_seconds() < 120);
    assert!(claims.identity_provider.is_none());
    assert!(claims.email_verified);
    // The code is single use at Keycloak.
    assert_eq!(
        keycloak
            .exchange_code(&params["code"], &verifier)
            .await
            .unwrap_err(),
        KeycloakError::Status(400)
    );
    // A wrong nonce is refused by our checks.
    assert!(
        id_token::validate(
            &keycloak,
            &id_token,
            &Expected {
                issuer: config.issuer.as_str().trim_end_matches('/'),
                client_id: "datropix-api",
                nonce: "n.other",
                now: Utc::now(),
            },
        )
        .await
        .is_err()
    );

    // D2.10: the provisioning client ends exactly this Keycloak session. (A fresh master admin
    // token: its lifetime is 60 s and a loaded machine can exceed it.)
    let admin = Admin::connect(&base, &admin_password()).await;
    let sessions = admin.get(&format!("/users/{user_id}/sessions")).await;
    assert_eq!(sessions.as_array().unwrap().len(), 1);
    assert_eq!(sessions[0]["id"], json!(claims.sid));
    keycloak.delete_user_session(&claims.sid).await.unwrap();
    let sessions = admin.get(&format!("/users/{user_id}/sessions")).await;
    assert_eq!(
        sessions.as_array().unwrap().len(),
        0,
        "KC-12: no Keycloak session left"
    );
    // A second delete of a gone session is fine (404 counts as ended).
    keycloak.delete_user_session(&claims.sid).await.unwrap();

    let deleted = admin
        .http
        .delete(admin.url(&format!("/users/{user_id}")))
        .bearer_auth(&admin.token)
        .send()
        .await
        .unwrap();
    assert_eq!(deleted.status(), 204);
    println!(
        "live Keycloak smoke OK (acr={}, RS256 verified)",
        claims.acr.acr_value()
    );
}
