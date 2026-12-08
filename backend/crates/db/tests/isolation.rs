//! Tenant isolation on every tenant-owned table, through the real runtime roles
//! (ADR-0002 A1.6 c, d, f · CONSTRAINTS rule 7).
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

mod common;

use common::{TENANT_TABLES, Tenant, owner_tx, seed_tenant};
use db::testing::TestDb;
use db::{Database, DbError, roles};
use kernel::{RequestContext, RequestId};
use sqlx::PgConnection;
use uuid::Uuid;

const RLS_VIOLATION: &str = "42501";
const FK_VIOLATION: &str = "23503";

async fn count_rows(conn: &mut PgConnection, table: &str) -> (i64, i64) {
    // Table names come from the constant list above, never from input.
    let sql = format!(
        "SELECT count(*), count(*) FILTER (WHERE tenant_id IS DISTINCT FROM NULLIF(current_setting('app.tenant_id', true), '')::uuid) FROM {table}"
    );
    sqlx::query_as::<_, (i64, i64)>(sqlx::AssertSqlSafe(sql))
        .fetch_one(conn)
        .await
        .unwrap()
}

fn sqlstate(error: sqlx::Error) -> String {
    DbError::from(error).sqlstate().unwrap_or_default()
}

async fn assert_sees_only_own_rows(db: &Database, tenant: &Tenant) {
    let mut tx = db.begin_tenant(&tenant.context()).await.unwrap();
    for table in TENANT_TABLES.map(|t| t.name) {
        let (total, foreign) = count_rows(&mut tx, table).await;
        assert!(total >= 1, "{table}: tenant must see its own seeded rows");
        assert_eq!(foreign, 0, "{table}: tenant saw another tenant's rows");
    }
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn each_tenant_reads_only_its_own_rows_in_every_tenant_table() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;

    for role_db in [db.app_user(), db.app_worker()] {
        assert_sees_only_own_rows(role_db, &a).await;
        assert_sees_only_own_rows(role_db, &b).await;
    }

    // Exact counts for A: 1 membership, 1 role, 1 note, 1 job.
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    for table in TENANT_TABLES.map(|t| t.name) {
        assert_eq!(count_rows(&mut tx, table).await, (1, 0), "{table}");
    }
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

/// Runs `sql` inside a savepoint and returns its outcome; the transaction stays usable.
async fn attempt(
    tx: &mut PgConnection,
    sql: String,
    binds: (Uuid, Uuid, Uuid, Uuid),
) -> Result<u64, String> {
    sqlx::query("SAVEPOINT attempt")
        .execute(&mut *tx)
        .await
        .unwrap();
    // Audited: `sql` is built from the constant TENANT_TABLES fixtures, never from input.
    let result = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(binds.0)
        .bind(binds.1)
        .bind(binds.2)
        .bind(binds.3)
        .execute(&mut *tx)
        .await;
    sqlx::query("ROLLBACK TO SAVEPOINT attempt")
        .execute(&mut *tx)
        .await
        .unwrap();
    result.map(|done| done.rows_affected()).map_err(sqlstate)
}

async fn has_privilege(tx: &mut PgConnection, check: &str, table: &str) -> bool {
    // Audited: `check` is one of the two constant expressions used below.
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT {check}")))
        .bind(table)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

/// Inside tenant A, through `role_db`, attack every table in TENANT_TABLES: insert a row for B,
/// update / delete B's rows, move an own row to B. Driven by TENANT_TABLES, which the catalog test
/// keeps equal to the real set of tenant tables, so every new tenant table is covered automatically.
async fn assert_cannot_write_into_another_tenant(role_db: &Database, a: &Tenant, b: &Tenant) {
    let mut tx = role_db.begin_tenant(&a.context()).await.unwrap();
    let binds = (Uuid::now_v7(), b.id, b.user_id, b.membership_id);
    for table in TENANT_TABLES {
        let name = table.name;
        let insert = attempt(&mut tx, table.insert.to_owned(), binds).await;
        assert_eq!(
            insert,
            Err(RLS_VIOLATION.to_owned()),
            "{name}: insert for tenant B must be refused"
        );

        // Without the privilege the statement must be refused (42501); with it, RLS must hide B.
        let can_update = has_privilege(
            &mut tx,
            "has_column_privilege(current_user, $1::regclass, 'tenant_id', 'UPDATE')",
            name,
        )
        .await;
        let update = attempt(
            &mut tx,
            format!("UPDATE {name} SET tenant_id = tenant_id WHERE tenant_id = $2"),
            binds,
        )
        .await;
        let can_delete = has_privilege(
            &mut tx,
            "has_table_privilege(current_user, $1::regclass, 'DELETE')",
            name,
        )
        .await;
        let delete = attempt(
            &mut tx,
            format!("DELETE FROM {name} WHERE tenant_id = $2"),
            binds,
        )
        .await;
        for (verb, allowed, outcome) in [
            ("UPDATE", can_update, update),
            ("DELETE", can_delete, delete),
        ] {
            let expected = if allowed {
                Ok(0)
            } else {
                Err(RLS_VIOLATION.to_owned())
            };
            assert_eq!(outcome, expected, "{name}: {verb} must not reach tenant B");
        }

        // Moving an own row to tenant B fails WITH CHECK (or for lack of the privilege).
        let moving = attempt(&mut tx, format!("UPDATE {name} SET tenant_id = $2"), binds).await;
        assert_eq!(
            moving,
            Err(RLS_VIOLATION.to_owned()),
            "{name}: row moved to tenant B"
        );
    }
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn a_tenant_cannot_insert_update_delete_or_move_rows_of_another_tenant() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;

    for role_db in [db.app_user(), db.app_worker()] {
        assert_cannot_write_into_another_tenant(role_db, &a, &b).await;
        assert_cannot_write_into_another_tenant(role_db, &b, &a).await;
    }

    // Both tenants' data is intact: exactly the seeded row in every table.
    for tenant in [&a, &b] {
        let mut tx = db.app_user().begin_tenant(&tenant.context()).await.unwrap();
        for table in TENANT_TABLES {
            assert_eq!(
                count_rows(&mut tx, table.name).await,
                (1, 0),
                "{}",
                table.name
            );
        }
        tx.rollback().await.unwrap();
    }
    db.drop_database().await;
}

#[tokio::test]
async fn without_tenant_context_the_db_layer_refuses_and_sql_sees_zero_rows() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    seed_tenant(&db, "b").await;

    // 1. The db layer refuses a request without a tenant, before touching the database.
    let anonymous = RequestContext::anonymous(RequestId::generate());
    let result = db.app_user().begin_for_request(&anonymous).await;
    assert!(matches!(result, Err(DbError::MissingTenantContext)));

    // A request WITH a tenant works.
    let mut with_tenant = RequestContext::anonymous(RequestId::generate());
    with_tenant.tenant = Some(a.context());
    let tx = db.app_user().begin_for_request(&with_tenant).await.unwrap();
    assert_eq!(tx.tenant(), a.context());
    tx.rollback().await.unwrap();

    // 2. Raw connections that never set app.tenant_id (missing GUC) and that set it to ''
    //    (what a pooled connection reads back after an earlier transaction) see zero rows.
    for role in [roles::USER, roles::WORKER] {
        let pool = db.raw_pool_as(role).await;
        let mut conn = pool.acquire().await.unwrap();
        for table in TENANT_TABLES.map(|t| t.name) {
            let sql = format!("SELECT count(*) FROM {table}");
            let missing: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql.clone()))
                .fetch_one(&mut *conn)
                .await
                .unwrap();
            assert_eq!(
                missing, 0,
                "{role} {table}: rows visible with no app.tenant_id"
            );
        }
        let mut tx = sqlx::Connection::begin(&mut *conn).await.unwrap();
        sqlx::query("SELECT set_config('app.tenant_id', '', true)")
            .execute(&mut *tx)
            .await
            .unwrap();
        for table in TENANT_TABLES.map(|t| t.name) {
            let sql = format!("SELECT count(*) FROM {table}");
            let empty: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert_eq!(
                empty, 0,
                "{role} {table}: rows visible with app.tenant_id = ''"
            );
        }
        // Writing without a tenant fails closed too.
        let error = sqlx::query("INSERT INTO demo_notes (id, tenant_id, author_membership_id, body) VALUES ($1, $2, $3, 'x')")
            .bind(Uuid::now_v7())
            .bind(a.id)
            .bind(a.membership_id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert_eq!(sqlstate(error), RLS_VIOLATION);
        tx.rollback().await.unwrap();
        drop(conn);
        pool.close().await;
    }

    // 3. A SystemTx (no tenant) sees zero tenant rows as well.
    let mut tx = db.app_user().begin_without_tenant().await.unwrap();
    for table in TENANT_TABLES.map(|t| t.name) {
        let sql = format!("SELECT count(*) FROM {table}");
        let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(count, 0, "{table}: SystemTx must see no tenant rows");
    }
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn composite_foreign_keys_reject_cross_tenant_references() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;

    // Through the runtime role, inside tenant A, pointing at tenant B's membership.
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    let cases: [(&str, &str); 2] = [
        (
            "demo_notes.author_membership_id",
            "INSERT INTO demo_notes (id, tenant_id, author_membership_id, body) VALUES ($1, $2, $3, 'x')",
        ),
        (
            "membership_roles.membership_id",
            "INSERT INTO membership_roles (id, tenant_id, membership_id, role_code) VALUES ($1, $2, $3, 'hr.viewer')",
        ),
    ];
    for (reference, sql) in cases {
        sqlx::query("SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
        let error = sqlx::query(sql)
            .bind(Uuid::now_v7())
            .bind(a.id)
            .bind(b.membership_id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert_eq!(sqlstate(error), FK_VIOLATION, "{reference}");
        sqlx::query("ROLLBACK TO SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.rollback().await.unwrap();

    // Even the table OWNER (FK checks bypass RLS) cannot build the cross-tenant link:
    // it is the composite key, not RLS, that stops it.
    let mut tx = owner_tx(db.migrator(), a.id).await;
    let error = sqlx::query(
        "INSERT INTO demo_notes (id, tenant_id, author_membership_id, body) VALUES ($1, $2, $3, 'x')",
    )
    .bind(Uuid::now_v7())
    .bind(a.id)
    .bind(b.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(sqlstate(error), FK_VIOLATION);
    tx.rollback().await.unwrap();

    // The same-tenant reference is accepted.
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    sqlx::query("INSERT INTO demo_notes (id, tenant_id, author_membership_id, body) VALUES ($1, $2, $3, 'ok')")
        .bind(Uuid::now_v7())
        .bind(a.id)
        .bind(a.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    db.drop_database().await;
}
