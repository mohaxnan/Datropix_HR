//! TEST ONLY (feature `test-util`): an ES256 signing key and a fake Keycloak realm.
//!
//! The fake serves the endpoints the crate calls — token (authorization code with PKCE check,
//! client credentials), JWKS, Admin API session delete, and the provisioning calls of invites
//! (users by e-mail, create user, execute-actions-email) — over real HTTP on 127.0.0.1, so the
//! crate's real client is exercised. Synthetic values only.
//!
//! No axum `Router`, `Json` or `Path` (banned outside the api by backend/clippy.toml): one
//! handler dispatches on method + path and writes the JSON bodies itself.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::extract::{Request, State};
use axum::handler::Handler;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use openidconnect::{PkceCodeChallenge, PkceCodeVerifier};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use serde_json::{Value, json};
use url::Url;

use crate::config::{ClientCredentials, ClientKinds, IdentityConfig, Secret};

pub const REALM: &str = "datropix";
pub const LOGIN_CLIENT: &str = "datropix-api";
pub const LOGIN_SECRET: &str = "synthetic-login-secret";
pub const PROVISIONING_CLIENT: &str = "datropix-provisioning";
/// The invite client of the fake realm (`execute-actions-email` refuses any other `client_id`).
pub const INVITE_CLIENT: &str = crate::config::DEFAULT_INVITE_CLIENT_ID;
pub const PROVISIONING_SECRET: &str = "synthetic-provisioning-secret";
pub const WEB_ORIGIN: &str = "http://127.0.0.1:5173";
pub const REDIRECT_URI: &str = "http://127.0.0.1:5173/auth/callback";

/// A P-256 key that signs compact JWS (ES256).
pub struct SigningKey {
    kid: String,
    pair: EcdsaKeyPair,
}

impl SigningKey {
    pub fn generate(kid: &str) -> Self {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
            .unwrap();
        SigningKey {
            kid: kid.to_owned(),
            pair,
        }
    }

    pub fn kid(&self) -> &str {
        &self.kid
    }

    /// The public key as a JWK (JSON, as Keycloak publishes it).
    pub fn jwk(&self) -> Value {
        let point = self.pair.public_key().as_ref();
        json!({
            "kid": self.kid, "kty": "EC", "alg": "ES256", "use": "sig", "crv": "P-256",
            "x": URL_SAFE_NO_PAD.encode(&point[1..33]),
            "y": URL_SAFE_NO_PAD.encode(&point[33..65]),
        })
    }

    pub fn sign(&self, claims: &Value) -> String {
        self.sign_with_header(
            &json!({"alg": "ES256", "kid": self.kid, "typ": "JWT"}),
            claims,
        )
    }

    pub fn sign_with_header(&self, header: &Value, claims: &Value) -> String {
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(header).unwrap()),
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).unwrap())
        );
        let signature = self
            .pair
            .sign(&SystemRandom::new(), input.as_bytes())
            .unwrap();
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.as_ref()))
    }
}

/// What the fake "user" did at the Keycloak login page.
#[derive(Debug, Clone)]
pub struct FakeLogin {
    pub subject: String,
    pub sid: String,
    pub acr: &'static str,
    /// Seconds since the epoch; `None` = now.
    pub auth_time: Option<i64>,
    pub email: Option<String>,
    /// Claim overrides / additions applied last (negative tests).
    pub extra: Vec<(&'static str, Value)>,
}

impl FakeLogin {
    pub fn new(subject: &str, acr: &'static str) -> Self {
        FakeLogin {
            subject: subject.into(),
            sid: format!("sid-{subject}"),
            acr,
            auth_time: None,
            email: None,
            extra: Vec::new(),
        }
    }
}

/// A Keycloak account of the fake realm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeAccount {
    pub id: String,
    pub email: String,
    pub required_actions: Vec<String>,
}

/// One `execute-actions-email` order the fake received (the e-mail Keycloak would send).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionsEmail {
    pub user_id: String,
    pub actions: Vec<String>,
    pub client_id: String,
    pub redirect_uri: String,
    pub lifespan: u64,
}

impl ActionsEmail {
    /// The invite token in the link's redirect (`…/invite/accept?token=…`).
    pub fn invite_token(&self) -> String {
        query(&self.redirect_uri)["token"].clone()
    }
}

struct PendingCode {
    challenge: String,
    id_token: String,
}

#[derive(Default)]
struct FakeState {
    codes: HashMap<String, PendingCode>,
    jwks_fetches: usize,
    deleted_sessions: Vec<String>,
    admin_tokens_issued: usize,
    accounts: Vec<FakeAccount>,
    actions_emails: Vec<ActionsEmail>,
    /// When set, every Admin API users call answers this status (outage tests).
    users_api_status: Option<u16>,
}

