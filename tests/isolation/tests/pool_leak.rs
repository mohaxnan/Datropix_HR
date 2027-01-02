//! I-SQL-6 pooled-connection leak, runtime half (the static half is tests/static_scan.rs).
//! Production pools (`db::Database`, session reset on release) of size 1, so every step below runs
//! on the SAME connection (asserted with pg_backend_pid).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use db::{Database, DbConfig};
use isolation_tests::fixture::World;
use isolation_tests::probe::{self, count, foreign_rows};
use isolation_tests::registry::{RUNTIME_ROLES, TENANT_TABLES};
use kernel::{TenantContext, TenantId};
use sqlx::PgConnection;
use uuid::Uuid;

fn context(tenant: Uuid) -> TenantContext {
    TenantContext {
        tenant_id: TenantId::from_uuid(tenant),
    }
}

/// A production pool of ONE connection for `role`.
async fn pool_of_one(world: &World, role: &str) -> Database {
    let mut config = DbConfig::new(world.db.url_as(role)).expect("test url");
    config.max_connections = 1;
    Database::connect(&config).await.expect("connect")
}

async fn pid(conn: &mut PgConnection) -> i32 {
    sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(conn)
        .await
        .unwrap()
}

/// No tenant on this connection: the setting is empty and every table reads as empty.
async fn assert_no_tenant(conn: &mut PgConnection, what: &str) {
    let setting: Option<String> =
        sqlx::query_scalar("SELECT current_setting('app.tenant_id', true)")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert!(
        setting.as_deref().unwrap_or("").is_empty(),
        "{what}: app.tenant_id is still {setting:?}"
    );
    for table in TENANT_TABLES {
        assert_eq!(
            count(conn, table.name).await.unwrap(),
            0,
            "{what}: {}",
            table.name
        );
    }
}

/// Only `tenant`'s rows, all of them.
async fn assert_only(world: &World, conn: &mut PgConnection, tenant: Uuid, what: &str) {
    for table in TENANT_TABLES {
        assert_eq!(
            foreign_rows(conn, table.name, tenant).await.unwrap(),
            0,
            "{what}: {}",
            table.name
        );
        assert_eq!(
            count(conn, table.name).await.unwrap(),
            world.owned_rows(table.name, tenant).await,
            "{what}: {}",
            table.name
        );
    }
}

#[tokio::test]
async fn a_pool_of_one_never_carries_a_tenant_into_the_next_borrower() {
    let world = World::create().await;
    let (a, b) = (world.a.id, world.b.id);
    for role in RUNTIME_ROLES {
        let database = pool_of_one(&world, role).await;

        let mut tx = database.begin_tenant(&context(a)).await.unwrap();
        let first = pid(&mut tx).await;
        assert_only(&world, &mut tx, a, &format!("{role} tx 1 (A)")).await;
        tx.commit().await.unwrap();

        // tx 2 on the same connection WITHOUT setting a context.
        let mut raw = database.acquire_raw_for_test().await.unwrap();
        assert_eq!(
            pid(&mut raw).await,
            first,
            "{role}: not the same connection"
        );
        assert_no_tenant(&mut raw, &format!("{role} after A committed")).await;
        drop(raw);

        let mut tx = database.begin_tenant(&context(b)).await.unwrap();
        assert_eq!(pid(&mut tx).await, first);
        assert_only(&world, &mut tx, b, &format!("{role} tx 3 (B)")).await;
        tx.rollback().await.unwrap();

        // A rolled-back A transaction leaves nothing either.
        let tx = database.begin_tenant(&context(a)).await.unwrap();
        tx.rollback().await.unwrap();
        let mut raw = database.acquire_raw_for_test().await.unwrap();
        assert_no_tenant(&mut raw, &format!("{role} after A rolled back")).await;
        drop(raw);
        database.close().await;
    }
    world.drop().await;
}

/// Defence in depth: even a forbidden session-level set_config (a bug) does not reach the next
/// borrower, because the pool runs RESET ALL on release.
#[tokio::test]
async fn a_session_level_tenant_set_by_a_bug_is_reset_before_the_next_borrower() {
    let world = World::create().await;
    for role in RUNTIME_ROLES {
        let database = pool_of_one(&world, role).await;
        let mut raw = database.acquire_raw_for_test().await.unwrap();
        let first = pid(&mut raw).await;
        sqlx::query("SELECT set_config('app.tenant_id', $1, false)")
            .bind(world.a.id.to_string())
            .execute(&mut *raw)
            .await
            .unwrap();
        assert!(
            count(&mut raw, "public.legal_entities").await.unwrap() > 0,
            "sanity: the bug works"
        );
        drop(raw);
        let mut raw = database.acquire_raw_for_test().await.unwrap();
        assert_eq!(
            pid(&mut raw).await,
            first,
            "{role}: not the same connection"
        );
        assert_no_tenant(&mut raw, &format!("{role} after a session-level set")).await;
        drop(raw);
        database.close().await;
    }
    world.drop().await;
}

