//! Job queue: enqueue trigger, jobs_claim, jobs_finish (ADR-0010, ADR-0002 A1.3 / A1.7).
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

mod common;

use common::{Tenant, insert_job, seed_tenant};
use db::testing::TestDb;
use db::{Database, DbError};
use sqlx::{Column, PgConnection, Row};
use uuid::Uuid;

const KIND: &str = "demo.echo";

fn sqlstate(error: sqlx::Error) -> String {
    DbError::from(error).sqlstate().unwrap_or_default()
}

/// One row returned by `jobs_claim`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::FromRow)]
struct Claimed {
    job_id: Uuid,
    tenant_id: Uuid,
    lease_token: Uuid,
}

async fn claim(conn: &mut PgConnection, worker: &str, kinds: &[&str], limit: i32) -> Vec<Claimed> {
    sqlx::query_as("SELECT job_id, tenant_id, lease_token FROM jobs_claim($1, $2, $3)")
        .bind(worker)
        .bind(kinds)
        .bind(limit)
        .fetch_all(conn)
        .await
        .unwrap()
}

async fn claim_now(db: &Database, worker: &str, limit: i32) -> Vec<Claimed> {
    let mut tx = db.begin_without_tenant().await.unwrap();
    let claimed = claim(&mut tx, worker, &[KIND], limit).await;
    tx.commit().await.unwrap();
    claimed
}

/// Claims due jobs and returns the lease of `job` (panics if `job` was not claimed).
async fn claim_job(db: &Database, job: Uuid) -> Uuid {
    claim_now(db, "worker-1", 100)
        .await
        .into_iter()
        .find(|claimed| claimed.job_id == job)
        .map(|claimed| claimed.lease_token)
        .expect("job claimed")
}

async fn finish(
    db: &Database,
    job: Uuid,
    lease: Uuid,
    outcome: &str,
    error: Option<&str>,
) -> Result<String, String> {
    let mut tx = db.begin_without_tenant().await.unwrap();
    let result = sqlx::query_scalar::<_, String>("SELECT jobs_finish($1, $2, $3, $4)")
        .bind(job)
        .bind(lease)
        .bind(outcome)
        .bind(error)
        .fetch_one(&mut *tx)
        .await;
    match result {
        Ok(status) => {
            tx.commit().await.unwrap();
            Ok(status)
        }
        Err(error) => Err(sqlstate(error)),
    }
}

/// (status, attempts, run_at > now()) of a claim, read as the superuser.
async fn claim_state(db: &TestDb, job: Uuid) -> (String, i32, bool) {
    let admin = db.admin_pool().await;
    let state =
        sqlx::query_as("SELECT status, attempts, run_at > now() FROM job_claims WHERE job_id = $1")
            .bind(job)
            .fetch_one(&admin)
            .await
            .unwrap();
    admin.close().await;
    state
}

/// (outcome, attempts, last_error, finished) of a job, read under its tenant's RLS.
async fn job_result(
    db: &Database,
    tenant: &Tenant,
    job: Uuid,
) -> (Option<String>, i32, Option<String>, bool) {
    let mut tx = db.begin_tenant(&tenant.context()).await.unwrap();
    let result = sqlx::query_as(
        "SELECT outcome, attempts, last_error, finished_at IS NOT NULL FROM jobs WHERE id = $1",
    )
    .bind(job)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    result
}

/// Enqueues a job the way the API does: without an id (the database generates it, security S3).
async fn enqueue(db: &Database, tenant: &Tenant, max_attempts: i32) -> Uuid {
    let mut tx = db.begin_tenant(&tenant.context()).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO jobs (tenant_id, kind, payload, max_attempts) VALUES ($1, $2, '{\"n\": 1}', $3) RETURNING id",
    )
    .bind(tenant.id)
    .bind(KIND)
    .bind(max_attempts)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// Claims and finishes (done) whatever is due now, so a test starts from an empty queue.
