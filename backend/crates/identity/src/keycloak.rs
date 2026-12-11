//! The outbound calls to Keycloak, through the `openidconnect` crate: authorize URL, code
//! exchange (PKCE S256), realm JWKS, and the Admin API session delete (plain HTTPS).
//!
//! Every URL comes from [`IdentityConfig`] (ADR-0017 D2.1, AC-I5; no discovery document);
//! redirects are never followed; response bodies are never logged (they hold tokens). Errors carry
//! only a kind and an HTTP status.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openidconnect::core::{
    CoreAuthDisplay, CoreAuthPrompt, CoreAuthenticationFlow, CoreErrorResponseType,
    CoreGenderClaim, CoreJsonWebKey, CoreJsonWebKeySet, CoreJweContentEncryptionAlgorithm,
    CoreJwsSigningAlgorithm, CoreRevocableToken, CoreRevocationErrorResponse,
    CoreTokenIntrospectionResponse, CoreTokenType,
};
use openidconnect::{
    AdditionalClaims, AuthUrl, AuthenticationContextClass, AuthorizationCode, Client, ClientId,
    ClientSecret, CsrfToken, EmptyExtraTokenFields, EndpointNotSet, EndpointSet, IdToken,
    IdTokenFields, IssuerUrl, JsonWebKeySetUrl, Nonce, OAuth2TokenResponse, PkceCodeChallenge,
    PkceCodeVerifier, RedirectUrl, RequestTokenError, StandardErrorResponse,
    StandardTokenResponse, TokenResponse, TokenUrl,
};
use serde::{Deserialize, Serialize};

use crate::config::{ClientCredentials, IdentityConfig};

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

/// The Keycloak claims beyond the OIDC standard ones that we read (D2.2).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeycloakClaims {
    /// Keycloak user-session id (back-channel logout and Admin API logout).
    pub sid: Option<String>,
    /// Alias of the customer IdP that brokered the login, if any (D4.3).
    pub identity_provider: Option<String>,
    /// Not-before (seconds since the epoch); not an OIDC ID-token claim, checked when present.
    pub nbf: Option<i64>,
}

impl AdditionalClaims for KeycloakClaims {}

/// An ID token of the realm (signature not verified yet).
pub type KeycloakIdToken = IdToken<
    KeycloakClaims,
    CoreGenderClaim,
    CoreJweContentEncryptionAlgorithm,
    CoreJwsSigningAlgorithm,
>;

type TokenAnswer = StandardTokenResponse<
    IdTokenFields<
        KeycloakClaims,
        EmptyExtraTokenFields,
        CoreGenderClaim,
        CoreJweContentEncryptionAlgorithm,
        CoreJwsSigningAlgorithm,
    >,
    CoreTokenType,
>;

/// An OIDC client with the authorize and token endpoints set.
type OidcClient = Client<
    KeycloakClaims,
    CoreAuthDisplay,
    CoreGenderClaim,
    CoreJweContentEncryptionAlgorithm,
    CoreJsonWebKey,
    CoreAuthPrompt,
    StandardErrorResponse<CoreErrorResponseType>,
    TokenAnswer,
    CoreTokenIntrospectionResponse,
    CoreRevocableToken,
    CoreRevocationErrorResponse,
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointSet,
    EndpointNotSet,
>;

/// What one authorize URL asks Keycloak for.
pub struct AuthorizeRequest<'a> {
    pub state: &'a str,
    pub nonce: &'a str,
    pub code_verifier: &'a str,
    pub acr: &'a str,
    pub max_age: Duration,
    pub prompt_login: bool,
}

/// HTTP client for one realm.
pub struct Keycloak {
    http: reqwest::Client,
    config: Arc<IdentityConfig>,
    login: OidcClient,
    provisioning: OidcClient,
    issuer: IssuerUrl,
    jwks_url: JsonWebKeySetUrl,
    jwks: Mutex<JwksCache>,
    admin_token: tokio::sync::Mutex<Option<(String, Instant)>>,
}

#[derive(Default)]
struct JwksCache {
    keys: CoreJsonWebKeySet,
    fetched_at: Option<Instant>,
}