/// A fake realm on a random local port.
pub struct FakeKeycloak {
    pub issuer: Url,
    key: SigningKey,
    state: Arc<Mutex<FakeState>>,
    jwks: Arc<Mutex<Vec<Value>>>,
}

impl FakeKeycloak {
    pub async fn start() -> Self {
        let key = SigningKey::generate("fake-key-1");
        let state = Arc::new(Mutex::new(FakeState::default()));
        let jwks = Arc::new(Mutex::new(vec![key.jwk()]));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = dispatch.with_state(Shared {
            state: Arc::clone(&state),
            jwks: Arc::clone(&jwks),
        });
        tokio::spawn(async move {
            axum::serve(listener, app.into_make_service())
                .await
                .unwrap();
        });
        FakeKeycloak {
            issuer: Url::parse(&format!("http://127.0.0.1:{port}/realms/{REALM}")).unwrap(),
            key,
            state,
            jwks,
        }
    }

    /// An [`IdentityConfig`] pointing at this fake.
    pub fn config(&self) -> IdentityConfig {
        IdentityConfig {
            issuer: self.issuer.clone(),
            login_client: ClientCredentials {
                client_id: LOGIN_CLIENT.into(),
                client_secret: Secret::new(LOGIN_SECRET),
            },
            provisioning_client: ClientCredentials {
                client_id: PROVISIONING_CLIENT.into(),
                client_secret: Secret::new(PROVISIONING_SECRET),
            },
            redirect_uri: Url::parse(REDIRECT_URI).unwrap(),
            web_origin: WEB_ORIGIN.into(),
            client_kinds: ClientKinds::web_only(LOGIN_CLIENT),
            invite_client_id: INVITE_CLIENT.into(),
        }
    }

    pub fn key(&self) -> &SigningKey {
        &self.key
    }

    /// Replaces the published keys (key rotation tests).
    pub fn publish_keys(&self, keys: Vec<Value>) {
        *self.jwks.lock().unwrap() = keys;
    }

    /// Plays the Keycloak login page for `authorize_url`: checks the parameters, signs an ID
    /// token for `login` (nonce from the URL) and returns `(code, state)` as the redirect would.
    pub fn authorize(&self, authorize_url: &str, login: &FakeLogin) -> (String, String) {
        let id_token = self.key.sign(&self.claims_for(authorize_url, login));
        self.register_code(authorize_url, id_token)
    }

    /// The ID-token claims [`Self::authorize`] would sign.
    pub fn claims_for(&self, authorize_url: &str, login: &FakeLogin) -> Value {
        let params = query(authorize_url);
        let now = chrono::Utc::now().timestamp();
        let mut claims = json!({
            "iss": self.issuer.as_str(),
            "aud": LOGIN_CLIENT,
            "azp": LOGIN_CLIENT,
            "exp": now + 300,
            "iat": now,
            "nonce": params["nonce"],
            "auth_time": login.auth_time.unwrap_or(now),
            "acr": login.acr,
            "sub": login.subject,
            "sid": login.sid,
            "email_verified": true,
        });
        if let Some(email) = &login.email {
            claims["email"] = json!(email);
        }
        for (key, value) in &login.extra {
            claims[*key] = value.clone();
        }
        claims
    }

    /// Registers an arbitrary (possibly forged) ID token behind a code for `authorize_url`.
    pub fn register_code(&self, authorize_url: &str, id_token: String) -> (String, String) {
        let params = query(authorize_url);
        assert_eq!(params["client_id"], LOGIN_CLIENT);
        assert_eq!(params["redirect_uri"], REDIRECT_URI);
        assert_eq!(params["response_type"], "code");
        assert_eq!(params["code_challenge_method"], "S256");
        let code = format!("code-{}", uuid::Uuid::now_v7());
        self.state.lock().unwrap().codes.insert(
            code.clone(),
            PendingCode {
                challenge: params["code_challenge"].clone(),
                id_token,
            },
        );
        (code, params["state"].clone())
    }

    pub fn jwks_fetches(&self) -> usize {
        self.state.lock().unwrap().jwks_fetches
    }

    pub fn deleted_sessions(&self) -> Vec<String> {
        self.state.lock().unwrap().deleted_sessions.clone()
    }

    pub fn admin_tokens_issued(&self) -> usize {
        self.state.lock().unwrap().admin_tokens_issued
    }

