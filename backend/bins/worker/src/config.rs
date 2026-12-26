//! Worker process configuration (variables documented in the root `.env.example`).

use std::path::PathBuf;

use db::DbConfig;
use files::FilesConfig;
use runtime::config::{AppEnv, ConfigError, EnvSource, RuntimeConfig};

/// The worker's database URL. Same variable NAME as the api's, but the deploy injects the
/// `app_worker` secret here (infra/modules/platform/ecs.tf): never the api's role or the migrator.
pub const DATABASE_URL_VAR: &str = "DATABASE_URL";
/// The public web address (same variable the api reads): HR letters print a QR code pointing at
/// `<WEB_ORIGIN>/verify/<code>` (T-0123). Optional; local default below.
pub const WEB_ORIGIN_VAR: &str = "WEB_ORIGIN";
pub const DEFAULT_WEB_ORIGIN: &str = "http://localhost:5173";

/// The key-encryption key provider, same variables as the api's (T-0109).
pub const SECRETS_KEK_VAR: &str = "SECRETS_KEK";
pub const SECRETS_LOCAL_KEK_FILE_VAR: &str = "SECRETS_LOCAL_KEK_FILE";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerProcessConfig {
    pub runtime: RuntimeConfig,
    /// The worker's database connection (`DATABASE_URL`, required, role `app_worker`).
    /// `Debug` redacts the URL.
    pub database: DbConfig,
    /// `WEB_ORIGIN` (`http(s)://host[:port]`, no path), default [`DEFAULT_WEB_ORIGIN`].
    pub web_origin: String,
    /// `SECRETS_KEK=local`: the dev key file. `None` = no keyring in this process.
    pub local_kek_file: Option<PathBuf>,
    /// File storage and scanner (T-0111), same variables and rules as the api's.
    pub files: FilesConfig,
    /// Notice e-mails (T-0173 E9): `MAIL_ALLOW_PLAINTEXT=true` (local / test only) lets the demo send to the
    /// Mailpit catcher without TLS on a loopback or private address. Strict otherwise.
    pub mail_policy: alerts::email::MailPolicy,
}

impl WorkerProcessConfig {
    pub fn from_env(env: &impl EnvSource) -> Result<Self, ConfigError> {
        let web_origin = env
            .get(WEB_ORIGIN_VAR)
            .map(|value| value.trim().trim_end_matches('/').to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_WEB_ORIGIN.to_owned());
        if !(web_origin.starts_with("https://") || web_origin.starts_with("http://"))
            || web_origin.contains(char::is_whitespace)
        {
            return Err(ConfigError {
                name: WEB_ORIGIN_VAR,
                reason: "must be an http(s) origin such as https://app.example.com",
            });
        }
        let runtime = RuntimeConfig::from_env(env)?;
        let files = FilesConfig::from_lookup(
            |name| env.get(name),
            matches!(runtime.app_env, AppEnv::Local | AppEnv::Test),
        )
        .map_err(|error| ConfigError {
            name: error.name,
            reason: error.reason,
        })?;
        let mail_policy = alerts::email::MailPolicy::from_setting(
            env.get(alerts::email::ALLOW_PLAINTEXT_VAR).as_deref(),
            matches!(runtime.app_env, AppEnv::Local | AppEnv::Test),
        )
        .map_err(|reason| ConfigError {
            name: alerts::email::ALLOW_PLAINTEXT_VAR,
            reason,
        })?;
        Ok(WorkerProcessConfig {
            mail_policy,
            local_kek_file: local_kek_file(env, runtime.app_env)?,
            files,
            runtime,
            database: DbConfig::from_env(env, DATABASE_URL_VAR)?,
            web_origin,
        })
    }
}

/// The dev key file of `SECRETS_KEK=local`, refused outside `local` / `test` like in the api. The
/// cloud provider is not built into the binaries yet (T-0109): `aws-kms` means no keyring here.
fn local_kek_file(env: &impl EnvSource, app_env: AppEnv) -> Result<Option<PathBuf>, ConfigError> {
    let value = |name: &str| {
        env.get(name)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    match value(SECRETS_KEK_VAR).as_deref() {
        None | Some("aws-kms") => Ok(None),
        Some("local") => {
            secrets::check_kek_allowed(secrets::KekKind::Local, app_env.as_str()).map_err(
                |_| ConfigError {
                    name: SECRETS_KEK_VAR,
                    reason: "local is not allowed in staging or production (use aws-kms)",
                },
            )?;
            value(SECRETS_LOCAL_KEK_FILE_VAR)
                .map(|file| Some(PathBuf::from(file)))
                .ok_or(ConfigError {
                    name: SECRETS_LOCAL_KEK_FILE_VAR,
                    reason: "is required when SECRETS_KEK=local",
                })
        }
        Some(_) => Err(ConfigError {
            name: SECRETS_KEK_VAR,
            reason: "must be local or aws-kms",
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const URL: &str = "postgres://app_worker:placeholder-password@127.0.0.1:55432/datropix";

    #[test]
    fn database_url_is_required() {
        let env: HashMap<String, String> = HashMap::new();
        let error = WorkerProcessConfig::from_env(&env).unwrap_err();
        assert_eq!(error.name, DATABASE_URL_VAR);
    }

    #[test]
    fn web_origin_defaults_and_is_checked() {
        let mut env = HashMap::from([(DATABASE_URL_VAR.to_owned(), URL.to_owned())]);
        let config = WorkerProcessConfig::from_env(&env).unwrap();
        assert_eq!(config.web_origin, DEFAULT_WEB_ORIGIN);
        env.insert(
            WEB_ORIGIN_VAR.to_owned(),
            "https://app.example.test/".to_owned(),
        );
        let config = WorkerProcessConfig::from_env(&env).unwrap();
        assert_eq!(config.web_origin, "https://app.example.test");
        env.insert(WEB_ORIGIN_VAR.to_owned(), "app.example.test".to_owned());
        let error = WorkerProcessConfig::from_env(&env).unwrap_err();
        assert_eq!(error.name, WEB_ORIGIN_VAR);
    }

    #[test]
    fn the_local_key_and_the_test_scanner_are_for_local_work_only() {
        let env = |app_env: &str, name: &str, value: &str| {
            HashMap::from([
                (DATABASE_URL_VAR.to_owned(), URL.to_owned()),
                ("APP_ENV".to_owned(), app_env.to_owned()),
                (SECRETS_LOCAL_KEK_FILE_VAR.to_owned(), "dev.key".to_owned()),
                (name.to_owned(), value.to_owned()),
            ])
        };
        for (name, value) in [(files::config::SCANNER, "test"), (SECRETS_KEK_VAR, "local")] {
            for app_env in ["local", "test"] {
                assert!(WorkerProcessConfig::from_env(&env(app_env, name, value)).is_ok());
            }
            for app_env in ["staging", "production"] {
                let error = WorkerProcessConfig::from_env(&env(app_env, name, value)).unwrap_err();
                assert_eq!(error.name, name, "{app_env}");
            }
        }
    }

    #[test]
    fn debug_output_never_shows_the_password() {
        let env = HashMap::from([(DATABASE_URL_VAR.to_owned(), URL.to_owned())]);
        let config = WorkerProcessConfig::from_env(&env).unwrap();
        assert!(!format!("{config:?}").contains("placeholder-password"));
    }
}
