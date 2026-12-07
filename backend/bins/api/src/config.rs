//! API process configuration (variables documented in the root `.env.example`).

use std::net::SocketAddr;

use runtime::config::{ConfigError, EnvSource, RuntimeConfig, read_or};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiConfig {
    pub runtime: RuntimeConfig,
    /// Address the HTTP server listens on.
    pub bind_addr: SocketAddr,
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
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn default_and_custom_bind_addr() {
        let empty = HashMap::new();
        assert_eq!(
            ApiConfig::from_env(&empty).unwrap().bind_addr.to_string(),
            "127.0.0.1:8080"
        );

        let custom = HashMap::from([("API_BIND_ADDR".to_owned(), "0.0.0.0:9000".to_owned())]);
        assert_eq!(
            ApiConfig::from_env(&custom).unwrap().bind_addr.to_string(),
            "0.0.0.0:9000"
        );

        let bad = HashMap::from([("API_BIND_ADDR".to_owned(), "not-an-address".to_owned())]);
        assert_eq!(ApiConfig::from_env(&bad).unwrap_err().name, "API_BIND_ADDR");
    }
}
