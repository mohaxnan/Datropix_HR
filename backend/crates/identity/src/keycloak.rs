//! The outbound calls to Keycloak: code exchange, realm JWKS, Admin API session delete.
//!
//! Every URL comes from [`IdentityConfig`] (ADR-0017 D2.1, AC-I5); redirects are never followed;
//! response bodies are never logged (they hold tokens). Errors carry only a kind and an HTTP status.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use tokio::sync::Mutex;

use crate::config::{ClientCredentials, IdentityConfig};
use crate::jws::Jwk;

/// Timeout of one Keycloak call.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// D2.3: an unknown `kid` refreshes the JWKS at most once per this interval, so forged key ids
/// cannot make us hammer Keycloak.
pub const JWKS_REFRESH_INTERVAL: Duration = Duration::from_secs(60);
/// An admin access token is reused until this long before its expiry.
const ADMIN_TOKEN_MARGIN: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeycloakError {
    #[error("keycloak could not be reached")]
    Unreachable,
    #[error("keycloak answered HTTP {0}")]
    Status(u16),
    #[error("keycloak answered an unexpected body")]
    BadResponse,
}

/// HTTP client for one realm.
pub struct Keycloak {
    http: reqwest::Client,
    config: Arc<IdentityConfig>,
    jwks: Mutex<JwksCache>,
    admin_token: Mutex<Option<(String, Instant)>>,
}

#[derive(Default)]
struct JwksCache {
    keys: HashMap<String, Jwk>,
    fetched_at: Option<Instant>,
}

#[derive(Deserialize)]
struct TokenResponse {
    id_token: Option<String>,
    access_token: Option<String>,
    expires_in: Option<u64>,
}

#[derive(Deserialize)]
struct JwkSet {
    keys: Vec<Jwk>,
}

impl Keycloak {
    pub fn new(config: Arc<IdentityConfig>) -> Result<Self, KeycloakError> {
        let http = reqwest::Client::builder()
            .timeout(CALL_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .https_only(config.issuer.scheme() == "https")
            .build()
            .map_err(|_| KeycloakError::Unreachable)?;
        Ok(Keycloak {
            http,
            config,
            jwks: Mutex::new(JwksCache::default()),
            admin_token: Mutex::new(None),
        })
    }

    /// Authorization code → ID token (the access token in the answer is dropped unread, D2.2).
    pub async fn exchange_code(
        &self,
        code: &str,
        code_verifier: &str,
    ) -> Result<String, KeycloakError> {
        let client = &self.config.login_client;
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", self.config.redirect_uri.as_str()),
            ("code_verifier", code_verifier),
            ("client_id", client.client_id.as_str()),
        ];
        let response = self.token_request(client, &form).await?;
        response.id_token.ok_or(KeycloakError::BadResponse)
    }

    /// The realm key for `kid`. A miss refetches the JWKS, at most once per
    /// [`JWKS_REFRESH_INTERVAL`]; otherwise it answers `None`.
    pub async fn signing_key(&self, kid: &str) -> Result<Option<Jwk>, KeycloakError> {
        let mut cache = self.jwks.lock().await;
        if let Some(key) = cache.keys.get(kid) {
            return Ok(Some(key.clone()));
        }
        if cache
            .fetched_at
            .is_some_and(|at| at.elapsed() < JWKS_REFRESH_INTERVAL)
        {
            return Ok(None);
        }
        // Counted before the call: a failing Keycloak is not retried faster either.
        cache.fetched_at = Some(Instant::now());
        let url = self.config.oidc_endpoint("certs");
        let response = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|_| KeycloakError::Unreachable)?;
        let set: JwkSet = json(response).await?;
        cache.keys = set
            .keys
            .into_iter()
            .filter_map(|key| key.kid.clone().map(|kid| (kid, key)))
            .collect();
        Ok(cache.keys.get(kid).cloned())
    }

    /// Ends one Keycloak user session through the Admin API (D2.10). An already gone session
    /// (404) counts as ended.
    pub async fn delete_user_session(&self, sid: &str) -> Result<(), KeycloakError> {
        let Some((base, realm)) = self.config.realm() else {
            return Err(KeycloakError::BadResponse);
        };
        let mut url = base;
        url.path_segments_mut()
            .map_err(|_| KeycloakError::BadResponse)?
            .pop_if_empty()
            .extend(["admin", "realms", realm.as_str(), "sessions", sid]);
        let token = self.admin_token().await?;
        let response = self
            .http
            .delete(url)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|_| KeycloakError::Unreachable)?;
        match response.status().as_u16() {
            200..=299 | 404 => Ok(()),
            401 => {
                // A revoked or rotated admin token: drop it so the next call fetches a new one.
                *self.admin_token.lock().await = None;
                Err(KeycloakError::Status(401))
            }
            status => Err(KeycloakError::Status(status)),
        }
    }

    async fn admin_token(&self) -> Result<String, KeycloakError> {
        let mut cached = self.admin_token.lock().await;
        if let Some((token, valid_until)) = cached.as_ref()
            && Instant::now() < *valid_until
        {
            return Ok(token.clone());
        }
        let client = &self.config.provisioning_client;
        let form = [
            ("grant_type", "client_credentials"),
            ("client_id", client.client_id.as_str()),
        ];
        let response = self.token_request(client, &form).await?;
        let token = response.access_token.ok_or(KeycloakError::BadResponse)?;
        let lifetime = Duration::from_secs(response.expires_in.unwrap_or(60));
        let valid_until = Instant::now() + lifetime.saturating_sub(ADMIN_TOKEN_MARGIN);
        *cached = Some((token.clone(), valid_until));
        Ok(token)
    }

    async fn token_request(
        &self,
        client: &ClientCredentials,
        form: &[(&str, &str)],
    ) -> Result<TokenResponse, KeycloakError> {
        let response = self
            .http
            .post(self.config.oidc_endpoint("token"))
            .basic_auth(&client.client_id, Some(client.client_secret.expose()))
            .form(form)
            .send()
            .await
            .map_err(|_| KeycloakError::Unreachable)?;
        json(response).await
    }
}

async fn json<T: serde::de::DeserializeOwned>(
    response: reqwest::Response,
) -> Result<T, KeycloakError> {
    let status = response.status();
    if !status.is_success() {
        return Err(KeycloakError::Status(status.as_u16()));
    }
    response
        .json()
        .await
        .map_err(|_| KeycloakError::BadResponse)
}