    /// An account that exists before any invite (an existing person, D4.5).
    pub fn add_account(&self, id: &str, email: &str) {
        self.state.lock().unwrap().accounts.push(FakeAccount {
            id: id.into(),
            email: email.into(),
            required_actions: Vec::new(),
        });
    }

    pub fn accounts(&self) -> Vec<FakeAccount> {
        self.state.lock().unwrap().accounts.clone()
    }

    pub fn actions_emails(&self) -> Vec<ActionsEmail> {
        self.state.lock().unwrap().actions_emails.clone()
    }

    /// Every later users call answers `status` (`None` = normal again).
    pub fn fail_users_api(&self, status: Option<u16>) {
        self.state.lock().unwrap().users_api_status = status;
    }
}

/// The query parameters of a URL.
pub fn query(url: &str) -> HashMap<String, String> {
    Url::parse(url)
        .unwrap()
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

#[derive(Clone)]
struct Shared {
    state: Arc<Mutex<FakeState>>,
    jwks: Arc<Mutex<Vec<Value>>>,
}

/// The whole fake: routes on method + path (the three endpoints), 404 for anything else.
async fn dispatch(State(shared): State<Shared>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let path = parts.uri.path();
    let oidc = format!("/realms/{REALM}/protocol/openid-connect");
    let sessions = format!("/admin/realms/{REALM}/sessions/");
    let users = format!("/admin/realms/{REALM}/users");
    if let Some(rest) = path.strip_prefix(&users) {
        let query = parts.uri.query().unwrap_or("").to_owned();
        let body = axum::body::to_bytes(body, 64 * 1024).await.unwrap();
        return users_api(&shared, &parts.method, &parts.headers, rest, &query, &body);
    }
    if parts.method == Method::GET && path == format!("{oidc}/certs") {
        return certs(&shared);
    }
    if parts.method == Method::POST && path == format!("{oidc}/token") {
        let body = axum::body::to_bytes(body, 64 * 1024).await.unwrap();
        return token(&shared, &parts.headers, &body);
    }
    if parts.method == Method::DELETE
        && let Some(segment) = path.strip_prefix(&sessions)
        && !segment.is_empty()
        && !segment.contains('/')
    {
        let sid = percent_encoding::percent_decode_str(segment)
            .decode_utf8()
            .unwrap()
            .into_owned();
        return delete_session(&shared, &parts.headers, sid);
    }
    StatusCode::NOT_FOUND.into_response()
}

/// A JSON body, as Keycloak sends it.
fn json_response(status: StatusCode, body: &Value) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}

fn certs(shared: &Shared) -> Response {
    shared.state.lock().unwrap().jwks_fetches += 1;
    let keys = shared.jwks.lock().unwrap().clone();
    json_response(StatusCode::OK, &json!({ "keys": keys }))
}

/// `client_secret_basic`: both parts are form-urlencoded before base64 (RFC 6749 §2.3.1).
fn basic_client(headers: &HeaderMap) -> Option<(String, String)> {
    let value = headers.get("authorization")?.to_str().ok()?;
    let decoded = STANDARD.decode(value.strip_prefix("Basic ")?).ok()?;
    let text = String::from_utf8(decoded).ok()?;
    let (id, secret) = text.split_once(':')?;
    let unescape = |part: &str| {
        url::form_urlencoded::parse(format!("x={part}").as_bytes())
            .next()
            .map(|(_, value)| value.into_owned())
    };
    Some((unescape(id)?, unescape(secret)?))
}

/// An OAuth error answer, as Keycloak sends it.
fn oauth_error(status: StatusCode, error: &str) -> Response {
    json_response(status, &json!({ "error": error }))
}

fn token(shared: &Shared, headers: &HeaderMap, body: &[u8]) -> Response {
    let form: HashMap<String, String> = url::form_urlencoded::parse(body).into_owned().collect();
    let client = basic_client(headers);
    match form.get("grant_type").map(String::as_str) {
        Some("authorization_code") => {
            if client != Some((LOGIN_CLIENT.into(), LOGIN_SECRET.into())) {
                return oauth_error(StatusCode::UNAUTHORIZED, "invalid_client");
            }
            if form.get("redirect_uri").map(String::as_str) != Some(REDIRECT_URI) {
                return oauth_error(StatusCode::BAD_REQUEST, "invalid_grant");
            }
            let pending = form
                .get("code")
                .and_then(|code| shared.state.lock().unwrap().codes.remove(code));
            let Some(pending) = pending else {
                return oauth_error(StatusCode::BAD_REQUEST, "invalid_grant");
            };
            let verifier_ok = form.get("code_verifier").is_some_and(|v| {
                PkceCodeChallenge::from_code_verifier_sha256(&PkceCodeVerifier::new(v.clone()))
                    .as_str()
                    == pending.challenge
            });
            if !verifier_ok {
                return oauth_error(StatusCode::BAD_REQUEST, "invalid_grant");
            }
            json_response(
                StatusCode::OK,
                &json!({
                    "id_token": pending.id_token,
                    "access_token": "synthetic-access-token-never-used",
                    "token_type": "Bearer",
                    "expires_in": 300,
                }),
            )
        }
        Some("client_credentials") => {
            if client != Some((PROVISIONING_CLIENT.into(), PROVISIONING_SECRET.into())) {
                return oauth_error(StatusCode::UNAUTHORIZED, "invalid_client");
            }
            shared.state.lock().unwrap().admin_tokens_issued += 1;
            json_response(
                StatusCode::OK,
                &json!({
                    "access_token": "synthetic-admin-token",
                    "token_type": "Bearer",
                    "expires_in": 300,
                }),
            )
        }
        _ => oauth_error(StatusCode::BAD_REQUEST, "unsupported_grant_type"),
    }
}