async fn drain(db: &Database) {
    for claimed in claim_now(db, "drain", 100).await {
        finish(db, claimed.job_id, claimed.lease_token, "done", None)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn enqueue_creates_a_claim_for_the_callers_tenant_only() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;

    let job = enqueue(db.app_user(), &a, 5).await;
    let admin = db.admin_pool().await;
    let (tenant, status, kind): (Uuid, String, String) =
        sqlx::query_as("SELECT tenant_id, status, kind FROM job_claims WHERE job_id = $1")
            .bind(job)
            .fetch_one(&admin)
            .await
            .unwrap();
    assert_eq!(
        (tenant, status.as_str(), kind.as_str()),
        (a.id, "queued", KIND)
    );

    let claims_before: i64 = sqlx::query_scalar("SELECT count(*) FROM job_claims")
        .fetch_one(&admin)
        .await
        .unwrap();
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    // A job (and so a claim) for tenant B from inside tenant A: refused by RLS before the trigger.
    sqlx::query("SAVEPOINT attempt")
        .execute(&mut *tx)
        .await
        .unwrap();
    let error = sqlx::query("INSERT INTO jobs (tenant_id, kind) VALUES ($1, $2)")
        .bind(b.id)
        .bind(KIND)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(error), "42501");
    sqlx::query("ROLLBACK TO SAVEPOINT attempt")
        .execute(&mut *tx)
        .await
        .unwrap();
    // Writing job_claims directly: no privilege at all.
    let error = sqlx::query(
        "INSERT INTO job_claims (job_id, tenant_id, kind, run_at, max_attempts) VALUES ($1, $2, $3, now(), 1)",
    )
    .bind(Uuid::now_v7())
    .bind(b.id)
    .bind(KIND)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(sqlstate(error), "42501");
    tx.rollback().await.unwrap();

    let claims_after: i64 = sqlx::query_scalar("SELECT count(*) FROM job_claims")
        .fetch_one(&admin)
        .await
        .unwrap();
    assert_eq!(claims_before, claims_after);
    admin.close().await;
    db.drop_database().await;
}

#[tokio::test]
async fn the_enqueue_trigger_itself_refuses_a_job_for_another_tenant() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    // A superuser is NOT subject to RLS, so this insert reaches the trigger: its own check
    // (defense in depth behind RLS) must refuse a job whose tenant is not the transaction tenant.
    let admin = db.admin_pool().await;
    let mut tx = admin.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(Uuid::now_v7().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let error = sqlx::query("INSERT INTO jobs (id, tenant_id, kind) VALUES ($1, $2, $3)")
        .bind(Uuid::now_v7())
        .bind(a.id)
        .bind(KIND)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    let message = error.as_database_error().map(|e| e.message().to_owned());
    assert_eq!(sqlstate(error), "42501");
    assert_eq!(
        message.as_deref(),
        Some("job tenant does not match the transaction tenant")
    );
    tx.rollback().await.unwrap();
    admin.close().await;
    db.drop_database().await;
}

#[tokio::test]
async fn jobs_claim_returns_ids_and_a_lease_only_across_tenants_and_never_twice() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await; // seeds one demo.echo job each
    let b = seed_tenant(&db, "b").await;

    let mut tx = db.app_worker().begin_without_tenant().await.unwrap();
    let row = sqlx::query("SELECT * FROM jobs_claim('worker-1', ARRAY['demo.echo'], 10)")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    let columns: Vec<&str> = row[0].columns().iter().map(|c| c.name()).collect();
    assert_eq!(columns, ["job_id", "tenant_id", "kind", "lease_token"]);
    let mut tenants: Vec<Uuid> = row.iter().map(|r| r.get("tenant_id")).collect();
    tenants.sort();
    let mut expected = vec![a.id, b.id];
    expected.sort();
    assert_eq!(tenants, expected, "the claim spans tenants");
    let leases: Vec<Uuid> = row.iter().map(|r| r.get("lease_token")).collect();
    assert_ne!(leases[0], leases[1], "every claim gets its own lease");
    tx.commit().await.unwrap();

    assert!(
        claim_now(db.app_worker(), "worker-2", 10).await.is_empty(),
        "running jobs are not claimed again"
    );
    db.drop_database().await;
}

