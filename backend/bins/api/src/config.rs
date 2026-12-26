//! API process configuration (variables documented in the root `.env.example`).

use std::net::SocketAddr;

use std::path::PathBuf;

use db::DbConfig;
use files::FilesConfig;
use identity::{ClientCredentials, IdentityConfig, Secret};
use runtime::config::{AppEnv, ConfigError, EnvSource, RuntimeConfig, read_or};
use url::Url;

/// Name of the variable holding the api's database URL (role `app_user`).
pub const DATABASE_URL_VAR: &str = "DATABASE_URL";
/// Which key-encryption key provider the process uses: `local` (dev key file) or `aws-kms`.
pub const SECRETS_KEK_VAR: &str = "SECRETS_KEK";
/// `SECRETS_KEK=local`: path of the file holding the base64 dev key (outside the repository).
pub const SECRETS_LOCAL_KEK_FILE_VAR: &str = "SECRETS_LOCAL_KEK_FILE";
/// `SECRETS_KEK=aws-kms`: alias prefix of the per-tenant KMS keys (e.g. `alias/datropix-production-tenant-`).
pub const SECRETS_KMS_ALIAS_PREFIX_VAR: &str = "SECRETS_KMS_ALIAS_PREFIX";

/// Sign-in through Keycloak (ADR-0017, T-0093). All of them, or none (local runs without login).
pub const OIDC_ISSUER_VAR: &str = "OIDC_ISSUER";
pub const OIDC_CLIENT_ID_VAR: &str = "OIDC_CLIENT_ID";
pub const OIDC_CLIENT_SECRET_VAR: &str = "OIDC_CLIENT_SECRET";
pub const OIDC_REDIRECT_URI_VAR: &str = "OIDC_REDIRECT_URI";
pub const KEYCLOAK_PROVISIONING_CLIENT_ID_VAR: &str = "KEYCLOAK_PROVISIONING_CLIENT_ID";
pub const KEYCLOAK_PROVISIONING_CLIENT_SECRET_VAR: &str = "KEYCLOAK_PROVISIONING_CLIENT_SECRET";
/// Optional: the realm client named in invite e-mails (default `datropix-invite`).
pub const KEYCLOAK_INVITE_CLIENT_ID_VAR: &str = "KEYCLOAK_INVITE_CLIENT_ID";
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
    /// The tenant key-encryption key provider (ADR-0013), `None` when not configured (no keyring
    /// in this process yet). Checked at startup: the local dev key is refused in staging and
    /// production (T-0109 guard).
    pub kek: Option<KekSetting>,
    /// File storage and scanner (`FILES_S3_*`, `FILES_SCANNER`; T-0111). Files work only when both
    /// and the key-encryption key are set. The test scanner is refused outside `local` / `test`.
    pub files: FilesConfig,
    /// Notice e-mails (T-0173 E9): `MAIL_ALLOW_PLAINTEXT=true` (local / test only) lets the demo save the
    /// Mailpit catcher on a loopback or private address. Strict otherwise.
    pub mail_policy: alerts::email::MailPolicy,
}

/// The configured key-encryption key provider. Holds no key material (only a file path or an alias
/// prefix).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KekSetting {
    Local { key_file: PathBuf },
    AwsKms { alias_prefix: String },
}

impl KekSetting {
    pub fn kind(&self) -> secrets::KekKind {
        match self {
            KekSetting::Local { .. } => secrets::KekKind::Local,
            KekSetting::AwsKms { .. } => secrets::KekKind::AwsKms,
        }
    }

