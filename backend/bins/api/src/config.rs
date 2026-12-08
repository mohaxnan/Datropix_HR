//! API process configuration (variables documented in the root `.env.example`).

use std::net::SocketAddr;

use db::DbConfig;
use runtime::config::{ConfigError, EnvSource, RuntimeConfig, read_or};

/// Name of the variable holding the api's database URL (role `app_user`).
pub const DATABASE_URL_VAR: &str = "DATABASE_URL";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiConfig {
    pub runtime: RuntimeConfig,
    /// Address the HTTP server listens on.
    pub bind_addr: SocketAddr,
    /// The api's database connection (`DATABASE_URL`, required). `Debug` redacts the URL.
    pub database: DbConfig,
}

impl ApiConfig {
    pub fn from_env(env: &impl EnvSource) -> Result<Self, ConfigError> {
        Ok(ApiConfig {
            runtime: RuntimeConfig::from_env(env)?,
            bind_addr: read_or(
                env,
                "API_BIND_ADDR",
                SocketAddr::from(([127, 0, 0, 1], 8080)),
            )?,
            database: DbConfig::from_env(env, DATABASE_URL_VAR)?,
        })
    }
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
}
