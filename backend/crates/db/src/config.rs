//! Database connection settings (variables documented in the root `.env.example`).

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use runtime::config::{ConfigError, EnvSource, read_or};
use sqlx::postgres::PgConnectOptions;

/// Connection settings for one role. `Debug` never prints the URL (it holds a password).
#[derive(Clone, PartialEq, Eq)]
pub struct DbConfig {
    url: String,
    /// Upper bound of pooled connections.
    pub max_connections: u32,
    /// How long a caller waits for a free connection before the database counts as unavailable.
    pub acquire_timeout: Duration,
}

impl DbConfig {
    pub const DEFAULT_MAX_CONNECTIONS: u32 = 10;
    pub const DEFAULT_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);

    /// Settings with defaults. Fails if `url` is not a valid `postgres://` URL.
    pub fn new(url: impl Into<String>) -> Result<Self, ConfigError> {
        let url = url.into();
        parse_url(&url).map_err(|()| ConfigError {
            name: "database url",
            reason: "is not a valid postgres:// URL",
        })?;
        Ok(DbConfig {
            url,
            max_connections: Self::DEFAULT_MAX_CONNECTIONS,
            acquire_timeout: Self::DEFAULT_ACQUIRE_TIMEOUT,
        })
    }

    /// Reads the URL from `url_var` (required) and `DATABASE_MAX_CONNECTIONS` (1..=100, default 10).
    /// Errors name the variable, never its value.
    pub fn from_env(env: &impl EnvSource, url_var: &'static str) -> Result<Self, ConfigError> {
        let url = env
            .get(url_var)
            .filter(|value| !value.trim().is_empty())
            .ok_or(ConfigError {
                name: url_var,
                reason: "is required",
            })?;
        let mut config = DbConfig::new(url.trim()).map_err(|error| ConfigError {
            name: url_var,
            reason: error.reason,
        })?;
        let max_connections: u32 = read_or(
            env,
            "DATABASE_MAX_CONNECTIONS",
            Self::DEFAULT_MAX_CONNECTIONS,
        )?;
        if !(1..=100).contains(&max_connections) {
            return Err(ConfigError {
                name: "DATABASE_MAX_CONNECTIONS",
                reason: "must be between 1 and 100",
            });
        }
        config.max_connections = max_connections;
        Ok(config)
    }

    /// The parsed connection options (carry the password: never log them).
    pub fn connect_options(&self) -> PgConnectOptions {
        // Validated in `new`; a fresh parse cannot fail.
        parse_url(&self.url).unwrap_or_default()
    }
}

fn parse_url(url: &str) -> Result<PgConnectOptions, ()> {
    if !(url.starts_with("postgres://") || url.starts_with("postgresql://")) {
        return Err(());
    }
    PgConnectOptions::from_str(url).map_err(|_| ())
}

impl fmt::Debug for DbConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DbConfig")
            .field("url", &"[REDACTED]")
            .field("max_connections", &self.max_connections)
            .field("acquire_timeout", &self.acquire_timeout)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const URL: &str = "postgres://app_user:secret-value@127.0.0.1:55432/datropix";

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn reads_url_and_defaults() {
        let config = DbConfig::from_env(&env(&[("DATABASE_URL", URL)]), "DATABASE_URL").unwrap();
        assert_eq!(config.max_connections, 10);
        assert_eq!(config.connect_options().get_database(), Some("datropix"));
        assert_eq!(config.connect_options().get_username(), "app_user");
    }

    #[test]
    fn url_is_required_and_validated_without_echo() {
        let missing = DbConfig::from_env(&env(&[]), "DATABASE_URL").unwrap_err();
        assert_eq!(missing.name, "DATABASE_URL");

        let bad = DbConfig::from_env(
            &env(&[("DATABASE_URL", "mysql://secret-value@host/db")]),
            "DATABASE_URL",
        )
        .unwrap_err();
        assert_eq!(bad.name, "DATABASE_URL");
        assert!(!bad.to_string().contains("secret-value"));
    }

    #[test]
    fn max_connections_is_bounded() {
        let err = DbConfig::from_env(
            &env(&[("DATABASE_URL", URL), ("DATABASE_MAX_CONNECTIONS", "0")]),
            "DATABASE_URL",
        )
        .unwrap_err();
        assert_eq!(err.name, "DATABASE_MAX_CONNECTIONS");
        let ok = DbConfig::from_env(
            &env(&[("DATABASE_URL", URL), ("DATABASE_MAX_CONNECTIONS", "25")]),
            "DATABASE_URL",
        )
        .unwrap();
        assert_eq!(ok.max_connections, 25);
    }

    #[test]
    fn debug_never_prints_the_url() {
        let config = DbConfig::new(URL).unwrap();
        let printed = format!("{config:?}");
        assert!(!printed.contains("secret-value"));
        assert!(printed.contains("[REDACTED]"));
    }
}
