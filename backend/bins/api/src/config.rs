//! API process configuration (variables documented in the root `.env.example`).

use std::net::SocketAddr;

use db::DbConfig;
use identity::{ClientCredentials, IdentityConfig, Secret};
use runtime::config::{ConfigError, EnvSource, RuntimeConfig, read_or};
use url::Url;

/// Name of the variable holding the api's database URL (role `app_user`).
pub const DATABASE_URL_VAR: &str = "DATABASE_URL";

/// Sign-in through Keycloak (ADR-0017, T-0093). All of them, or none (local runs without login).
pub const OIDC_ISSUER_VAR: &str = "OIDC_ISSUER";
pub const OIDC_CLIENT_ID_VAR: &str = "OIDC_CLIENT_ID";
pub const OIDC_CLIENT_SECRET_VAR: &str = "OIDC_CLIENT_SECRET";
pub const OIDC_REDIRECT_URI_VAR: &str = "OIDC_REDIRECT_URI";
pub const KEYCLOAK_PROVISIONING_CLIENT_ID_VAR: &str = "KEYCLOAK_PROVISIONING_CLIENT_ID";
pub const KEYCLOAK_PROVISIONING_CLIENT_SECRET_VAR: &str = "KEYCLOAK_PROVISIONING_CLIENT_SECRET";
pub const WEB_ORIGIN_VAR: &str = "WEB_ORIGIN";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiConfig {
    pub runtime: RuntimeConfig,
    /// Address the HTTP server listens on.
    pub bind_addr: SocketAddr,
    /// The api's database connection (`DATABASE_URL`, required). `Debug` redacts the URL.
    pub database: DbConfig,
    /// Sign-in (Keycloak). `None` = no login on this process (fail closed: every `/v1` call answers
    /// 401 and `/v1/auth/*` answers 503; `main` logs a warning outside `local`/`test`). The deploy
    /// IaC adds the variables (claude-devops follow-up). `Debug` redacts secrets.
    pub identity: Option<IdentityConfig>,
    /// How many proxies of ours stand in front of the api (`API_TRUSTED_PROXY_HOPS`, 0–3): 0 =
    /// the TCP peer is the client; 1 = behind the AWS ALB (client = right-most
    /// `X-Forwarded-For` entry). Used for the per-source sign-in rate limit.
    pub trusted_proxy_hops: usize,
}

/// Name of the variable holding [`ApiConfig::trusted_proxy_hops`].
pub const TRUSTED_PROXY_HOPS_VAR: &str = "API_TRUSTED_PROXY_HOPS";

impl ApiConfig {
    pub fn from_env(env: &impl EnvSource) -> Result<Self, ConfigError> {
        let trusted_proxy_hops: usize = read_or(env, TRUSTED_PROXY_HOPS_VAR, 0)?;
        if trusted_proxy_hops > 3 {
            return Err(ConfigError {
                name: TRUSTED_PROXY_HOPS_VAR,
                reason: "must be between 0 and 3",
            });
        }
        Ok(ApiConfig {
            runtime: RuntimeConfig::from_env(env)?,
            identity: identity_from_env(env)?,
            trusted_proxy_hops,
            bind_addr: read_or(
                env,
                "API_BIND_ADDR",
                SocketAddr::from(([127, 0, 0, 1], 8080)),
            )?,
            database: DbConfig::from_env(env, DATABASE_URL_VAR)?,
        })
    }
}