    /// Reads `SECRETS_KEK` (+ its variable) and applies the environment guard: the binary refuses
    /// to start with the local dev key outside `local` / `test`.
    pub fn from_env(env: &impl EnvSource, app_env: AppEnv) -> Result<Option<Self>, ConfigError> {
        let setting = match non_empty(env, SECRETS_KEK_VAR).as_deref() {
            None => return Ok(None),
            Some("local") => KekSetting::Local {
                key_file: PathBuf::from(non_empty(env, SECRETS_LOCAL_KEK_FILE_VAR).ok_or(
                    ConfigError {
                        name: SECRETS_LOCAL_KEK_FILE_VAR,
                        reason: "is required when SECRETS_KEK=local",
                    },
                )?),
            },
            Some("aws-kms") => KekSetting::AwsKms {
                alias_prefix: non_empty(env, SECRETS_KMS_ALIAS_PREFIX_VAR).ok_or(ConfigError {
                    name: SECRETS_KMS_ALIAS_PREFIX_VAR,
                    reason: "is required when SECRETS_KEK=aws-kms",
                })?,
            },
            Some(_) => {
                return Err(ConfigError {
                    name: SECRETS_KEK_VAR,
                    reason: "must be local or aws-kms",
                });
            }
        };
        secrets::check_kek_allowed(setting.kind(), app_env.as_str()).map_err(|_| ConfigError {
            name: SECRETS_KEK_VAR,
            reason: "local is not allowed in staging or production (use aws-kms)",
        })?;
        Ok(Some(setting))
    }
}