#[tokio::test]
async fn concurrent_workers_skip_locked_claims() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    insert_job(db.migrator(), a.id, KIND, 3).await; // two queued jobs for A

    let mut first = db.app_worker().begin_without_tenant().await.unwrap();
    let mut second = db.app_worker().begin_without_tenant().await.unwrap();
    let got_first = claim(&mut first, "worker-1", &[KIND], 1).await;
    // `first` still holds its row lock; `second` must skip it instead of waiting or duplicating.
    let got_second = claim(&mut second, "worker-2", &[KIND], 5).await;
    assert_eq!(got_first.len(), 1);
    assert_eq!(got_second.len(), 1);
    assert_ne!(got_first[0].job_id, got_second[0].job_id);
    first.commit().await.unwrap();
    second.commit().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn jobs_claim_respects_kind_due_time_and_arguments() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    let later: Uuid = sqlx::query_scalar(
        "INSERT INTO jobs (tenant_id, kind, run_at) VALUES ($1, $2, now() + interval '1 hour') RETURNING id",
    )
    .bind(a.id)
    .bind(KIND)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let mut tx = db.app_worker().begin_without_tenant().await.unwrap();
    assert!(
        claim(&mut tx, "worker-1", &["other.kind"], 10)
            .await
            .is_empty()
    );
    let claimed = claim(&mut tx, "worker-1", &[KIND], 10).await;
    assert_eq!(
        claimed.len(),
        1,
        "only the due job, not the one scheduled later"
    );
    assert_ne!(claimed[0].job_id, later);

    for (call, label) in [
        (
            "SELECT * FROM jobs_claim('', ARRAY['demo.echo'], 1)",
            "empty worker id",
        ),
        (
            "SELECT * FROM jobs_claim('bad worker', ARRAY['demo.echo'], 1)",
            "worker id with space",
        ),
        (
            "SELECT * FROM jobs_claim('w', ARRAY[]::text[], 1)",
            "no kinds",
        ),
        (
            "SELECT * FROM jobs_claim('w', ARRAY['demo.echo'], 0)",
            "limit 0",
        ),
        (
            "SELECT * FROM jobs_claim('w', ARRAY['demo.echo'], 101)",
            "limit 101",
        ),
    ] {
        sqlx::query("SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
        let error = sqlx::query(call).execute(&mut *tx).await.unwrap_err();
        assert_eq!(sqlstate(error), "22023", "{label}");
        sqlx::query("ROLLBACK TO SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn a_tenant_cannot_jump_the_queue_with_an_infinite_or_past_run_at() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;
    drain(db.app_worker()).await;

    // ±infinity is refused outright (CHECK isfinite).
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    for run_at in ["-infinity", "infinity"] {
        sqlx::query("SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
        let error = sqlx::query(
            "INSERT INTO jobs (tenant_id, kind, run_at) VALUES ($1, $2, $3::timestamptz)",
        )
        .bind(a.id)
        .bind(KIND)
        .bind(run_at)
        .execute(&mut *tx)
        .await
        .unwrap_err();
        assert_eq!(sqlstate(error), "23514", "run_at = {run_at}");
        sqlx::query("ROLLBACK TO SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.rollback().await.unwrap();

    // B enqueues first with "now"; A then enqueues with a run_at far in the past.
    let b_job = enqueue(db.app_user(), &b, 1).await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    let a_job: Uuid = sqlx::query_scalar(
        "INSERT INTO jobs (tenant_id, kind, run_at) VALUES ($1, $2, '1970-01-01T00:00:00Z') RETURNING id",
    )
    .bind(a.id)
    .bind(KIND)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    // The claim row was clamped to the enqueue time, so B's earlier job is claimed first.
    let admin = db.admin_pool().await;
    let clamped: bool = sqlx::query_scalar(
        "SELECT run_at > '2000-01-01T00:00:00Z'::timestamptz FROM job_claims WHERE job_id = $1",
    )
    .bind(a_job)
    .fetch_one(&admin)
    .await
    .unwrap();
    admin.close().await;
    assert!(clamped, "a past run_at must be clamped to now()");
    let first = claim_now(db.app_worker(), "worker-1", 1).await;
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].job_id, b_job, "tenant A jumped ahead of tenant B");

    // jobs_finish refuses an infinite retry_at.
    let lease = claim_job(db.app_worker(), a_job).await;
    let mut tx = db.app_worker().begin_without_tenant().await.unwrap();
    let error = sqlx::query("SELECT jobs_finish($1, $2, 'retry', NULL, 'infinity')")
        .bind(a_job)
        .bind(lease)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(error), "22023");
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

/// Seconds between `job`'s claim run_at and `since` (superuser read).
async fn claim_run_at_after(db: &TestDb, job: Uuid, since: chrono::DateTime<chrono::Utc>) -> f64 {
    let admin = db.admin_pool().await;
    let seconds = sqlx::query_scalar(
        "SELECT extract(epoch FROM run_at - $2)::float8 FROM job_claims WHERE job_id = $1",
    )
    .bind(job)
    .bind(since)
    .fetch_one(&admin)
    .await
    .unwrap();
    admin.close().await;
    seconds
}

/// Security I6: `now()` is the TRANSACTION start. A transaction held open before the enqueue (or
/// before a retry) must not back-date the claim: the clamp uses the wall clock.
#[tokio::test]
async fn a_claim_is_clamped_to_the_wall_clock_not_to_the_transaction_start() {
    const HELD: f64 = 0.5;
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    drain(db.app_worker()).await;

    // Enqueue: the tenant opens its transaction, waits, then inserts with the default run_at = now().
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    let started: chrono::DateTime<chrono::Utc> = sqlx::query_scalar("SELECT now()")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    sqlx::query("SELECT pg_sleep($1)")
        .bind(HELD)
        .execute(&mut *tx)
        .await
        .unwrap();
    let job: Uuid = sqlx::query_scalar(
        "INSERT INTO jobs (tenant_id, kind, max_attempts) VALUES ($1, $2, 3) RETURNING id",
    )
    .bind(a.id)
    .bind(KIND)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let delay = claim_run_at_after(&db, job, started).await;
    assert!(
        delay >= HELD * 0.9,
        "enqueue: claim run_at is {delay}s after the transaction start, expected >= {HELD}s"
    );

    // Retry with a past retry_at: same rule inside the worker's transaction.
    let lease = claim_job(db.app_worker(), job).await;
    let mut tx = db.app_worker().begin_without_tenant().await.unwrap();
    let started: chrono::DateTime<chrono::Utc> = sqlx::query_scalar("SELECT now()")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    sqlx::query("SELECT pg_sleep($1)")
        .bind(HELD)
        .execute(&mut *tx)
        .await
        .unwrap();
    let status: String =
        sqlx::query_scalar("SELECT jobs_finish($1, $2, 'retry', NULL, now() - interval '1 hour')")
            .bind(job)
            .bind(lease)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(status, "queued");
    let delay = claim_run_at_after(&db, job, started).await;
    assert!(
        delay >= HELD * 0.9,
        "retry: claim run_at is {delay}s after the transaction start, expected >= {HELD}s"
    );
    db.drop_database().await;
}

#[tokio::test]
async fn the_worker_reads_the_payload_only_under_the_jobs_tenant() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;
    let job = enqueue(db.app_user(), &a, 5).await;
    let claimed = claim_now(db.app_worker(), "worker-1", 10).await;
    assert!(
        claimed
            .iter()
            .any(|c| c.job_id == job && c.tenant_id == a.id)
    );

    assert_eq!(
        read_payload(db.app_worker(), &a, job).await,
        Some(serde_json::json!({"n": 1}))
    );
    assert_eq!(
        read_payload(db.app_worker(), &b, job).await,
        None,
        "tenant B must not see tenant A's payload"
    );
    db.drop_database().await;
}

async fn read_payload(db: &Database, tenant: &Tenant, job: Uuid) -> Option<serde_json::Value> {
    let mut tx = db.begin_tenant(&tenant.context()).await.unwrap();
    let payload = sqlx::query_scalar("SELECT payload FROM jobs WHERE id = $1")
        .bind(job)
        .fetch_optional(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    payload
}

#[tokio::test]
async fn jobs_finish_done_writes_the_result_under_the_jobs_tenant() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let job = enqueue(db.app_user(), &a, 5).await;
    let lease = claim_job(db.app_worker(), job).await;

    assert_eq!(
        finish(db.app_worker(), job, lease, "done", None).await,
        Ok("done".to_owned())
    );
    assert_eq!(claim_state(&db, job).await.0, "done");
    assert_eq!(
        job_result(db.app_user(), &a, job).await,
        (Some("done".to_owned()), 1, None, true)
    );
    // Finishing again (no longer running) is refused, even with the right lease.
    assert_eq!(
        finish(db.app_worker(), job, lease, "done", None).await,
        Err("42501".to_owned())
    );
    db.drop_database().await;
}

#[tokio::test]
async fn finishing_needs_the_lease_of_the_current_claim_not_a_worker_id() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    drain(db.app_worker()).await;
    let job = enqueue(db.app_user(), &a, 5).await;
    let other = enqueue(db.app_user(), &a, 5).await;
    let claimed = claim_now(db.app_worker(), "worker-1", 10).await;
    let lease_of = |id: Uuid| {
        claimed
            .iter()
            .find(|c| c.job_id == id)
            .map(|c| c.lease_token)
            .unwrap()
    };
    let lease = lease_of(job);

    // A guessed lease, another claim's lease, an unknown job, a NULL lease: all refused.
    assert_eq!(
        finish(db.app_worker(), job, Uuid::now_v7(), "done", None).await,
        Err("42501".to_owned())
    );
    assert_eq!(
        finish(db.app_worker(), job, lease_of(other), "done", None).await,
        Err("42501".to_owned())
    );
    assert_eq!(
        finish(db.app_worker(), Uuid::now_v7(), lease, "done", None).await,
        Err("42501".to_owned())
    );
    let mut tx = db.app_worker().begin_without_tenant().await.unwrap();
    let error = sqlx::query("SELECT jobs_finish($1, NULL, 'done')")
        .bind(job)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(error), "42501");
    tx.rollback().await.unwrap();
    // The worker label is not proof of ownership: the old (worker id, text, ...) signature is gone.
    let mut tx = db.app_worker().begin_without_tenant().await.unwrap();
    let error = sqlx::query("SELECT jobs_finish($1, 'worker-1'::text, 'done')")
        .bind(job)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(error), "42883", "no jobs_finish(uuid, text, ...)");
    tx.rollback().await.unwrap();
    assert_eq!(
        claim_state(&db, job).await.0,
        "running",
        "the claim is untouched"
    );
    assert_eq!(
        finish(db.app_worker(), job, lease, "bogus", None).await,
        Err("22023".to_owned())
    );

    // A lease of an EARLIER attempt cannot finish the next attempt.
    assert_eq!(
        finish(db.app_worker(), job, lease, "retry", None).await,
        Ok("queued".to_owned())
    );
    let second_lease = claim_job(db.app_worker(), job).await;
    assert_ne!(second_lease, lease);
    assert_eq!(
        finish(db.app_worker(), job, lease, "done", None).await,
        Err("42501".to_owned())
    );
    assert_eq!(
        finish(db.app_worker(), job, second_lease, "done", None).await,
        Ok("done".to_owned())
    );
    db.drop_database().await;
}

