//! Worker process configuration (variables documented in the root `.env.example`).

use db::DbConfig;
use runtime::config::{ConfigError, EnvSource, RuntimeConfig};

/// The worker's database URL. Same variable NAME as the api's, but the deploy injects the
/// `app_worker` secret here (infra/modules/platform/ecs.tf): never the api's role or the migrator.
pub const DATABASE_URL_VAR: &str = "DATABASE_URL";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerProcessConfig {
    pub runtime: RuntimeConfig,
    /// The worker's database connection (`DATABASE_URL`, required, role `app_worker`).
    /// `Debug` redacts the URL.
    pub database: DbConfig,
}

impl WorkerProcessConfig {
    pub fn from_env(env: &impl EnvSource) -> Result<Self, ConfigError> {
        Ok(WorkerProcessConfig {
            runtime: RuntimeConfig::from_env(env)?,
            database: DbConfig::from_env(env, DATABASE_URL_VAR)?,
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
    fn debug_output_never_shows_the_password() {
        let env = HashMap::from([(DATABASE_URL_VAR.to_owned(), URL.to_owned())]);
        let config = WorkerProcessConfig::from_env(&env).unwrap();
        assert!(!format!("{config:?}").contains("placeholder-password"));
    }
}
