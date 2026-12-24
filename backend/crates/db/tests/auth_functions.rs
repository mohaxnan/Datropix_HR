//! auth_find_user / auth_list_memberships / auth_resolve_session (ADR-0002 A1.3, A1.4, A1.6 e, A1.7).
//! Changed by T-0091 (migration 0012): auth_list_memberships gains `mfa_required`; auth_resolve_session
//! applies the idle timeout and the MFA rule (more in tests/identity_doors.rs); auth_find_user no
//! longer returns a password hash (superseded by ADR-0017, dropped by a follow-up).
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

mod common;

use chrono::{Duration, Utc};
use common::{insert_membership, insert_tenant, insert_user, owner_tx, seed_tenant};
use db::DbError;
use db::testing::TestDb;
use sqlx::{Column, PgPool, Row};
use uuid::Uuid;

fn sqlstate(error: sqlx::Error) -> String {
    DbError::from(error).sqlstate().unwrap_or_default()
}

fn column_names(row: &sqlx::postgres::PgRow) -> Vec<String> {
    row.columns().iter().map(|c| c.name().to_owned()).collect()
}

async fn insert_session(
    pool: &PgPool,
    user: Uuid,
    tenant: Uuid,
    hash: [u8; 32],
    expires_in: Duration,
    revoked: bool,
) {
    let now = Utc::now();
    sqlx::query(
        "INSERT INTO sessions (id, token_hash, user_id, tenant_id, created_at, expires_at, revoked_at, mfa_verified)
         VALUES ($1, $2, $3, $4, $5, $6, $7, true)",
    )
    .bind(Uuid::now_v7())
    .bind(hash.as_slice())
    .bind(user)
    .bind(tenant)
    .bind(now - Duration::hours(2))
    .bind(now + expires_in)
    .bind(revoked.then_some(now))
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn auth_find_user_returns_only_identity_columns_for_the_normalized_email() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_without_tenant().await.unwrap();

    let row = sqlx::query("SELECT * FROM auth_find_user($1)")
        .bind("  USER-A@Example.TEST ")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        column_names(&row),
        ["user_id", "password_hash", "mfa_enabled", "status"]
    );
    assert_eq!(row.get::<Uuid, _>("user_id"), a.user_id);
    assert_eq!(row.get::<String, _>("status"), "active");
    // ADR-0017 D7: no password hash leaves the database any more.
    assert_eq!(row.get::<Option<String>, _>("password_hash"), None);

    let unknown = sqlx::query("SELECT * FROM auth_find_user($1)")
        .bind("nobody@example.test")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert!(unknown.is_empty());
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn auth_list_memberships_spans_tenants_but_only_active_ones() {
    let db = TestDb::create().await;
    let pool = db.migrator();
    let user = insert_user(pool, "consultant@example.test").await;
    let tenant_a = insert_tenant(pool, "a").await;
    let tenant_b = insert_tenant(pool, "b").await;
    let suspended_tenant = insert_tenant(pool, "c").await;
    let tenant_with_suspended_membership = insert_tenant(pool, "d").await;
    insert_membership(pool, tenant_a, user, &["hr.viewer", "hr.admin"]).await;
    insert_membership(pool, tenant_b, user, &[]).await;
    insert_membership(pool, suspended_tenant, user, &["hr.admin"]).await;
    let suspended = insert_membership(pool, tenant_with_suspended_membership, user, &[]).await;
    sqlx::query("UPDATE tenants SET status = 'suspended' WHERE id = $1")
        .bind(suspended_tenant)
        .execute(pool)
        .await
        .unwrap();
    let mut owner = owner_tx(pool, tenant_with_suspended_membership).await;
    sqlx::query("UPDATE user_memberships SET status = 'suspended' WHERE id = $1")
        .bind(suspended)
        .execute(&mut *owner)
        .await
        .unwrap();
    owner.commit().await.unwrap();

    // Called from inside an unrelated tenant transaction: the definer still sees every tenant of
    // this user, and only that user's memberships.
    let other = seed_tenant(&db, "other").await;
    let mut tx = db.app_user().begin_tenant(&other.context()).await.unwrap();
    let rows = sqlx::query("SELECT * FROM auth_list_memberships($1)")
        .bind(user)
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        column_names(&rows[0]),
        [
            "tenant_id",
            "tenant_name_ar",
            "tenant_name_en",
            "role_codes",
            "mfa_required"
        ]
    );
    let listed: Vec<(Uuid, String, Vec<String>, bool)> = rows
        .iter()
        .map(|r| {
            (
                r.get("tenant_id"),
                r.get("tenant_name_en"),
                r.get("role_codes"),
                r.get("mfa_required"),
            )
        })
        .collect();
    assert_eq!(
        listed,
        vec![
            (
                tenant_a,
                "Company a".to_owned(),
                vec!["hr.admin".to_owned(), "hr.viewer".to_owned()],
                false
            ),
            (tenant_b, "Company b".to_owned(), vec![], false),
        ]
    );
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn auth_resolve_session_returns_user_tenant_expiry_only_for_a_live_session() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let pool = db.migrator();
    let live = [1u8; 32];
    let expired = [2u8; 32];
    let revoked = [3u8; 32];
    insert_session(pool, a.user_id, a.id, live, Duration::hours(1), false).await;
    insert_session(pool, a.user_id, a.id, expired, Duration::minutes(-1), false).await;
    insert_session(pool, a.user_id, a.id, revoked, Duration::hours(1), true).await;

    let mut tx = db.app_user().begin_without_tenant().await.unwrap();
    let resolve = "SELECT * FROM auth_resolve_session($1)";
    let row = sqlx::query(resolve)
        .bind(live.as_slice())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        column_names(&row),
        ["user_id", "tenant_id", "expires_at", "client_kind"]
    );
    // T-0245: a row written without a kind (a session from before 0075) reads as WEB.
    assert_eq!(row.get::<String, _>("client_kind"), "WEB");
    assert_eq!(row.get::<Uuid, _>("user_id"), a.user_id);
    assert_eq!(row.get::<Uuid, _>("tenant_id"), a.id);

    for (label, hash) in [
        ("expired", expired),
        ("revoked", revoked),
        ("unknown", [9u8; 32]),
    ] {
        let rows = sqlx::query(resolve)
            .bind(hash.as_slice())
            .fetch_all(&mut *tx)
            .await
            .unwrap();
        assert!(rows.is_empty(), "{label} session must resolve to nothing");
    }
    tx.rollback().await.unwrap();

    // A disabled user resolves to nothing, even with a live session.
    sqlx::query("UPDATE users SET status = 'disabled' WHERE id = $1")
        .bind(a.user_id)
        .execute(pool)
        .await
        .unwrap();
    let mut tx = db.app_user().begin_without_tenant().await.unwrap();
    let rows = sqlx::query(resolve)
        .bind(live.as_slice())
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert!(rows.is_empty(), "disabled user must resolve to nothing");
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn a_session_can_only_be_bound_to_a_tenant_the_user_belongs_to() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;
    let error = sqlx::query(
        "INSERT INTO sessions (id, token_hash, user_id, tenant_id, expires_at)
         VALUES ($1, $2, $3, $4, now() + interval '1 hour')",
    )
    .bind(Uuid::now_v7())
    .bind([4u8; 32].as_slice())
    .bind(a.user_id)
    .bind(b.id)
    .execute(db.migrator())
    .await
    .unwrap_err();
    assert_eq!(sqlstate(error), "23503");
    db.drop_database().await;
}

#[tokio::test]
async fn auth_functions_are_callable_by_app_user_only() {
    let db = TestDb::create().await;
    let mut tx = db.app_worker().begin_without_tenant().await.unwrap();
    for call in [
        "SELECT * FROM auth_find_user('x@example.test')",
        "SELECT * FROM auth_list_memberships(gen_random_uuid())",
        "SELECT * FROM auth_resolve_session('\\x00')",
    ] {
        sqlx::query("SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
        let error = sqlx::query(call).execute(&mut *tx).await.unwrap_err();
        assert_eq!(sqlstate(error), "42501", "app_worker: {call}");
        sqlx::query("ROLLBACK TO SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.rollback().await.unwrap();
    db.drop_database().await;
}
