//! Shared fixtures for the jobs integration tests (real PostgreSQL, real roles, real RLS).
//! Synthetic data only.

#![allow(dead_code)] // Each test file uses a different subset.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use db::testing::TestDb;
use jobs::{
    Backoff, BoxFuture, ExternalWriteHandler, IdempotencyKey, JobContext, JobFailure, JobHandler,
    JobOptions, ReadBack, WorkerConfig, WriteOutcome,
};
use kernel::{TenantContext, TenantId};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

pub async fn insert_tenant(db: &TestDb, label: &str) -> TenantContext {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(format!("شركة {label}"))
        .bind(format!("Company {label}"))
        .execute(db.migrator())
        .await
        .expect("insert tenant");
    TenantContext {
        tenant_id: TenantId::from_uuid(id),
    }
}

pub fn tenant_uuid(tenant: &TenantContext) -> Uuid {
    *tenant.tenant_id.as_uuid()
}

/// Fast test settings: no real waiting between retries.
pub fn fast_options() -> JobOptions {
    JobOptions {
        backoff: Backoff {
            base: Duration::from_millis(1),
            max: Duration::from_millis(1),
        },
        timeout: Duration::from_secs(5),
    }
}

pub fn worker_config() -> WorkerConfig {
    WorkerConfig {
        poll_interval: Duration::from_millis(20),
        ..WorkerConfig::new("test-worker")
    }
}

/// (status, attempts) of a claim, read as the superuser.
pub async fn claim_state(admin: &PgPool, job: Uuid) -> (String, i32) {
    sqlx::query_as("SELECT status, attempts FROM job_claims WHERE job_id = $1")
        .bind(job)
        .fetch_one(admin)
        .await
        .unwrap()
}

/// (outcome, attempts, last_error) of a job row, read as the superuser.
pub async fn job_result(admin: &PgPool, job: Uuid) -> (Option<String>, i32, Option<String>) {
    sqlx::query_as("SELECT outcome, attempts, last_error FROM jobs WHERE id = $1")
        .bind(job)
        .fetch_one(admin)
        .await
        .unwrap()
}

/// Jobs of one kind, read as the superuser (ids, oldest first).
pub async fn jobs_of_kind(admin: &PgPool, kind: &str) -> Vec<(Uuid, Value)> {
    sqlx::query_as("SELECT id, payload FROM jobs WHERE kind = $1 ORDER BY created_at, id")
        .bind(kind)
        .fetch_all(admin)
        .await
        .unwrap()
}

/// Makes a queued claim due now (instead of waiting for a cron time).
pub async fn make_due(admin: &PgPool, job: Uuid) {
    sqlx::query("UPDATE job_claims SET run_at = now() - interval '1 second' WHERE job_id = $1")
        .bind(job)
        .execute(admin)
        .await
        .unwrap();
}

/// `worker.run_once()` after making every claim that is due within 2 s due NOW. The enqueue clamps
/// `run_at` to the wall clock (`clock_timestamp()`) while `jobs_claim` compares with the claim
/// transaction's `now()`; on a loaded machine the two can be microseconds apart in the "wrong"
/// order, so a job enqueued just before would be skipped by this one call (it runs at the next
/// poll in production). Backoff delays of real retries (≥ 30 s) and cron times are not touched.
pub async fn run_due(worker: &jobs::Worker, db: &TestDb) -> usize {
    let admin = db.admin_pool().await;
    sqlx::query(
        "UPDATE job_claims SET run_at = now() - interval '1 second' \
         WHERE status = 'queued' AND run_at <= clock_timestamp() + interval '2 seconds'",
    )
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
    worker.run_once().await.unwrap()
}

/// Pretends the holder of a running claim died an hour ago.
pub async fn expire_lease(admin: &PgPool, job: Uuid) {
    sqlx::query("UPDATE job_claims SET locked_at = now() - interval '1 hour' WHERE job_id = $1")
        .bind(job)
        .execute(admin)
        .await
        .unwrap();
}

/// A handler that records each run and answers with a fixed result.
#[derive(Clone)]
pub struct Recorder {
    pub runs: Arc<AtomicU32>,
    pub result: Result<(), JobFailure>,
    pub delay: Duration,
    /// (tenant id, `app.tenant_id` seen inside `job.begin()`, payload) per run.
    pub seen: Arc<std::sync::Mutex<Vec<(Uuid, String, Value)>>>,
}

impl Recorder {
    pub fn new(result: Result<(), JobFailure>) -> Self {
        Recorder {
            runs: Arc::new(AtomicU32::new(0)),
            result,
            delay: Duration::ZERO,
            seen: Arc::default(),
        }
    }

    pub fn runs(&self) -> u32 {
        self.runs.load(Ordering::SeqCst)
    }
}

impl JobHandler for Recorder {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            self.runs.fetch_add(1, Ordering::SeqCst);
            let mut tx = job.begin().await?;
            let setting: String = sqlx::query_scalar("SELECT current_setting('app.tenant_id')")
                .fetch_one(&mut *tx)
                .await
                .map_err(db::DbError::from)?;
            tx.commit().await?;
            self.seen.lock().unwrap().push((
                *job.tenant.tenant_id.as_uuid(),
                setting,
                job.payload.clone(),
            ));
            if !self.delay.is_zero() {
                tokio::time::sleep(self.delay).await;
            }
            self.result
        })
    }
}

/// An external-write handler with fixed answers and call counters.
#[derive(Clone)]
pub struct FakeExternal {
    pub writes: Arc<AtomicU32>,
    pub read_backs: Arc<AtomicU32>,
    pub write_outcome: WriteOutcome,
    pub read_back: ReadBack,
    pub keys: Arc<std::sync::Mutex<Vec<IdempotencyKey>>>,
}

impl FakeExternal {
    pub fn new(write_outcome: WriteOutcome, read_back: ReadBack) -> Self {
        FakeExternal {
            writes: Arc::new(AtomicU32::new(0)),
            read_backs: Arc::new(AtomicU32::new(0)),
            write_outcome,
            read_back,
            keys: Arc::default(),
        }
    }

    pub fn writes(&self) -> u32 {
        self.writes.load(Ordering::SeqCst)
    }

    pub fn read_backs(&self) -> u32 {
        self.read_backs.load(Ordering::SeqCst)
    }
}

impl ExternalWriteHandler for FakeExternal {
    fn write<'a>(
        &'a self,
        _job: &'a JobContext,
        key: IdempotencyKey,
    ) -> BoxFuture<'a, WriteOutcome> {
        Box::pin(async move {
            self.writes.fetch_add(1, Ordering::SeqCst);
            self.keys.lock().unwrap().push(key);
            self.write_outcome
        })
    }

    fn read_back<'a>(
        &'a self,
        _job: &'a JobContext,
        _key: IdempotencyKey,
    ) -> BoxFuture<'a, ReadBack> {
        Box::pin(async move {
            self.read_backs.fetch_add(1, Ordering::SeqCst);
            self.read_back
        })
    }
}