impl Keycloak {
    pub fn new(config: Arc<IdentityConfig>) -> Result<Self, KeycloakError> {
        let http = reqwest::Client::builder()
            .timeout(CALL_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .https_only(config.issuer.scheme() == "https")
            .build()
            .map_err(|_| KeycloakError::Unreachable)?;
        let bad = |_| KeycloakError::BadResponse;
        let issuer = IssuerUrl::new(config.issuer_str().to_owned()).map_err(bad)?;
        let auth_url = AuthUrl::from_url(config.oidc_endpoint("auth"));
        let token_url = TokenUrl::from_url(config.oidc_endpoint("token"));
        let redirect = RedirectUrl::from_url(config.redirect_uri.clone());
        let client = |credentials: &ClientCredentials| {
            Client::new(
                ClientId::new(credentials.client_id.clone()),
                issuer.clone(),
                CoreJsonWebKeySet::default(),
            )
            .set_client_secret(ClientSecret::new(
                credentials.client_secret.expose().to_owned(),
            ))
            .set_auth_uri(auth_url.clone())
            .set_token_uri(token_url.clone())
            .set_redirect_uri(redirect.clone())
        };
        Ok(Keycloak {
            login: client(&config.login_client),
            provisioning: client(&config.provisioning_client),
            jwks_url: JsonWebKeySetUrl::from_url(config.oidc_endpoint("certs")),
            issuer,
            http,
            config,
            jwks: Mutex::new(JwksCache::default()),
            admin_token: tokio::sync::Mutex::new(None),
        })
    }

    pub fn issuer(&self) -> &IssuerUrl {
        &self.issuer
    }

    pub fn client_id(&self) -> &str {
        &self.config.login_client.client_id
    }

    /// The Keycloak authorize URL (code flow, PKCE S256, `acr_values`, `max_age`, optional
    /// `prompt=login`).
    pub fn authorize_url(&self, request: &AuthorizeRequest<'_>) -> String {
        let state = request.state.to_owned();
        let nonce = request.nonce.to_owned();
        let challenge = PkceCodeChallenge::from_code_verifier_sha256(&PkceCodeVerifier::new(
            request.code_verifier.to_owned(),
        ));
        let mut authorize = self
            .login
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                move || CsrfToken::new(state),
                move || Nonce::new(nonce),
            )
            .set_pkce_challenge(challenge)
            .add_auth_context_value(AuthenticationContextClass::new(request.acr.to_owned()))
            .set_max_age(request.max_age);
        if request.prompt_login {
            authorize = authorize.add_prompt(CoreAuthPrompt::Login);
        }
        authorize.url().0.into()
    }

    /// Authorization code → ID token (the access token in the answer is dropped unread, D2.2).
    pub async fn exchange_code(
        &self,
        code: &str,
        code_verifier: &str,
    ) -> Result<KeycloakIdToken, KeycloakError> {
        let answer = self
            .login
            .exchange_code(AuthorizationCode::new(code.to_owned()))
            .set_pkce_verifier(PkceCodeVerifier::new(code_verifier.to_owned()))
            .request_async(&self.http)
            .await
            .map_err(token_error)?;
        answer
            .id_token()
            .cloned()
            .ok_or(KeycloakError::BadResponse)
    }

    /// The cached realm keys (empty before the first fetch).
    pub fn cached_keys(&self) -> CoreJsonWebKeySet {
        self.jwks
            .lock()
            .map(|cache| cache.keys.clone())
            .unwrap_or_default()
    }

    /// Refetches the JWKS after a key miss, at most once per [`JWKS_REFRESH_INTERVAL`] (`None` =
    /// not allowed yet). The lock is not held during the call.
    pub async fn refresh_keys(&self) -> Result<Option<CoreJsonWebKeySet>, KeycloakError> {
        {
            let mut cache = self.jwks.lock().map_err(|_| KeycloakError::BadResponse)?;
            if cache
                .fetched_at
                .is_some_and(|at| at.elapsed() < JWKS_REFRESH_INTERVAL)
            {
                return Ok(None);
            }
            // Counted before the call: a failing Keycloak is not retried faster either.
            cache.fetched_at = Some(Instant::now());
        }
        let keys = CoreJsonWebKeySet::fetch_async(&self.jwks_url, &self.http)
            .await
            .map_err(|error| match error {
                openidconnect::DiscoveryError::Request(_) => KeycloakError::Unreachable,
                openidconnect::DiscoveryError::Response(status, ..) => {
                    KeycloakError::Status(status.as_u16())
                }
                _ => KeycloakError::BadResponse,
            })?;
        if let Ok(mut cache) = self.jwks.lock() {
            cache.keys = keys.clone();
        }
        Ok(Some(keys))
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
        let answer = self
            .provisioning
            .exchange_client_credentials()
            .request_async(&self.http)
            .await
            .map_err(token_error)?;
        let token = answer.access_token().secret().clone();
        let lifetime = answer.expires_in().unwrap_or(Duration::from_secs(60));
        let valid_until = Instant::now() + lifetime.saturating_sub(ADMIN_TOKEN_MARGIN);
        *cached = Some((token.clone(), valid_until));
        Ok(token)
    }
}

/// A token-endpoint failure as a kind: an OAuth error answer is the client's problem
/// (`invalid_client` → 401, anything else → 400), a transport failure is `Unreachable`.
fn token_error<E: std::error::Error + 'static>(
    error: RequestTokenError<E, StandardErrorResponse<CoreErrorResponseType>>,
) -> KeycloakError {
    match error {
        RequestTokenError::ServerResponse(answer) => match answer.error() {
            CoreErrorResponseType::InvalidClient => KeycloakError::Status(401),
            _ => KeycloakError::Status(400),
        },
        RequestTokenError::Request(_) => KeycloakError::Unreachable,
        RequestTokenError::Parse(..) | RequestTokenError::Other(_) => KeycloakError::BadResponse,
    }
}
