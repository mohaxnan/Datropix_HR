//! Entry point of the bootstrap-migrate image (see lib.rs for the steps).
//!
//! Exit codes: 0 = every step ok; 1 = a step failed; 2 = called with arguments (it takes none: the ECS task
//! sets `command = []`, and RunTask overrides can only change `command`).

use std::process::{Command, ExitCode};

use bootstrap_migrate::{env, report};

fn main() -> ExitCode {
    if std::env::args_os().len() > 1 {
        // The arguments are not echoed: they could hold anything.
        report("bootstrap-migrate: failed (takes no arguments)");
        return ExitCode::from(2);
    }

    // sqlx reads PG* variables (some cannot be unset through its API), so never run with a variable outside
    // the allow-list: re-execute this binary with only the allowed ones. The child sees a clean environment
    // and runs the steps; no loop is possible (a cleaned environment never needs cleaning).
    if env::needs_clean_env(std::env::vars_os()) {
        let Ok(exe) = std::env::current_exe() else {
            report("bootstrap-migrate: failed (cannot locate own executable)");
            return ExitCode::FAILURE;
        };
        return match Command::new(exe)
            .env_clear()
            .envs(env::clean_env(std::env::vars_os()))
            .status()
        {
            Ok(status) => status
                .code()
                .and_then(|code| u8::try_from(code).ok())
                .map_or(ExitCode::FAILURE, ExitCode::from),
            Err(_) => {
                report("bootstrap-migrate: failed (cannot start with a clean environment)");
                ExitCode::FAILURE
            }
        };
    }

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => {
            report("bootstrap-migrate: failed (cannot start the async runtime)");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(bootstrap_migrate::run(|name| std::env::var(name).ok())) {
        Ok(()) => {
            report("bootstrap-migrate: ok");
            ExitCode::SUCCESS
        }
        Err(bootstrap_migrate::StepFailed) => {
            report("bootstrap-migrate: failed");
            ExitCode::FAILURE
        }
    }
}