/// The transaction-local setting itself ends with the transaction, with no pool reset at all.
#[tokio::test]
async fn the_tenant_setting_is_transaction_local_even_without_a_pool_reset() {
    let world = World::create().await;
    for role in RUNTIME_ROLES {
        let pool = world.db.raw_pool_as(role).await; // size 1, NO reset on release
        let mut tx = probe::begin(&pool, Some(&world.a.id.to_string())).await;
        assert!(count(&mut tx, "public.roles").await.unwrap() > 0);
        tx.commit().await.unwrap();
        let mut conn = pool.acquire().await.unwrap();
        assert_no_tenant(&mut conn, &format!("{role} raw, after commit")).await;
        drop(conn);
        pool.close().await;
    }
    world.drop().await;
}

/// The worker: one connection claims due jobs of A and B, runs the A job then the B job in tenant
/// transactions, and a job run whose context step is skipped sees nothing and cannot write.
#[tokio::test]
async fn one_worker_connection_runs_an_a_job_then_a_b_job_without_leaking_context() {
    let world = World::create().await;
    let (a, b) = (&world.a, &world.b);
    let worker = pool_of_one(&world, "app_worker").await;

    let mut system = worker.begin_without_tenant().await.unwrap();
    let first = pid(&mut system).await;
    let claims: Vec<(Uuid, Uuid, String, Uuid)> =
        sqlx::query_as("SELECT job_id, tenant_id, kind, lease_token FROM jobs_claim('qa-worker', ARRAY['demo.echo'], 50)")
            .fetch_all(&mut *system)
            .await
            .unwrap();
    system.commit().await.unwrap();
    let a_job = claims
        .iter()
        .find(|c| c.1 == a.id)
        .expect("an A job was claimed")
        .clone();
    let b_job = claims
        .iter()
        .find(|c| c.1 == b.id)
        .expect("a B job was claimed")
        .clone();

    for (job, own, other, other_job) in [(&a_job, a.id, b.id, &b_job), (&b_job, b.id, a.id, &a_job)]
    {
        let mut tx = worker.begin_tenant(&context(job.1)).await.unwrap();
        assert_eq!(pid(&mut tx).await, first, "not the same worker connection");
        let payload: Option<String> =
            sqlx::query_scalar("SELECT payload->>'marker' FROM jobs WHERE id = $1")
                .bind(job.0)
                .fetch_optional(&mut *tx)
                .await
                .unwrap();
        assert!(
            payload.is_some(),
            "the job's own payload is readable in its tenant"
        );
        let other_payload: Option<String> =
            sqlx::query_scalar("SELECT payload->>'marker' FROM jobs WHERE id = $1")
                .bind(other_job.0)
                .fetch_optional(&mut *tx)
                .await
                .unwrap();
        assert!(
            other_payload.is_none(),
            "a job read another tenant's payload ({other})"
        );
        assert_only(&world, &mut tx, own, "worker job").await;
        tx.commit().await.unwrap();

        let mut system = worker.begin_without_tenant().await.unwrap();
        let finished: String = sqlx::query_scalar("SELECT jobs_finish($1, $2, 'done', NULL, NULL)")
            .bind(job.0)
            .bind(job.3)
            .fetch_one(&mut *system)
            .await
            .unwrap();
        assert!(!finished.is_empty());
        system.commit().await.unwrap();
    }

    // A job whose context step is skipped (a test double for a broken runner).
    let mut system = worker.begin_without_tenant().await.unwrap();
    assert_no_tenant(&mut system, "worker without context").await;
    system.rollback().await.unwrap();
    for table in TENANT_TABLES {
        let mut system = worker.begin_without_tenant().await.unwrap();
        let user = world.fresh_user().await;
        let written = world
            .insert(&mut system, table, a.id, user, a.owner_membership, a)
            .await;
        system.rollback().await.ok();
        // The code, not only an error: NOT NULL or a foreign key would refuse some of these rows even without a policy, and RLS is
        // checked before them.
        let error = written.expect_err(&format!("worker without context wrote {}", table.name));
        assert_eq!(probe::failure(&error).code, "42501", "{}", table.name);
    }
    worker.close().await;
    world.drop().await;
}