fn non_empty(env: &impl EnvSource, name: &str) -> Option<String> {
    env.get(name)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// Name of the variable holding [`ApiConfig::trusted_proxy_hops`].
pub const TRUSTED_PROXY_HOPS_VAR: &str = "API_TRUSTED_PROXY_HOPS";

impl ApiConfig {
    pub fn from_env(env: &impl EnvSource) -> Result<Self, ConfigError> {
        let runtime = RuntimeConfig::from_env(env)?;
        let kek = KekSetting::from_env(env, runtime.app_env)?;
        let files = files_from_env(env, runtime.app_env)?;
        let mail_policy = alerts::email::MailPolicy::from_setting(
            env.get(alerts::email::ALLOW_PLAINTEXT_VAR).as_deref(),
            matches!(runtime.app_env, AppEnv::Local | AppEnv::Test),
        )
        .map_err(|reason| ConfigError {
            name: alerts::email::ALLOW_PLAINTEXT_VAR,
            reason,
        })?;
        let trusted_proxy_hops: usize = read_or(env, TRUSTED_PROXY_HOPS_VAR, 0)?;
        if trusted_proxy_hops > 3 {
            return Err(ConfigError {
                name: TRUSTED_PROXY_HOPS_VAR,
                reason: "must be between 0 and 3",
            });
        }
        Ok(ApiConfig {
            identity: identity_from_env(env)?,
            trusted_proxy_hops,
            bind_addr: read_or(
                env,
                "API_BIND_ADDR",
                SocketAddr::from(([127, 0, 0, 1], 8080)),
            )?,
            database: DbConfig::from_env(env, DATABASE_URL_VAR)?,
            runtime,
            kek,
            files,
            mail_policy,
        })
    }
}

fn files_from_env(env: &impl EnvSource, app_env: AppEnv) -> Result<FilesConfig, ConfigError> {
    FilesConfig::from_lookup(
        |name| env.get(name),
        matches!(app_env, AppEnv::Local | AppEnv::Test),
    )
    .map_err(|error| ConfigError {
        name: error.name,
        reason: error.reason,
    })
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
        // T-0245: the login client is the browser client; no phone-app client before Phase 5.
        client_kinds: identity::ClientKinds::web_only(required(OIDC_CLIENT_ID_VAR)?.trim()),
        // Unset: the default. Set but blank, or the login client: refused by `validate` (s720-7).
        invite_client_id: env.get(KEYCLOAK_INVITE_CLIENT_ID_VAR).map_or_else(
            || identity::config::DEFAULT_INVITE_CLIENT_ID.to_owned(),
            |id| id.trim().to_owned(),
        ),
    };
    config.validate().map_err(|problem| ConfigError {
        name: match problem {
            identity::ConfigProblem::Issuer | identity::ConfigProblem::InsecureTransport => {
                OIDC_ISSUER_VAR
            }
            identity::ConfigProblem::RedirectUri => OIDC_REDIRECT_URI_VAR,
            identity::ConfigProblem::WebOrigin => WEB_ORIGIN_VAR,
            identity::ConfigProblem::InviteClient => KEYCLOAK_INVITE_CLIENT_ID_VAR,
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
    fn the_local_kek_is_refused_in_staging_and_production() {
        let with = |app_env: &str, kek: &[(&str, &str)]| {
            let mut pairs = vec![(DATABASE_URL_VAR, URL), ("APP_ENV", app_env)];
            pairs.extend_from_slice(kek);
            ApiConfig::from_env(&env(&pairs))
        };
        let local = [
            (SECRETS_KEK_VAR, "local"),
            (SECRETS_LOCAL_KEK_FILE_VAR, "dev-kek.key"),
        ];
        let kms = [
            (SECRETS_KEK_VAR, "aws-kms"),
            (SECRETS_KMS_ALIAS_PREFIX_VAR, "alias/datropix-test-tenant-"),
        ];
        for app_env in ["local", "test"] {
            assert_eq!(
                with(app_env, &local).unwrap().kek,
                Some(KekSetting::Local {
                    key_file: PathBuf::from("dev-kek.key")
                })
            );
        }
        for app_env in ["staging", "production"] {
            let error = with(app_env, &local).unwrap_err();
            assert_eq!(error.name, SECRETS_KEK_VAR, "{app_env}");
            assert!(with(app_env, &kms).unwrap().kek.is_some());
        }
        // Not configured: no keyring in the process (nothing to guard yet).
        assert_eq!(with("production", &[]).unwrap().kek, None);
        // Incomplete or unknown settings are refused, naming the variable only.
        assert_eq!(
            with("local", &[(SECRETS_KEK_VAR, "local")])
                .unwrap_err()
                .name,
            SECRETS_LOCAL_KEK_FILE_VAR
        );
        assert_eq!(
            with("production", &[(SECRETS_KEK_VAR, "aws-kms")])
                .unwrap_err()
                .name,
            SECRETS_KMS_ALIAS_PREFIX_VAR
        );
        assert_eq!(
            with("local", &[(SECRETS_KEK_VAR, "plaintext")])
                .unwrap_err()
                .name,
            SECRETS_KEK_VAR
        );
    }

    #[test]
    fn the_test_scanner_is_refused_in_staging_and_production() {
        let with = |app_env: &str, files: &[(&str, &str)]| {
            let mut pairs = vec![(DATABASE_URL_VAR, URL), ("APP_ENV", app_env)];
            pairs.extend_from_slice(files);
            ApiConfig::from_env(&env(&pairs))
        };
        let scanner = [(files::config::SCANNER, "test")];
        for app_env in ["local", "test"] {
            assert!(with(app_env, &scanner).unwrap().files.scanner.is_some());
        }
        for app_env in ["staging", "production"] {
            assert_eq!(
                with(app_env, &scanner).unwrap_err().name,
                files::config::SCANNER,
                "{app_env}"
            );
        }
        // Nothing set: the api starts without files.
        assert_eq!(
            with("production", &[]).unwrap().files,
            FilesConfig::default()
        );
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

    #[test]
    fn the_invite_client_defaults_and_is_never_blank_or_the_login_client() {
        let invite_client = |extra: &[(&str, &str)]| {
            ApiConfig::from_env(&with_identity(extra))
                .map(|config| config.identity.unwrap().invite_client_id)
                .map_err(|error| error.name)
        };
        assert_eq!(
            invite_client(&[]),
            Ok(identity::config::DEFAULT_INVITE_CLIENT_ID.to_owned())
        );
        assert_eq!(
            invite_client(&[(KEYCLOAK_INVITE_CLIENT_ID_VAR, " datropix-invite-2 ")]),
            Ok("datropix-invite-2".to_owned())
        );
        for bad in ["", "  ", "datropix-api"] {
            assert_eq!(
                invite_client(&[(KEYCLOAK_INVITE_CLIENT_ID_VAR, bad)]),
                Err(KEYCLOAK_INVITE_CLIENT_ID_VAR),
                "{bad:?}"
            );
        }
    }
}
