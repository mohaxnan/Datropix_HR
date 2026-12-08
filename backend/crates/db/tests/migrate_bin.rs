//! The `migrate` binary: applies every migration to an EMPTY database, is idempotent, and refuses
//! to run as any role other than app_migrator.
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

use std::process::Command;

use db::migrations;
use db::roles;
use db::testing::TestDb;

fn run_migrate(url: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_migrate"))
        .env("DATABASE_MIGRATOR_URL", url)
        .env("APP_ENV", "test")
        .env("LOG_LEVEL", "info")
        .output()
        .expect("migrate binary runs")
}

#[tokio::test]
async fn migrate_runs_up_from_an_empty_database_and_is_idempotent() {
    let db = TestDb::create_empty().await;
    let url = db.url_as(roles::MIGRATOR);

    let first = run_migrate(&url);
    assert!(
        first.status.success(),
        "first run failed: {}",
        String::from_utf8_lossy(&first.stdout)
    );
    let second = run_migrate(&url);
    assert!(second.status.success(), "second run must be a no-op");
    // Logs are JSON lines and never contain the connection URL / password.
    let logs = String::from_utf8_lossy(&second.stdout);
    assert!(logs.contains("database schema is up to date"));
    assert!(!logs.contains("local-dev-password"));

    let admin = db.admin_pool().await;
    let versions: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE success ORDER BY version")
            .fetch_all(&admin)
            .await
            .unwrap();
    let expected: Vec<i64> = (1..=migrations::latest_version().unwrap()).collect();
    assert_eq!(versions, expected);
    admin.close().await;
    db.drop_database().await;
}

#[tokio::test]
async fn migrate_refuses_to_run_as_a_runtime_role() {
    let db = TestDb::create_empty().await;
    let output = run_migrate(&db.url_as(roles::USER));
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("migrations must run as app_migrator")
    );

    let admin = db.admin_pool().await;
    let tracked: bool =
        sqlx::query_scalar("SELECT to_regclass('public._sqlx_migrations') IS NOT NULL")
            .fetch_one(&admin)
            .await
            .unwrap();
    assert!(!tracked, "nothing may be applied by a runtime role");
    admin.close().await;
    db.drop_database().await;
}
