//! Worker process configuration (variables documented in the root `.env.example`).

use db::DbConfig;
use runtime::config::{ConfigError, EnvSource, RuntimeConfig};

/// The worker's database URL. Same variable NAME as the api's, but the deploy injects the
/// `app_worker` secret here (infra/modules/platform/ecs.tf): never the api's role or the migrator.
pub const DATABASE_URL_VAR: &str = "DATABASE_URL";
/// The public web address (same variable the api reads): HR letters print a QR code pointing at
/// `<WEB_ORIGIN>/verify/<code>` (T-0123). Optional; local default below.
pub const WEB_ORIGIN_VAR: &str = "WEB_ORIGIN";
pub const DEFAULT_WEB_ORIGIN: &str = "http://localhost:5173";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerProcessConfig {
    pub runtime: RuntimeConfig,
    /// The worker's database connection (`DATABASE_URL`, required, role `app_worker`).
    /// `Debug` redacts the URL.
    pub database: DbConfig,
    /// `WEB_ORIGIN` (`http(s)://host[:port]`, no path), default [`DEFAULT_WEB_ORIGIN`].
    pub web_origin: String,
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
        Ok(WorkerProcessConfig {
            runtime: RuntimeConfig::from_env(env)?,
            database: DbConfig::from_env(env, DATABASE_URL_VAR)?,
            web_origin,
        })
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
    fn debug_output_never_shows_the_password() {
        let env = HashMap::from([(DATABASE_URL_VAR.to_owned(), URL.to_owned())]);
        let config = WorkerProcessConfig::from_env(&env).unwrap();
        assert!(!format!("{config:?}").contains("placeholder-password"));
    }
}