fn is_admin(headers: &HeaderMap) -> bool {
    headers.get("authorization").and_then(|v| v.to_str().ok())
        == Some("Bearer synthetic-admin-token")
}

/// `GET /users?email=&exact=true`, `POST /users`, `PUT /users/{id}/execute-actions-email`.
fn users_api(
    shared: &Shared,
    method: &Method,
    headers: &HeaderMap,
    rest: &str,
    query: &str,
    body: &[u8],
) -> Response {
    if !is_admin(headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut state = shared.state.lock().unwrap();
    if let Some(status) = state.users_api_status {
        return StatusCode::from_u16(status).unwrap().into_response();
    }
    let params: HashMap<String, String> = url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    if *method == Method::GET && rest.is_empty() {
        assert_eq!(params.get("exact").map(String::as_str), Some("true"));
        let email = params.get("email").cloned().unwrap_or_default();
        let found: Vec<Value> = state
            .accounts
            .iter()
            .filter(|account| account.email == email)
            .map(|account| {
                json!({
                    "id": account.id, "username": account.email, "email": account.email,
                    "enabled": true, "requiredActions": account.required_actions,
                })
            })
            .collect();
        return json_response(StatusCode::OK, &Value::Array(found));
    }
    if *method == Method::POST && rest.is_empty() {
        let user: Value = serde_json::from_slice(body).unwrap();
        let email = user["email"].as_str().unwrap().to_owned();
        assert_eq!(user["username"], json!(email));
        assert_eq!(user["emailVerified"], json!(false));
        if state.accounts.iter().any(|account| account.email == email) {
            return StatusCode::CONFLICT.into_response();
        }
        let id = format!("kc-account-{}", state.accounts.len() + 1);
        let required_actions = user["requiredActions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|action| action.as_str().unwrap().to_owned())
            .collect();
        state.accounts.push(FakeAccount {
            id: id.clone(),
            email,
            required_actions,
        });
        let location = format!("http://127.0.0.1/admin/realms/{REALM}/users/{id}");
        return (StatusCode::CREATED, [(header::LOCATION, location)]).into_response();
    }
    if *method == Method::PUT
        && let Some(user_id) = rest
            .strip_prefix('/')
            .and_then(|rest| rest.strip_suffix("/execute-actions-email"))
    {
        if !state.accounts.iter().any(|account| account.id == user_id) {
            return StatusCode::NOT_FOUND.into_response();
        }
        // Like the realm: the invite page is a redirect URI of the invite client only.
        if params.get("client_id").map(String::as_str) != Some(INVITE_CLIENT) {
            return StatusCode::BAD_REQUEST.into_response();
        }
        let actions: Vec<String> = serde_json::from_slice(body).unwrap();
        state.actions_emails.push(ActionsEmail {
            user_id: user_id.to_owned(),
            actions,
            client_id: params.get("client_id").cloned().unwrap_or_default(),
            redirect_uri: params.get("redirect_uri").cloned().unwrap_or_default(),
            lifespan: params
                .get("lifespan")
                .and_then(|value| value.parse().ok())
                .unwrap_or_default(),
        });
        return StatusCode::NO_CONTENT.into_response();
    }
    StatusCode::NOT_FOUND.into_response()
}

fn delete_session(shared: &Shared, headers: &HeaderMap, sid: String) -> Response {
    if headers.get("authorization").and_then(|v| v.to_str().ok())
        != Some("Bearer synthetic-admin-token")
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    shared.state.lock().unwrap().deleted_sessions.push(sid);
    StatusCode::NO_CONTENT.into_response()
}
