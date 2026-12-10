//! The client-side verifier is accepted by a real PostgreSQL: set it with `ALTER ROLE … PASSWORD '<verifier>'`,
//! the server stores it unchanged, and a SCRAM login with the plaintext succeeds (a wrong one fails).
//! Needs the local / CI Postgres of the db test harness (`TEST_DATABASE_ADMIN_URL`, superuser).
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

use std::str::FromStr;

use bootstrap_migrate::scram;
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

fn admin_options() -> PgConnectOptions {
    let url = std::env::var("TEST_DATABASE_ADMIN_URL")
        .unwrap_or_else(|_| db::testing::DEFAULT_ADMIN_URL.to_owned());
    PgConnectOptions::from_str(&url).expect("TEST_DATABASE_ADMIN_URL")
}

async fn exec(conn: &mut PgConnection, sql: String) {
    // Audited: callers pass DDL built from a generated role name and a checked verifier only.
    sqlx::raw_sql(AssertSqlSafe(sql))
        .execute(conn)
        .await
        .expect("admin statement");
}

#[tokio::test]
async fn verifier_logs_in_with_scram() {
    let admin = admin_options();
    let mut conn = PgConnection::connect_with(&admin)
        .await
        .expect("admin connect");
    let role = format!("bm_scram_{}", uuid::Uuid::now_v7().simple());
    let password = "Synthetic-Pass-0001-ÄÖ"; // non-ASCII: SASLprep path
    let verifier = scram::verifier(password).expect("rng");
    assert!(scram::is_safe_verifier(&verifier));

    // Audited: `role` = constant prefix + generated UUID; `verifier` passed is_safe_verifier (no quote).
    exec(&mut conn, format!("CREATE ROLE {role} LOGIN")).await;
    // Audited: generated role name only.
    exec(
        &mut conn,
        format!("GRANT CONNECT ON DATABASE postgres TO {role}"),
    )
    .await;
    // Audited: generated role name + checked verifier (base64/$/: only).
    exec(
        &mut conn,
        format!("ALTER ROLE {role} PASSWORD '{verifier}'"),
    )
    .await;

    let stored: String = sqlx::query_scalar("SELECT rolpassword FROM pg_authid WHERE rolname = $1")
        .bind(&role)
        .fetch_one(&mut conn)
        .await
        .expect("rolpassword");
    assert_eq!(stored, verifier, "stored as sent, not re-hashed");

    let login = |pw: &str| {
        admin
            .clone()
            .username(&role)
            .password(pw)
            .database("postgres")
    };
    let who = match PgConnection::connect_with(&login(password)).await {
        Ok(mut ok) => {
            let who: Result<String, _> = sqlx::query_scalar("SELECT current_user::text")
                .fetch_one(&mut ok)
                .await;
            let _ = ok.close().await;
            who.ok()
        }
        Err(_) => None,
    };
    let bad = PgConnection::connect_with(&login("Synthetic-Pass-0001-AO")).await;

    // Audited: generated role name only.
    exec(
        &mut conn,
        format!("REVOKE CONNECT ON DATABASE postgres FROM {role}"),
    )
    .await;
    // Audited: generated role name only.
    exec(&mut conn, format!("DROP ROLE {role}")).await;

    assert_eq!(
        who.as_deref(),
        Some(role.as_str()),
        "SCRAM login with the plaintext behind the verifier"
    );
    match bad {
        Err(sqlx::Error::Database(e)) => assert_eq!(e.code().as_deref(), Some("28P01")),
        other => panic!(
            "wrong password must fail with 28P01, got {:?}",
            other.map(|_| ())
        ),
    }
}
