//! The outbound calls to Keycloak, through the `openidconnect` crate: authorize URL, code
//! exchange (PKCE S256), realm JWKS; and the Admin API calls of the provisioning client (plain
//! HTTPS, D4.6): session delete, and for invites find a user by e-mail, create a user, send the
//! actions e-mail. The provisioning client never reads or sets a credential (KC-10).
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
    PkceCodeVerifier, RedirectUrl, RequestTokenError, StandardErrorResponse, StandardTokenResponse,
    TokenResponse, TokenUrl,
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

/// The required actions an invited person may be sent (ADR-0017 D4.5): a new account gets all
/// three; an existing one only what it still has pending, plus the mailbox proof.
pub const VERIFY_EMAIL: &str = "VERIFY_EMAIL";
pub const UPDATE_PASSWORD: &str = "UPDATE_PASSWORD";
pub const CONFIGURE_TOTP: &str = "CONFIGURE_TOTP";
const INVITE_ACTIONS: [&str; 3] = [VERIFY_EMAIL, UPDATE_PASSWORD, CONFIGURE_TOTP];

/// One Keycloak account as the Admin API lists it (only the fields we read).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminUser {
    id: String,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    required_actions: Vec<String>,
}

/// A Keycloak account found or created for an invite: its id and the actions to e-mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitee {
    pub user_id: String,
    pub actions: Vec<&'static str>,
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
        answer.id_token().cloned().ok_or(KeycloakError::BadResponse)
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
        let url = self.admin_url(&["sessions", sid])?;
        let response = self
            .admin_call(|http, token| http.delete(url.clone()).bearer_auth(token))
            .await?;
        match response.status().as_u16() {
            200..=299 | 404 => Ok(()),
            status => Err(KeycloakError::Status(status)),
        }
    }

    /// The Keycloak account for an invited e-mail (ADR-0017 D4.5), created when there is none: a
    /// new account gets the required actions verify e-mail, set password and configure OTP. The
    /// answer is the account id and the actions to e-mail: always `VERIFY_EMAIL` (mailbox proof)
    /// plus the invite actions the account still has pending. `email` is already normalized.
    pub async fn invitee(&self, email: &str) -> Result<Invitee, KeycloakError> {
        let user = match self.find_user_by_email(email).await? {
            Some(user) => user,
            None => match self.create_user(email).await? {
                Some(user) => user,
                // Created by a parallel call between our lookup and our create.
                None => self
                    .find_user_by_email(email)
                    .await?
                    .ok_or(KeycloakError::BadResponse)?,
            },
        };
        let actions = INVITE_ACTIONS
            .into_iter()
            .filter(|action| {
                *action == VERIFY_EMAIL
                    || user
                        .required_actions
                        .iter()
                        .any(|held| held.as_str() == *action)
            })
            .collect();
        Ok(Invitee {
            user_id: user.id,
            actions,
        })
    }

    /// Sends the account its actions e-mail (`execute-actions-email`): the link is valid for
    /// `lifespan` and ends at `redirect` (our invite page, D4.5). Keycloak writes the e-mail; we
    /// never see the action token.
    pub async fn send_actions_email(
        &self,
        user_id: &str,
        actions: &[&str],
        redirect: &url::Url,
        lifespan: Duration,
    ) -> Result<(), KeycloakError> {
        let url = self.admin_url(&["users", user_id, "execute-actions-email"])?;
        let lifespan = lifespan.as_secs().max(1).to_string();
        let query = [
            // The invite client (its redirect URIs allow the invite page), never the login client.
            ("client_id", self.config.invite_client_id.as_str()),
            ("redirect_uri", redirect.as_str()),
            ("lifespan", lifespan.as_str()),
        ];
        let response = self
            .admin_call(|http, token| {
                http.put(url.clone())
                    .bearer_auth(token)
                    .query(&query)
                    .json(&actions)
            })
            .await?;
        match response.status().as_u16() {
            200..=299 => Ok(()),
            status => Err(KeycloakError::Status(status)),
        }
    }

    /// The account whose e-mail is exactly `email` (duplicate e-mails are off in the realm).
    async fn find_user_by_email(&self, email: &str) -> Result<Option<AdminUser>, KeycloakError> {
        let url = self.admin_url(&["users"])?;
        let query = [("email", email), ("exact", "true")];
        let response = self
            .admin_call(|http, token| http.get(url.clone()).bearer_auth(token).query(&query))
            .await?;
        if !response.status().is_success() {
            return Err(KeycloakError::Status(response.status().as_u16()));
        }
        let users: Vec<AdminUser> = response
            .json()
            .await
            .map_err(|_| KeycloakError::BadResponse)?;
        // `exact=true` already matches the whole address; the check keeps a looser server honest.
        Ok(users.into_iter().find(|user| {
            user.email
                .as_deref()
                .is_some_and(|found| found.eq_ignore_ascii_case(email))
        }))
    }

    /// Creates an enabled account with an unverified e-mail and the three invite actions.
    /// `None` = the e-mail already has an account (409).
    async fn create_user(&self, email: &str) -> Result<Option<AdminUser>, KeycloakError> {
        let url = self.admin_url(&["users"])?;
        let body = serde_json::json!({
            "username": email,
            "email": email,
            "enabled": true,
            "emailVerified": false,
            "requiredActions": INVITE_ACTIONS,
        });
        let response = self
            .admin_call(|http, token| http.post(url.clone()).bearer_auth(token).json(&body))
            .await?;
        match response.status().as_u16() {
            201 => {}
            409 => return Ok(None),
            status => return Err(KeycloakError::Status(status)),
        }
        // Keycloak answers the new account's URL; its last path segment is the id.
        let id = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|location| url::Url::parse(location).ok())
            .and_then(|location| {
                location
                    .path_segments()
                    .and_then(|mut segments| segments.next_back().map(str::to_owned))
            })
            .filter(|id| !id.is_empty())
            .ok_or(KeycloakError::BadResponse)?;
        Ok(Some(AdminUser {
            id,
            email: Some(email.to_owned()),
            required_actions: INVITE_ACTIONS
                .iter()
                .map(|action| (*action).to_owned())
                .collect(),
        }))
    }

    /// `{server}/admin/realms/{realm}/<segments>` (each segment path-encoded).
    fn admin_url(&self, segments: &[&str]) -> Result<url::Url, KeycloakError> {
        let Some((base, realm)) = self.config.realm() else {
            return Err(KeycloakError::BadResponse);
        };
        let mut url = base;
        url.path_segments_mut()
            .map_err(|_| KeycloakError::BadResponse)?
            .pop_if_empty()
            .extend(["admin", "realms", realm.as_str()])
            .extend(segments);
        Ok(url)
    }

    /// One Admin API call with the cached admin token. A 401 drops the token (revoked or rotated)
    /// so the next call fetches a new one; the 401 itself is answered as is.
    async fn admin_call(
        &self,
        build: impl Fn(&reqwest::Client, &str) -> reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, KeycloakError> {
        let token = self.admin_token().await?;
        let response = build(&self.http, &token)
            .send()
            .await
            .map_err(|_| KeycloakError::Unreachable)?;
        if response.status().as_u16() == 401 {
            *self.admin_token.lock().await = None;
            return Err(KeycloakError::Status(401));
        }
        Ok(response)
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
