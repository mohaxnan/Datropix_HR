//! I-SQL-8 canary: a runtime role granted `pg_read_all_data` (directly or through another role) is
//! reported. Role grants are CLUSTER-wide, so this is the only test in its binary, holds the db
//! harness bootstrap lock, and revokes the grant before it asserts.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use db::testing::{BOOTSTRAP_LOCK_KEY, TestDb};
use isolation_tests::catalog::sql8_problems;

#[tokio::test]
async fn canary_runtime_role_gains_pg_read_all_data_through_a_nested_role() {
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;
    // A second admin pool (each has one connection): one holds the lock, the other inspects.
    let locker = db.admin_pool().await;
    let mut conn = locker.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(BOOTSTRAP_LOCK_KEY)
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::raw_sql(
        "DROP ROLE IF EXISTS qa_canary_bridge;
         CREATE ROLE qa_canary_bridge NOLOGIN;
         GRANT pg_read_all_data TO qa_canary_bridge;
         GRANT qa_canary_bridge TO app_worker;",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    // Inspect in a separate task: even if the check panics, the grant is revoked below.
    let inspector = admin.clone();
    let problems = tokio::spawn(async move { sql8_problems(&inspector).await }).await;
    sqlx::raw_sql("REVOKE qa_canary_bridge FROM app_worker; DROP ROLE qa_canary_bridge;")
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(BOOTSTRAP_LOCK_KEY)
        .execute(&mut *conn)
        .await
        .unwrap();
    drop(conn);
    locker.close().await;
    let problems = problems.expect("sql8_problems ran");
    assert!(
        problems
            .iter()
            .any(|p| p.starts_with("app_worker: member of")
                && p.contains("pg_read_all_data")
                && p.contains("qa_canary_bridge")),
        "the nested pg_read_all_data membership was not reported:\n{}",
        problems.join("\n")
    );
    // And the cluster is clean again.
    assert!(
        sql8_problems(&admin).await.is_empty(),
        "role canary left the cluster dirty"
    );
    admin.close().await;
    db.drop_database().await;
}