#[tokio::test]
async fn retries_stop_at_max_attempts_and_the_default_is_no_retry() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    drain(db.app_worker()).await;

    // max_attempts = 2 (explicit opt-in): retry -> queued (later), then retry -> dead.
    let job = enqueue(db.app_user(), &a, 2).await;
    let lease = claim_job(db.app_worker(), job).await;
    let mut tx = db.app_worker().begin_without_tenant().await.unwrap();
    let status: String = sqlx::query_scalar(
        "SELECT jobs_finish($1, $2, 'retry', 'timeout', now() + interval '1 hour')",
    )
    .bind(job)
    .bind(lease)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(status, "queued");
    let (claim_status, attempts, in_future) = claim_state(&db, job).await;
    assert_eq!(
        (claim_status.as_str(), attempts, in_future),
        ("queued", 1, true)
    );
    assert!(
        claim_now(db.app_worker(), "w", 10).await.is_empty(),
        "not claimable before retry_at"
    );

    let admin = db.admin_pool().await;
    sqlx::query("UPDATE job_claims SET run_at = now() WHERE job_id = $1")
        .bind(job)
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    let lease = claim_job(db.app_worker(), job).await;
    assert_eq!(
        finish(db.app_worker(), job, lease, "retry", Some("timeout")).await,
        Ok("dead".to_owned())
    );
    assert_eq!(
        job_result(db.app_user(), &a, job).await,
        (Some("dead".to_owned()), 2, Some("timeout".to_owned()), true)
    );

    // ADR-0010: a job enqueued WITHOUT max_attempts (e.g. an external write) is never retried.
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    let default_job: Uuid =
        sqlx::query_scalar("INSERT INTO jobs (tenant_id, kind) VALUES ($1, $2) RETURNING id")
            .bind(a.id)
            .bind(KIND)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let max_attempts: i32 = sqlx::query_scalar("SELECT max_attempts FROM jobs WHERE id = $1")
        .bind(default_job)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(max_attempts, 1, "default must be 1 (no automatic retry)");
    let lease = claim_job(db.app_worker(), default_job).await;
    assert_eq!(
        finish(db.app_worker(), default_job, lease, "retry", None).await,
        Ok("dead".to_owned())
    );
    db.drop_database().await;
}

