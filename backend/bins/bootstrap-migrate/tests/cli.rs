//! Process-level contract checks that need no database (issue 2026-12-09_0300 §1, §2, §5).
//! The full run against a TLS Postgres is tests/acceptance.sh (docker).
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_bootstrap-migrate");
const SECRETS: [&str; 4] = [
    "master-secret-value-0001",
    "user-secret-value-00001",
    "worker-secret-value-0001",
    "migrator-secret-value01",
];

fn base(url: &str) -> Vec<(&'static str, String)> {
    vec![
        ("APP_ENV", "test".into()),
        ("DB_MASTER_USER", "dxmaster".into()),
        ("DB_MASTER_PASSWORD", SECRETS[0].into()),
        ("APP_USER_PASSWORD", SECRETS[1].into()),
        ("APP_WORKER_PASSWORD", SECRETS[2].into()),
        ("APP_MIGRATOR_PASSWORD", SECRETS[3].into()),
        ("DATABASE_MIGRATOR_URL", url.into()),
    ]
}

fn run(args: &[&str], vars: &[(&str, String)]) -> (i32, String) {
    let mut command = Command::new(BIN);
    command.args(args).env_clear();
    // Windows needs SystemRoot for its socket layer; harmless elsewhere (not allow-listed: forces the
    // re-exec path, which is what the container always takes too: ECS sets PATH, HOSTNAME, ...).
    if let Ok(root) = std::env::var("SystemRoot") {
        command.env("SystemRoot", root);
    }
    for (name, value) in vars {
        command.env(name, value);
    }
    let Output {
        status,
        stdout,
        stderr,
    } = command.output().unwrap();
    let mut text = String::from_utf8(stdout).unwrap();
    text.push_str(&String::from_utf8(stderr).unwrap());
    (status.code().unwrap_or(-1), text)
}

fn assert_no_secret(output: &str) {
    for secret in SECRETS {
        assert!(!output.contains(secret), "secret leaked:\n{output}");
    }
    assert!(!output.contains("postgres://"), "URL leaked:\n{output}");
}

#[test]
fn any_argument_exits_2_without_echo() {
    for args in [
        &["--help"][..],
        &["migrate"],
        &["-c", "PGSSLMODE=disable"],
        &[""],
    ] {
        let (code, out) = run(args, &base("postgres://app_migrator:x@h/d"));
        assert_eq!(code, 2, "{args:?}: {out}");
        assert_eq!(out, "bootstrap-migrate: failed (takes no arguments)\n");
    }
}

#[test]
fn missing_input_names_the_variable() {
    let (code, out) = run(&[], &[]);
    assert_eq!(code, 1);
    assert_eq!(
        out,
        "config: failed (DB_MASTER_USER is required)\nbootstrap-migrate: failed\n"
    );
}

#[test]
fn url_downgrade_is_refused_and_libpq_variables_change_nothing() {
    let url = format!(
        "postgres://app_migrator:{}@db.example.test:5432/datropix?sslmode=disable",
        SECRETS[3]
    );
    let (code, clean) = run(&[], &base(&url));
    assert_eq!(code, 1);
    assert_eq!(
        clean,
        "config: failed (DATABASE_MIGRATOR_URL sslmode must be verify-full (no downgrade))\nbootstrap-migrate: failed\n"
    );
    assert_no_secret(&clean);

    let mut tampered = base(&url);
    for (name, value) in [
        ("PGSSLMODE", "disable"),
        ("PGHOST", "elsewhere.example.test"),
        ("PGHOSTADDR", "10.255.255.1"),
        ("PGOPTIONS", "-c log_statement=all"),
        ("PGSSLROOTCERT", "/nonexistent"),
        ("RUST_LOG", "trace"),
        ("LOG_LEVEL", "trace"),
    ] {
        tampered.push((name, value.into()));
    }
    let (code, out) = run(&[], &tampered);
    assert_eq!((code, out.as_str()), (1, clean.as_str()));
}

#[test]
fn migrator_url_must_match_the_migrator_secret() {
    let url = "postgres://app_migrator:another-password-value@db.example.test/datropix?sslmode=verify-full";
    let (code, out) = run(&[], &base(url));
    assert_eq!(code, 1);
    assert!(
        out.starts_with("config: failed (DATABASE_MIGRATOR_URL password differs"),
        "{out}"
    );
    assert_no_secret(&out);
    assert!(!out.contains("another-password-value"));
}

#[test]
fn migrator_url_must_not_name_a_system_database() {
    for db in ["postgres", "template0", "Template1", "RDSADMIN"] {
        let url = format!(
            "postgres://app_migrator:{}@db.example.test:5432/{db}?sslmode=verify-full",
            SECRETS[3]
        );
        let (code, out) = run(&[], &base(&url));
        assert_eq!(code, 1, "{db}: {out}");
        assert_eq!(
            out,
            "config: failed (DATABASE_MIGRATOR_URL must not name a system database)\nbootstrap-migrate: failed\n",
            "{db}"
        );
        assert_no_secret(&out);
    }
}

#[test]
fn valid_config_then_fixed_ca_path() {
    let url = format!(
        "postgres://app_migrator:{}@db.example.test:5432/datropix?sslmode=verify-full",
        SECRETS[3]
    );
    let (code, out) = run(&[], &base(&url));
    assert_no_secret(&out);
    assert!(out.starts_with("config: ok\n"), "{out}");
    // Outside the image the baked bundle does not exist: the binary must not look anywhere else.
    if !std::path::Path::new(bootstrap_migrate::CA_BUNDLE).exists() {
        assert_eq!(code, 1);
        assert_eq!(
            out,
            "config: ok\ntls: failed (CA bundle unreadable or empty)\nbootstrap-migrate: failed\n"
        );
    }
}
