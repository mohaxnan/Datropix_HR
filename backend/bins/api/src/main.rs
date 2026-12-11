//! API server entry point: config → logging → bind → serve until a shutdown signal.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use api::config::ApiConfig;
use api::server::{ShutdownOutcome, serve};
use runtime::config::{AppEnv, ProcessEnv};

const DATABASE_CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

#[tokio::main]
async fn main() -> ExitCode {
    let config = match ApiConfig::from_env(&ProcessEnv) {
        Ok(config) => config,
        Err(error) => return fail_before_logging(&error),
    };
    if let Err(error) = runtime::telemetry::init(&config.runtime.log_level) {
        return fail_before_logging(&error);
    }

    let listener = match tokio::net::TcpListener::bind(config.bind_addr).await {
        Ok(listener) => listener,
        Err(error) => {
            tracing::error!(%error, bind_addr = %config.bind_addr, "cannot bind the API address");
            return ExitCode::FAILURE;
        }
    };
    tracing::info!(
        bind_addr = %config.bind_addr,
        app_env = config.runtime.app_env.as_str(),
        version = api::build_info::APP_VERSION,
        "api listening"
    );

    // Lazy: the api starts even while the database is down; `/health` reports it (503).
    let database = db::Database::connect_lazy(&config.database);
    let router = match config.identity.clone() {
        Some(identity_config) => {
            let clock: Arc<dyn kernel::Clock> = Arc::new(kernel::SystemClock);
            match identity::Identity::new(identity_config, database.clone(), clock) {
                Ok(identity) => api::build_router_with_identity(
                    database.clone(),
                    Arc::new(identity),
                    api::throttle::SignInThrottle::new(config.trusted_proxy_hops),
                ),
                Err(error) => {
                    tracing::error!(%error, "cannot build the Keycloak client");
                    return ExitCode::FAILURE;
                }
            }
        }
        None => {
            if !matches!(config.runtime.app_env, AppEnv::Local | AppEnv::Test) {
                tracing::warn!("sign-in is not configured (OIDC_*): nobody can sign in");
            }
            api::build_router(database.clone())
        }
    };
    let result = serve(
        listener,
        router,
        runtime::shutdown::shutdown_signal(),
        config.runtime.shutdown_timeout,
    )
    .await;
    // Bounded: never let a stuck connection keep the process alive after the grace period.
    if tokio::time::timeout(DATABASE_CLOSE_TIMEOUT, database.close())
        .await
        .is_err()
    {
        tracing::warn!("database pool did not close in time");
    }
    match result {
        Ok(ShutdownOutcome::Graceful) => {
            tracing::info!("api stopped");
            ExitCode::SUCCESS
        }
        Ok(ShutdownOutcome::TimedOut) => ExitCode::FAILURE,
        Err(error) => {
            tracing::error!(%error, "api server failed");
            ExitCode::FAILURE
        }
    }
}

/// The logger is not running yet, so the only place to report is stderr.
#[allow(clippy::print_stderr)]
fn fail_before_logging(error: &dyn std::error::Error) -> ExitCode {
    eprintln!("api failed to start: {error}");
    ExitCode::FAILURE
}
