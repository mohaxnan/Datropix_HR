//! The `db` crate helper: tenant transactions, pooled-connection hygiene, health probe
//! (ADR-0002 §3-4).
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

mod common;

use common::seed_tenant;
use db::testing::TestDb;
use db::{Database, DbConfig, DbError, roles};
use uuid::Uuid;

/// A real `Database` (public API) with ONE pooled connection, so consecutive transactions are
/// guaranteed to reuse the same server session.
async fn single_connection(db: &TestDb, role: &str) -> Database {
    let mut config = DbConfig::new(db.url_as(role)).unwrap();
    config.max_connections = 1;
    Database::connect(&config).await.unwrap()
}

async fn current_tenant_setting(conn: &mut sqlx::PgConnection) -> String {
    sqlx::query_scalar("SELECT current_setting('app.tenant_id', true)")
        .fetch_one(conn)
        .await
        .unwrap()
}

#[tokio::test]
async fn tenant_transactions_set_the_tenant_locally_and_never_leak_it_through_the_pool() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;
    let database = single_connection(&db, roles::USER).await;

    let mut tx = database.begin_tenant(&a.context()).await.unwrap();
    assert_eq!(current_tenant_setting(&mut tx).await, a.id.to_string());
    tx.commit().await.unwrap();

    // Same server session, next transaction without a tenant: nothing carried over.
    let mut tx = database.begin_without_tenant().await.unwrap();
    assert_eq!(current_tenant_setting(&mut tx).await, "");
    let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM demo_notes")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(visible, 0);
    tx.commit().await.unwrap();

    // Same session, tenant B: only B.
    let mut tx = database.begin_tenant(&b.context()).await.unwrap();
    let tenants: Vec<Uuid> = sqlx::query_scalar("SELECT DISTINCT tenant_id FROM demo_notes")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(tenants, vec![b.id]);
    tx.commit().await.unwrap();
    database.close().await;
    db.drop_database().await;
}

#[tokio::test]
async fn a_forbidden_session_level_set_cannot_poison_later_transactions() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;
    let database = single_connection(&db, roles::USER).await;

    // Simulate a bug: code inside a tenant-A transaction runs a SESSION-level SET to tenant B.
    let mut tx = database.begin_tenant(&a.context()).await.unwrap();
    // Audited: the value is a generated UUID (SET cannot take a bind parameter).
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SET app.tenant_id = '{}'",
        b.id
    )))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    // Every later transaction sets its own value first, so the poisoned session value is ignored.
    let mut tx = database.begin_without_tenant().await.unwrap();
    assert_eq!(current_tenant_setting(&mut tx).await, "");
    tx.rollback().await.unwrap();
    let mut tx = database.begin_tenant(&a.context()).await.unwrap();
    assert_eq!(current_tenant_setting(&mut tx).await, a.id.to_string());
    let tenants: Vec<Uuid> = sqlx::query_scalar("SELECT DISTINCT tenant_id FROM demo_notes")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(tenants, vec![a.id]);
    tx.rollback().await.unwrap();
    database.close().await;
    db.drop_database().await;
}

/// Session-level `SET app.tenant_id` on a raw pooled connection, then return it to the pool.
async fn poison_session(conn: &mut sqlx::PgConnection, tenant: Uuid) {
    // Audited: the value is a generated UUID (SET cannot take a bind parameter).
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SET app.tenant_id = '{tenant}'"
    )))
    .execute(&mut *conn)
    .await
    .unwrap();
    assert_eq!(current_tenant_setting(conn).await, tenant.to_string());
}

async fn visible_note_tenants(conn: &mut sqlx::PgConnection) -> Vec<Uuid> {
    sqlx::query_scalar("SELECT DISTINCT tenant_id FROM demo_notes")
        .fetch_all(conn)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_pool_resets_a_session_level_tenant_before_the_connection_is_reused() {
    let db = TestDb::create().await;
    seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;

    // Negative control: a pool WITHOUT the reset hook leaks the session value to the next borrower
    // (this is the hole the hook closes; if this ever stops leaking, the test proves nothing).
    let unprotected = db.raw_pool_as(roles::USER).await;
    let mut conn = unprotected.acquire().await.unwrap();
    poison_session(&mut conn, b.id).await;
    drop(conn);
    let mut conn = unprotected.acquire().await.unwrap();
    assert_eq!(current_tenant_setting(&mut conn).await, b.id.to_string());
    assert_eq!(visible_note_tenants(&mut conn).await, vec![b.id]);
    drop(conn);
    unprotected.close().await;

    // The real `Database` pool (one connection, so the same server session is reused).
    let database = single_connection(&db, roles::USER).await;
    let mut conn = database.acquire_raw_for_test().await.unwrap();
    let session_before: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    poison_session(&mut conn, b.id).await;
    drop(conn);

    let mut conn = database.acquire_raw_for_test().await.unwrap();
    let session_after: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(session_before, session_after, "same server session reused");
    assert_eq!(current_tenant_setting(&mut conn).await, "");
    assert!(visible_note_tenants(&mut conn).await.is_empty());
    drop(conn);

    // Same through a transaction wrapper: a SET inside a committed TenantTx does not survive either.
    let mut tx = database.begin_tenant(&b.context()).await.unwrap();
    poison_session(&mut tx, b.id).await;
    tx.commit().await.unwrap();
    let mut conn = database.acquire_raw_for_test().await.unwrap();
    assert_eq!(current_tenant_setting(&mut conn).await, "");
    drop(conn);
    database.close().await;
    db.drop_database().await;
}

#[tokio::test]
async fn a_dropped_tenant_transaction_rolls_back() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    {
        let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
        sqlx::query("INSERT INTO demo_notes (tenant_id, author_membership_id, body) VALUES ($1, $2, 'draft')")
            .bind(a.id)
            .bind(a.membership_id)
            .execute(&mut *tx)
            .await
            .unwrap();
        // dropped here without commit
    }
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    let drafts: i64 = sqlx::query_scalar("SELECT count(*) FROM demo_notes WHERE body = 'draft'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(drafts, 0);
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn ping_reports_up_and_down() {
    let db = TestDb::create().await;
    db.app_user().ping().await.unwrap();

    // Nothing listens on port 1: the probe must fail as Unavailable, within its timeout.
    let mut config = DbConfig::new("postgres://app_user:x@127.0.0.1:1/none").unwrap();
    config.acquire_timeout = std::time::Duration::from_secs(1);
    let unreachable = Database::connect_lazy(&config);
    let started = std::time::Instant::now();
    let result = unreachable.ping().await;
    assert!(matches!(result, Err(DbError::Unavailable(_))), "{result:?}");
    assert!(started.elapsed() < std::time::Duration::from_secs(3));
    assert!(matches!(
        Database::connect(&config).await,
        Err(DbError::Unavailable(_))
    ));
    db.drop_database().await;
}
