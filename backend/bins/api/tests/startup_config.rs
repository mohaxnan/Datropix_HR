//! The api binary refuses to start without `DATABASE_URL`: it exits at once with a clear error
//! that names the variable, before binding any port (T-0035 review: fail fast, never a silent
//! "healthy" api without a database). Checked for every APP_ENV, production first.
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

use std::net::TcpListener;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

/// A free local port: the api would listen there if it got past configuration.
fn free_addr() -> String {
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    probe.local_addr().unwrap().to_string()
}

fn run_api(app_env: &str, database_url: Option<&str>, bind_addr: &str) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_api"));
    command
        .env_remove("DATABASE_URL")
        .env("APP_ENV", app_env)
        .env("LOG_LEVEL", "info")
        .env("API_BIND_ADDR", bind_addr);
    if let Some(url) = database_url {
        command.env("DATABASE_URL", url);
    }
    command.output().expect("api binary runs")
}

#[test]
fn missing_database_url_stops_the_api_before_it_listens() {
    for app_env in ["production", "staging", "test", "local"] {
        for url in [None, Some(""), Some("   ")] {
            let addr = free_addr();
            let started = Instant::now();
            let output = run_api(app_env, url, &addr);
            let stderr = String::from_utf8_lossy(&output.stderr);

            assert!(
                !output.status.success(),
                "APP_ENV={app_env}: the api must not start without DATABASE_URL"
            );
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "APP_ENV={app_env}: must fail fast, not wait for a database"
            );
            assert!(
                stderr.contains(
                    "api failed to start: invalid configuration: DATABASE_URL is required"
                ),
                "APP_ENV={app_env}: unclear error: {stderr}"
            );
            assert!(
                !String::from_utf8_lossy(&output.stdout).contains("api listening"),
                "APP_ENV={app_env}: it must stop before binding"
            );
        }
    }
}

/// T-0109 guard (ADR-0013): the binary refuses the local dev key-encryption key in staging and
/// production, before it listens (local/test acceptance: `config::tests`).
#[test]
fn the_local_kek_stops_the_api_in_staging_and_production() {
    let url = "postgres://app_user:placeholder-password@127.0.0.1:1/datropix";
    for app_env in ["production", "staging"] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_api"));
        let output = command
            .env("APP_ENV", app_env)
            .env("LOG_LEVEL", "info")
            .env("API_BIND_ADDR", free_addr())
            .env("DATABASE_URL", url)
            .env("SECRETS_KEK", "local")
            .env("SECRETS_LOCAL_KEK_FILE", "does-not-matter.key")
            .output()
            .expect("api binary runs");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success(),
            "APP_ENV={app_env}: must refuse the local KEK"
        );
        assert!(
            stderr.contains("SECRETS_KEK local is not allowed in staging or production"),
            "APP_ENV={app_env}: unclear error: {stderr}"
        );
        assert!(
            !String::from_utf8_lossy(&output.stdout).contains("api listening"),
            "APP_ENV={app_env}: it must stop before binding"
        );
    }
}

#[test]
fn an_invalid_database_url_is_rejected_without_echoing_it() {
    let output = run_api(
        "production",
        Some("mysql://someone:placeholder-secret@db.invalid/x"),
        &free_addr(),
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(stderr.contains("DATABASE_URL"), "unclear error: {stderr}");
    assert!(
        !stderr.contains("placeholder-secret") && !stderr.contains("db.invalid"),
        "the URL must never be printed: {stderr}"
    );
}