#[tokio::test]
async fn jobs_finish_restores_the_callers_tenant_setting() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;
    let job_b = enqueue(db.app_user(), &b, 5).await;
    let lease = claim_job(db.app_worker(), job_b).await;

    // The worker calls jobs_finish for B's job from inside a tenant-A transaction.
    let mut tx = db.app_worker().begin_tenant(&a.context()).await.unwrap();
    let status: String = sqlx::query_scalar("SELECT jobs_finish($1, $2, 'done')")
        .bind(job_b)
        .bind(lease)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(status, "done");
    let setting: String = sqlx::query_scalar("SELECT current_setting('app.tenant_id')")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        setting,
        a.id.to_string(),
        "app.tenant_id must be restored to tenant A"
    );
    let visible_b: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE tenant_id = $1")
        .bind(b.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(visible_b, 0);
    tx.commit().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn job_functions_are_callable_by_app_worker_only() {
    let db = TestDb::create().await;
    let mut tx = db.app_user().begin_without_tenant().await.unwrap();
    for call in [
        "SELECT * FROM jobs_claim('w', ARRAY['demo.echo'], 1)",
        "SELECT jobs_finish(gen_random_uuid(), gen_random_uuid(), 'done')",
        "SELECT jobs_enqueue_claim()",
    ] {
        sqlx::query("SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
        let error = sqlx::query(call).execute(&mut *tx).await.unwrap_err();
        assert_eq!(sqlstate(error), "42501", "app_user: {call}");
        sqlx::query("ROLLBACK TO SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.rollback().await.unwrap();
    db.drop_database().await;
}
