//! External writes (ADR-0010 M8): at most once automatically, idempotency key, OUTCOME_UNKNOWN +
//! read-back, human re-run only (T-0110).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::time::Duration;

use common::*;
use db::testing::TestDb;
use jobs::{
    ExternalStatus, IdempotencyKey, JobKind, JobsError, RECONCILE, ReadBack, Registry, Worker,
    WriteOutcome,
};
use kernel::TenantContext;
use serde_json::json;
use uuid::Uuid;

const PUSH: JobKind = JobKind::from_static("demo.external.push");

fn worker_for(db: &TestDb, fake: &FakeExternal) -> Worker {
    let mut registry = Registry::new();
    registry
        .register_external_write(PUSH, fake.clone(), Duration::from_secs(5))
        .unwrap();
    Worker::new(db.app_worker().clone(), registry, worker_config()).unwrap()
}

async fn enqueue_push(db: &TestDb, tenant: &TenantContext, action: Uuid) -> Uuid {
    let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
    let job = jobs::enqueue_external_write(&mut tx, &PUSH, &json!({"ref": "r-1"}), action)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        job.key,
        IdempotencyKey {
            action_request_id: action,
            attempt: 1
        }
    );
    job.job_id
}

async fn attempts(db: &TestDb, tenant: &TenantContext, action: Uuid) -> Vec<(u32, ExternalStatus)> {
    let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
    let list = jobs::external_write_attempts(&mut tx, action)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    list.into_iter()
        .map(|attempt| (attempt.key.attempt, attempt.status))
        .collect()
}

#[tokio::test]
async fn an_applied_write_runs_once_with_its_idempotency_key() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let action = Uuid::now_v7();
    let job = enqueue_push(&db, &tenant, action).await;
    let fake = FakeExternal::new(WriteOutcome::Applied, ReadBack::Applied);
    let worker = worker_for(&db, &fake);

    assert_eq!(run_due(&worker, &db).await, 1);
    assert_eq!(fake.writes(), 1);
    assert_eq!(
        fake.keys.lock().unwrap()[0],
        IdempotencyKey {
            action_request_id: action,
            attempt: 1
        }
    );
    assert_eq!(
        attempts(&db, &tenant, action).await,
        [(1, ExternalStatus::Succeeded)]
    );
    let admin = db.admin_pool().await;
    assert_eq!(job_result(&admin, job).await.0.as_deref(), Some("done"));

    // Same key again → refused, whoever asks.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let again = jobs::enqueue_external_write(&mut tx, &PUSH, &json!({}), action).await;
    assert!(matches!(again, Err(JobsError::DuplicateIdempotencyKey)));
    tx.rollback().await.unwrap();
    // A succeeded write cannot be re-run.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    assert!(matches!(
        jobs::rerun_external_write(&mut tx, action).await,
        Err(JobsError::RerunNotAllowed)
    ));
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn a_refused_write_is_never_retried_automatically_but_a_human_can_rerun_it() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let action = Uuid::now_v7();
    let job = enqueue_push(&db, &tenant, action).await;
    let fake = FakeExternal::new(
        WriteOutcome::NotApplied("validation refused"),
        ReadBack::NotApplied,
    );
    let worker = worker_for(&db, &fake);

    run_due(&worker, &db).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(run_due(&worker, &db).await, 0, "nothing re-queued");
    assert_eq!(fake.writes(), 1);
    assert_eq!(
        attempts(&db, &tenant, action).await,
        [(1, ExternalStatus::Failed)]
    );
    let admin = db.admin_pool().await;
    assert_eq!(
        job_result(&admin, job).await,
        (
            Some("dead".to_owned()),
            1,
            Some("validation refused".to_owned())
        )
    );

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let rerun = jobs::rerun_external_write(&mut tx, action).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(rerun.key.attempt, 2);
    assert_ne!(rerun.job_id, job);
    run_due(&worker, &db).await;
    assert_eq!(fake.writes(), 2);
    assert_eq!(
        fake.keys.lock().unwrap()[1].attempt,
        2,
        "the new attempt carries a new key"
    );

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    assert!(matches!(
        jobs::rerun_external_write(&mut tx, Uuid::now_v7()).await,
        Err(JobsError::NotFound)
    ));
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn an_unknown_outcome_is_read_back_and_never_written_again() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let action = Uuid::now_v7();
    enqueue_push(&db, &tenant, action).await;
    let fake = FakeExternal::new(WriteOutcome::Unknown("connection reset"), ReadBack::Applied);
    let worker = worker_for(&db, &fake);

    run_due(&worker, &db).await;
    assert_eq!(
        attempts(&db, &tenant, action).await,
        [(1, ExternalStatus::OutcomeUnknown)]
    );
    let admin = db.admin_pool().await;
    assert_eq!(
        jobs_of_kind(&admin, RECONCILE.as_str()).await.len(),
        1,
        "one read-back queued"
    );

    assert_eq!(run_due(&worker, &db).await, 1, "the reconcile job");
    assert_eq!(fake.read_backs(), 1);
    assert_eq!(fake.writes(), 1, "the write itself never runs again");
    assert_eq!(
        attempts(&db, &tenant, action).await,
        [(1, ExternalStatus::Succeeded)]
    );
    db.drop_database().await;
}