fn identity_from_env(env: &impl EnvSource) -> Result<Option<IdentityConfig>, ConfigError> {
    let value = |name: &'static str| env.get(name).filter(|v| !v.trim().is_empty());
    let names = [
        OIDC_ISSUER_VAR,
        OIDC_CLIENT_ID_VAR,
        OIDC_CLIENT_SECRET_VAR,
        OIDC_REDIRECT_URI_VAR,
        KEYCLOAK_PROVISIONING_CLIENT_ID_VAR,
        KEYCLOAK_PROVISIONING_CLIENT_SECRET_VAR,
        WEB_ORIGIN_VAR,
    ];
    if names.iter().all(|name| value(name).is_none()) {
        return Ok(None);
    }
    let required = |name: &'static str| {
        value(name).ok_or(ConfigError {
            name,
            reason: "is required when sign-in is configured (OIDC_* / KEYCLOAK_* / WEB_ORIGIN)",
        })
    };
    let url = |name: &'static str| {
        Url::parse(required(name)?.trim()).map_err(|_| ConfigError {
            name,
            reason: "has an invalid value",
        })
    };
    let config = IdentityConfig {
        issuer: url(OIDC_ISSUER_VAR)?,
        login_client: ClientCredentials {
            client_id: required(OIDC_CLIENT_ID_VAR)?.trim().to_owned(),
            client_secret: Secret::new(required(OIDC_CLIENT_SECRET_VAR)?),
        },
        provisioning_client: ClientCredentials {
            client_id: required(KEYCLOAK_PROVISIONING_CLIENT_ID_VAR)?
                .trim()
                .to_owned(),
            client_secret: Secret::new(required(KEYCLOAK_PROVISIONING_CLIENT_SECRET_VAR)?),
        },
        redirect_uri: url(OIDC_REDIRECT_URI_VAR)?,
        web_origin: required(WEB_ORIGIN_VAR)?.trim().to_owned(),
    };
    config.validate().map_err(|problem| ConfigError {
        name: match problem {
            identity::ConfigProblem::Issuer | identity::ConfigProblem::InsecureTransport => {
                OIDC_ISSUER_VAR
            }
            identity::ConfigProblem::RedirectUri => OIDC_REDIRECT_URI_VAR,
            identity::ConfigProblem::WebOrigin => WEB_ORIGIN_VAR,
        },
        reason: "has an invalid value",
    })?;
    Ok(Some(config))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const URL: &str = "postgres://app_user:placeholder-password@127.0.0.1:55432/datropix";

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn with_identity(extra: &[(&str, &str)]) -> HashMap<String, String> {
        let mut map = env(&[
            (DATABASE_URL_VAR, URL),
            (OIDC_ISSUER_VAR, "http://127.0.0.1:58080/realms/datropix"),
            (OIDC_CLIENT_ID_VAR, "datropix-api"),
            (OIDC_CLIENT_SECRET_VAR, "placeholder-login-secret"),
            (OIDC_REDIRECT_URI_VAR, "http://localhost:5173/auth/callback"),
            (KEYCLOAK_PROVISIONING_CLIENT_ID_VAR, "datropix-provisioning"),
            (
                KEYCLOAK_PROVISIONING_CLIENT_SECRET_VAR,
                "placeholder-admin-secret",
            ),
            (WEB_ORIGIN_VAR, "http://localhost:5173"),
        ]);
        map.extend(env(extra));
        map
    }

    #[test]
    fn default_and_custom_bind_addr() {
        let minimal = env(&[(DATABASE_URL_VAR, URL)]);
        assert_eq!(
            ApiConfig::from_env(&minimal).unwrap().bind_addr.to_string(),
            "127.0.0.1:8080"
        );

        let custom = env(&[(DATABASE_URL_VAR, URL), ("API_BIND_ADDR", "0.0.0.0:9000")]);
        assert_eq!(
            ApiConfig::from_env(&custom).unwrap().bind_addr.to_string(),
            "0.0.0.0:9000"
        );

        let bad = env(&[(DATABASE_URL_VAR, URL), ("API_BIND_ADDR", "not-an-address")]);
        assert_eq!(ApiConfig::from_env(&bad).unwrap_err().name, "API_BIND_ADDR");
    }

    #[test]
    fn database_url_is_required_and_never_printed() {
        let missing = ApiConfig::from_env(&env(&[])).unwrap_err();
        assert_eq!(missing.name, DATABASE_URL_VAR);

        let bad =
            ApiConfig::from_env(&env(&[(DATABASE_URL_VAR, "placeholder-password")])).unwrap_err();
        assert_eq!(bad.name, DATABASE_URL_VAR);
        assert!(!bad.to_string().contains("placeholder-password"));

        let config = ApiConfig::from_env(&env(&[(DATABASE_URL_VAR, URL)])).unwrap();
        assert!(!format!("{config:?}").contains("placeholder-password"));
    }

    #[test]
    fn identity_is_all_or_nothing_and_secrets_are_not_printed() {
        assert!(
            ApiConfig::from_env(&env(&[(DATABASE_URL_VAR, URL)]))
                .unwrap()
                .identity
                .is_none()
        );
        let config = ApiConfig::from_env(&with_identity(&[])).unwrap();
        assert!(config.identity.is_some());
        let printed = format!("{config:?}");
        assert!(!printed.contains("placeholder-login-secret"));
        assert!(!printed.contains("placeholder-admin-secret"));

        let mut partial = with_identity(&[]);
        partial.remove(WEB_ORIGIN_VAR);
        assert_eq!(
            ApiConfig::from_env(&partial).unwrap_err().name,
            WEB_ORIGIN_VAR
        );

        let bad_origin = with_identity(&[(WEB_ORIGIN_VAR, "http://localhost:5173/")]);
        assert_eq!(
            ApiConfig::from_env(&bad_origin).unwrap_err().name,
            WEB_ORIGIN_VAR
        );
        let plain_http = with_identity(&[(OIDC_ISSUER_VAR, "http://auth.example/realms/datropix")]);
        assert_eq!(
            ApiConfig::from_env(&plain_http).unwrap_err().name,
            OIDC_ISSUER_VAR
        );
    }
}
