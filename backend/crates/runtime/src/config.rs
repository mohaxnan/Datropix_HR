//! Reading configuration from environment variables (documented in the root `.env.example`).
//!
//! Config errors name the variable but never echo its value (it may be a secret).

use std::collections::HashMap;
use std::str::FromStr;
use std::time::Duration;

/// Where configuration values come from. The process environment in production; a map in tests.
pub trait EnvSource {
    fn get(&self, name: &str) -> Option<String>;
}

/// The real process environment.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProcessEnv;

impl EnvSource for ProcessEnv {
    fn get(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }
}

impl EnvSource for HashMap<String, String> {
    fn get(&self, name: &str) -> Option<String> {
        HashMap::get(self, name).cloned()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid configuration: {name} {reason}")]
pub struct ConfigError {
    pub name: &'static str,
    pub reason: &'static str,
}

/// Reads `name`, falling back to `default` when it is unset or empty.
pub fn read_or<T: FromStr>(
    env: &impl EnvSource,
    name: &'static str,
    default: T,
) -> Result<T, ConfigError> {
    match env.get(name).filter(|value| !value.trim().is_empty()) {
        None => Ok(default),
        Some(value) => value.trim().parse().map_err(|_| ConfigError {
            name,
            reason: "has an invalid value",
        }),
    }
}

/// The deployment environment. Behavior differences between environments must stay minimal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppEnv {
    Local,
    Test,
    Staging,
    Production,
}

impl FromStr for AppEnv {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "local" => Ok(AppEnv::Local),
            "test" => Ok(AppEnv::Test),
            "staging" => Ok(AppEnv::Staging),
            "production" => Ok(AppEnv::Production),
            _ => Err(()),
        }
    }
}

impl AppEnv {
    pub const fn as_str(self) -> &'static str {
        match self {
            AppEnv::Local => "local",
            AppEnv::Test => "test",
            AppEnv::Staging => "staging",
            AppEnv::Production => "production",
        }
    }
}

/// Settings every process (api, worker) needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeConfig {
    pub app_env: AppEnv,
    /// A `tracing` filter directive, e.g. `info` or `info,kernel=debug`.
    pub log_level: String,
    /// How long in-flight work may take to finish after a shutdown signal.
    pub shutdown_timeout: Duration,
}

impl RuntimeConfig {
    pub fn from_env(env: &impl EnvSource) -> Result<Self, ConfigError> {
        let shutdown_secs: u64 = read_or(env, "SHUTDOWN_TIMEOUT_SECONDS", 20)?;
        if shutdown_secs == 0 || shutdown_secs > 300 {
            return Err(ConfigError {
                name: "SHUTDOWN_TIMEOUT_SECONDS",
                reason: "must be between 1 and 300",
            });
        }
        Ok(RuntimeConfig {
            app_env: read_or(env, "APP_ENV", AppEnv::Local)?,
            log_level: read_or(env, "LOG_LEVEL", "info".to_owned())?,
            shutdown_timeout: Duration::from_secs(shutdown_secs),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn defaults_when_unset_or_blank() {
        let config = RuntimeConfig::from_env(&env(&[("LOG_LEVEL", "  ")])).unwrap();
        assert_eq!(config.app_env, AppEnv::Local);
        assert_eq!(config.log_level, "info");
        assert_eq!(config.shutdown_timeout, Duration::from_secs(20));
    }

    #[test]
    fn reads_values() {
        let config = RuntimeConfig::from_env(&env(&[
            ("APP_ENV", "Staging"),
            ("LOG_LEVEL", "debug"),
            ("SHUTDOWN_TIMEOUT_SECONDS", "5"),
        ]))
        .unwrap();
        assert_eq!(config.app_env, AppEnv::Staging);
        assert_eq!(config.log_level, "debug");
        assert_eq!(config.shutdown_timeout, Duration::from_secs(5));
    }

    #[test]
    fn errors_name_the_variable_but_not_the_value() {
        let err =
            RuntimeConfig::from_env(&env(&[("APP_ENV", "secret-looking-value")])).unwrap_err();
        assert_eq!(err.name, "APP_ENV");
        assert!(!err.to_string().contains("secret-looking-value"));
        let err = RuntimeConfig::from_env(&env(&[("SHUTDOWN_TIMEOUT_SECONDS", "0")])).unwrap_err();
        assert_eq!(err.name, "SHUTDOWN_TIMEOUT_SECONDS");
    }
}