#[tokio::test]
async fn an_inconclusive_read_back_retries_and_then_leaves_the_decision_to_a_human() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let action = Uuid::now_v7();
    enqueue_push(&db, &tenant, action).await;
    let fake = FakeExternal::new(WriteOutcome::Unknown("timeout"), ReadBack::Unknown);
    let worker = worker_for(&db, &fake);
    run_due(&worker, &db).await;

    let admin = db.admin_pool().await;
    let (reconcile_job, _) = jobs_of_kind(&admin, RECONCILE.as_str()).await[0];
    run_due(&worker, &db).await;
    assert_eq!(
        claim_state(&admin, reconcile_job).await,
        ("queued".to_owned(), 1),
        "read-back retries"
    );
    // Exhaust the read-back attempts (10) without waiting for the backoff.
    for _ in 0..9 {
        make_due(&admin, reconcile_job).await;
        run_due(&worker, &db).await;
    }
    assert_eq!(
        claim_state(&admin, reconcile_job).await,
        ("dead".to_owned(), 10)
    );
    assert_eq!(fake.read_backs(), 10);
    assert_eq!(fake.writes(), 1);
    assert_eq!(
        attempts(&db, &tenant, action).await,
        [(1, ExternalStatus::OutcomeUnknown)]
    );

    // A human may re-run after an unknown outcome (the screen warns it may have been applied).
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    assert_eq!(
        jobs::rerun_external_write(&mut tx, action)
            .await
            .unwrap()
            .key
            .attempt,
        2
    );
    tx.commit().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn a_worker_crash_during_the_write_becomes_outcome_unknown_with_a_read_back() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let started = Uuid::now_v7();
    let not_started = Uuid::now_v7();
    let started_job = enqueue_push(&db, &tenant, started).await;
    let not_started_job = enqueue_push(&db, &tenant, not_started).await;
    let admin = db.admin_pool().await;

    // A worker claims both, marks one `running` (it began the call) and dies.
    let mut system = db.app_worker().begin_without_tenant().await.unwrap();
    let claimed: Vec<Uuid> = sqlx::query_scalar(
        "SELECT job_id FROM jobs_claim('dead-worker', ARRAY['demo.external.push'], 10)",
    )
    .fetch_all(&mut *system)
    .await
    .unwrap();
    system.commit().await.unwrap();
    assert_eq!(claimed.len(), 2);
    let mut tx = db.app_worker().begin_tenant(&tenant).await.unwrap();
    sqlx::query("UPDATE job_external_actions SET status = 'running' WHERE job_id = $1")
        .bind(started_job)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    expire_lease(&admin, started_job).await;
    expire_lease(&admin, not_started_job).await;

    let fake = FakeExternal::new(WriteOutcome::Applied, ReadBack::NotApplied);
    let worker = worker_for(&db, &fake);
    let recovered = worker.recover_stale().await.unwrap();
    assert_eq!(recovered.len(), 2);
    assert!(
        recovered.iter().all(|claim| claim.status == "dead"),
        "never re-queued"
    );
    assert_eq!(
        attempts(&db, &tenant, started).await,
        [(1, ExternalStatus::OutcomeUnknown)]
    );
    assert_eq!(
        attempts(&db, &tenant, not_started).await,
        [(1, ExternalStatus::Failed)]
    );
    let reconciles = jobs_of_kind(&admin, RECONCILE.as_str()).await;
    assert_eq!(reconciles.len(), 1);
    assert_eq!(reconciles[0].1, json!({"job_id": started_job}));

    run_due(&worker, &db).await;
    assert_eq!(fake.writes(), 0, "recovery never calls the write");
    assert_eq!(fake.read_backs(), 1);
    assert_eq!(
        attempts(&db, &tenant, started).await,
        [(1, ExternalStatus::Failed)]
    );
    db.drop_database().await;
}

#[tokio::test]
async fn the_database_refuses_a_retryable_external_job_and_backward_status_moves() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let tenant_id = tenant_uuid(&tenant);

    // A ledger row for a job that may retry → refused (23514).
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let job: Uuid = sqlx::query_scalar(
        "INSERT INTO jobs (tenant_id, kind, max_attempts) VALUES ($1, 'demo.external.push', 3) RETURNING id",
    )
    .bind(tenant_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let refused = sqlx::query(
        "INSERT INTO job_external_actions (tenant_id, action_request_id, attempt, job_id) VALUES ($1, $2, 1, $3)",
    )
    .bind(tenant_id)
    .bind(Uuid::now_v7())
    .bind(job)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(
        db::DbError::from(refused).sqlstate().as_deref(),
        Some("23514")
    );
    tx.rollback().await.unwrap();

    // Status only moves forward; the api role cannot change it at all.
    let action = Uuid::now_v7();
    let job = enqueue_push(&db, &tenant, action).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let denied = sqlx::query("UPDATE job_external_actions SET status = 'succeeded'")
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        db::DbError::from(denied).sqlstate().as_deref(),
        Some("42501")
    );
    tx.rollback().await.unwrap();
    for (from, to) in [("pending", "succeeded"), ("pending", "outcome_unknown")] {
        let mut tx = db.app_worker().begin_tenant(&tenant).await.unwrap();
        let moved = sqlx::query("UPDATE job_external_actions SET status = $2 WHERE job_id = $1")
            .bind(job)
            .bind(to)
            .execute(&mut *tx)
            .await;
        assert!(moved.is_err(), "{from} → {to}");
        tx.rollback().await.unwrap();
    }
    let mut tx = db.app_worker().begin_tenant(&tenant).await.unwrap();
    for to in ["running", "succeeded"] {
        sqlx::query("UPDATE job_external_actions SET status = $2 WHERE job_id = $1")
            .bind(job)
            .bind(to)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    let back = sqlx::query("UPDATE job_external_actions SET status = 'running' WHERE job_id = $1")
        .bind(job)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(db::DbError::from(back).sqlstate().as_deref(), Some("23514"));
    tx.rollback().await.unwrap();
    db.drop_database().await;
}
