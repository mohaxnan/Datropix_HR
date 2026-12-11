//! Background worker: runs the Postgres job queue (ADR-0010) through the `jobs` crate until a
//! shutdown signal, then lets running jobs finish within `SHUTDOWN_TIMEOUT_SECONDS`.

mod config;

use std::process::ExitCode;

use config::WorkerProcessConfig;
use jobs::{JobsError, Registry, Worker, WorkerConfig};
use runtime::config::ProcessEnv;
use uuid::Uuid;

#[tokio::main]
async fn main() -> ExitCode {
    let config = match WorkerProcessConfig::from_env(&ProcessEnv) {
        Ok(config) => config,
        Err(error) => return fail_before_logging(&error),
    };
    if let Err(error) = runtime::telemetry::init(&config.runtime.log_level) {
        return fail_before_logging(&error);
    }

    // Connections open on first use: the worker starts (and logs) even while the database is
    // still coming up; claims fail and are retried every poll interval until it is reachable.
    let database = db::Database::connect_lazy(&config.database);
    let mut worker_config = WorkerConfig::new(format!("worker-{}", Uuid::now_v7()));
    worker_config.shutdown_grace = config.runtime.shutdown_timeout;
    let worker = match registry()
        .and_then(|registry| Worker::new(database.clone(), registry, worker_config.clone()))
    {
        Ok(worker) => worker,
        Err(error) => {
            tracing::error!(error = %error, "worker failed to start");
            return ExitCode::FAILURE;
        }
    };

    tracing::info!(
        app_env = config.runtime.app_env.as_str(),
        version = env!("CARGO_PKG_VERSION"),
        worker_id = %worker_config.worker_id,
        "worker started"
    );
    worker.run(runtime::shutdown::shutdown_signal()).await;
    database.close().await;
    tracing::info!("worker stopped");
    ExitCode::SUCCESS
}

/// The composition root: every module registers its job handlers, external writes, event
/// subscriptions and system tasks here (architecture/module-boundaries.md: bins wire, crates own
/// the logic). Built-in kinds (outbox dispatch, external read-back) need no registration.
fn registry() -> Result<Registry, JobsError> {
    Ok(Registry::new())
}

/// The logger is not running yet, so the only place to report is stderr.
#[allow(clippy::print_stderr)]
fn fail_before_logging(error: &dyn std::error::Error) -> ExitCode {
    eprintln!("worker failed to start: {error}");
    ExitCode::FAILURE
}
