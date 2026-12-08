//! Applies the embedded migrations: `cargo run -p db --bin migrate`.
//!
//! Connects with `DATABASE_MIGRATOR_URL` and refuses to run as any role other than `app_migrator`
//! (the owner of every table, ADR-0002 A1.2). The roles must exist first (`bootstrap/roles.sql`).

use std::process::ExitCode;

use db::{DbConfig, migrations, roles};
use runtime::config::{ProcessEnv, RuntimeConfig};
use sqlx::postgres::PgPoolOptions;

#[tokio::main]
async fn main() -> ExitCode {
    let config = match RuntimeConfig::from_env(&ProcessEnv) {
        Ok(config) => config,
        Err(error) => return fail_before_logging(&error),
    };
    let db_config = match DbConfig::from_env(&ProcessEnv, "DATABASE_MIGRATOR_URL") {
        Ok(config) => config,
        Err(error) => return fail_before_logging(&error),
    };
    if let Err(error) = runtime::telemetry::init(&config.log_level) {
        return fail_before_logging(&error);
    }

    let pool = match PgPoolOptions::new()
        .max_connections(1)
        .connect_with(db_config.connect_options())
        .await
    {
        Ok(pool) => pool,
        Err(error) => {
            tracing::error!(
                error = &error as &dyn std::error::Error,
                "cannot connect to the database"
            );
            return ExitCode::FAILURE;
        }
    };

    match sqlx::query_scalar::<_, String>("SELECT current_user::text")
        .fetch_one(&pool)
        .await
    {
        Ok(user) if user == roles::MIGRATOR => {}
        Ok(_) => {
            tracing::error!(
                expected = roles::MIGRATOR,
                "migrations must run as app_migrator"
            );
            return ExitCode::FAILURE;
        }
        Err(error) => {
            tracing::error!(
                error = &error as &dyn std::error::Error,
                "cannot read current_user"
            );
            return ExitCode::FAILURE;
        }
    }

    match migrations::run(&pool).await {
        Ok(()) => {
            tracing::info!(
                latest_version = migrations::latest_version(),
                "database schema is up to date"
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            tracing::error!(error = &error as &dyn std::error::Error, "migration failed");
            ExitCode::FAILURE
        }
    }
}

/// The logger is not running yet, so the only place to report is stderr.
#[allow(clippy::print_stderr)]
fn fail_before_logging(error: &dyn std::error::Error) -> ExitCode {
    eprintln!("migrate failed to start: {error}");
    ExitCode::FAILURE
}
