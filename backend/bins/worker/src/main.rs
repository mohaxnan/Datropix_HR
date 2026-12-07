//! Background worker. Skeleton only: it starts, logs, and stops cleanly on a shutdown signal.
//! The job loop (Postgres queue, ADR-0010) is added with the `jobs` platform crate (Phase 2).

use std::process::ExitCode;

use runtime::config::{ProcessEnv, RuntimeConfig};

#[tokio::main]
async fn main() -> ExitCode {
    let config = match RuntimeConfig::from_env(&ProcessEnv) {
        Ok(config) => config,
        Err(error) => return fail_before_logging(&error),
    };
    if let Err(error) = runtime::telemetry::init(&config.log_level) {
        return fail_before_logging(&error);
    }

    tracing::info!(
        app_env = config.app_env.as_str(),
        version = env!("CARGO_PKG_VERSION"),
        "worker started (no jobs registered yet)"
    );
    runtime::shutdown::shutdown_signal().await;
    tracing::info!("worker stopped");
    ExitCode::SUCCESS
}

/// The logger is not running yet, so the only place to report is stderr.
#[allow(clippy::print_stderr)]
fn fail_before_logging(error: &dyn std::error::Error) -> ExitCode {
    eprintln!("worker failed to start: {error}");
    ExitCode::FAILURE
}
