//! Crash and kill recovery, adopted from claude-qa's review probes for T-0110 (PR #249, record PR
//! #252): a REAL worker kill (its runtime is shut down, so every task and connection dies, like
//! SIGKILL), a panicking handler, and retry/backoff limits. qa3 (schedule chain after a kill) and
//! qa4 (panic stops the heartbeat) were the failing probes behind findings M1 and M2.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use chrono::Utc;
use common::*;
use db::testing::TestDb;
use db::{Database, DbConfig};
use jobs::{
    Backoff, BoxFuture, CronSchedule, ExternalWriteHandler, IdempotencyKey, JobContext, JobFailure,
    JobHandler, JobKind, JobOptions, JobsError, NewJob, ReadBack, Registry, Retry, ScheduleName,
    ScheduleSpec, Worker, WorkerConfig, WriteOutcome,
};
use serde_json::json;
use uuid::Uuid;

const PUSH: JobKind = JobKind::from_static("qa.external.push");
const SLOW: JobKind = JobKind::from_static("qa.slow");

#[derive(Clone)]
struct SlowExternal {
    writes: Arc<AtomicU32>,
    read_backs: Arc<AtomicU32>,
    delay: Duration,
}

impl ExternalWriteHandler for SlowExternal {
    fn write<'a>(
        &'a self,
        _job: &'a JobContext,
        _key: IdempotencyKey,
    ) -> BoxFuture<'a, WriteOutcome> {
        Box::pin(async move {
            self.writes.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(self.delay).await;
            WriteOutcome::Applied
        })
    }
    fn read_back<'a>(
        &'a self,
        _job: &'a JobContext,
        _key: IdempotencyKey,
    ) -> BoxFuture<'a, ReadBack> {
        Box::pin(async move {
            self.read_backs.fetch_add(1, Ordering::SeqCst);
            ReadBack::Applied
        })
    }
}

#[derive(Clone)]
struct SlowJob {
    runs: Arc<AtomicU32>,
    delay: Duration,
    panic: bool,
}

impl JobHandler for SlowJob {
    fn run<'a>(&'a self, _job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            self.runs.fetch_add(1, Ordering::SeqCst);
            if self.panic {
                panic!("qa: handler bug");
            }
            tokio::time::sleep(self.delay).await;
            Ok(())
        })
    }
}

fn slow_job(delay: Duration) -> SlowJob {
    SlowJob {
        runs: Arc::default(),
        delay,
        panic: false,
    }
}

/// Starts a worker on its OWN runtime; shutting that runtime down = killing the process.
fn spawn_killable(
    db: &TestDb,
    registry: Registry,
    config: WorkerConfig,
) -> tokio::runtime::Runtime {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let url = db.url_as("app_worker");
    rt.spawn(async move {
        let database = Database::connect(&DbConfig::new(url).unwrap())
            .await
            .unwrap();
        let worker = Worker::new(database, registry, config).unwrap();
        worker.run(std::future::pending()).await;
    });
    rt
}

async fn wait_until(what: &str, mut check: impl FnMut() -> bool) {
    for _ in 0..500 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for: {what}");
}

async fn ledger_status(admin: &sqlx::PgPool, job: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM job_external_actions WHERE job_id = $1")
        .bind(job)
        .fetch_one(admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn qa1_killed_worker_mid_external_write_never_writes_twice() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let action = Uuid::now_v7();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let job = jobs::enqueue_external_write(&mut tx, &PUSH, &json!({"ref": "r-1"}), action)
        .await
        .unwrap()
        .job_id;
    tx.commit().await.unwrap();
    let admin = db.admin_pool().await;

    let handler = SlowExternal {
        writes: Arc::default(),
        read_backs: Arc::default(),
        delay: Duration::from_secs(60),
    };
    let mut registry = Registry::new();
    registry
        .register_external_write(PUSH, handler.clone(), Duration::from_secs(120))
        .unwrap();
    let rt = spawn_killable(&db, registry, worker_config());
    let writes = handler.writes.clone();
    wait_until("write started", || writes.load(Ordering::SeqCst) == 1).await;
    rt.shutdown_background(); // kill -9
    tokio::time::sleep(Duration::from_millis(500)).await;

    assert_eq!(
        ledger_status(&admin, job).await,
        "running",
        "ledger committed before the call"
    );
    assert_eq!(claim_state(&admin, job).await.0, "running");
    expire_lease(&admin, job).await;

    let mut registry = Registry::new();
    registry
        .register_external_write(PUSH, handler.clone(), Duration::from_secs(5))
        .unwrap();
    let survivor = Worker::new(db.app_worker().clone(), registry, worker_config()).unwrap();
    let recovered = survivor.recover_stale().await.unwrap();
    assert_eq!(recovered.len(), 1);
    assert_eq!(
        recovered[0].status, "dead",
        "an external write is never re-queued"
    );
    assert_eq!(ledger_status(&admin, job).await, "outcome_unknown");
    for _ in 0..3 {
        run_due(&survivor, &db).await;
    }
    assert_eq!(
        handler.writes.load(Ordering::SeqCst),
        1,
        "written once in total"
    );
    assert_eq!(handler.read_backs.load(Ordering::SeqCst), 1);
    assert_eq!(ledger_status(&admin, job).await, "succeeded");

    // Only a human re-run creates attempt 2; a re-run of a succeeded action is refused.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    assert!(matches!(
        jobs::rerun_external_write(&mut tx, action).await,
        Err(JobsError::RerunNotAllowed)
    ));
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn qa2_killed_worker_mid_internal_job_is_requeued_and_finished_by_another() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let job = jobs::enqueue(&mut tx, NewJob::new(SLOW, json!({})).retry(Retry::UpTo(2)))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let admin = db.admin_pool().await;

    let slow = slow_job(Duration::from_secs(60));
    let mut registry = Registry::new();
    registry
        .register_job(SLOW, slow.clone(), fast_options())
        .unwrap();
    let rt = spawn_killable(&db, registry, worker_config());
    let runs = slow.runs.clone();
    wait_until("job started", || runs.load(Ordering::SeqCst) == 1).await;
    rt.shutdown_background();
    tokio::time::sleep(Duration::from_millis(500)).await;
    expire_lease(&admin, job).await;

    let fast = slow_job(Duration::ZERO);
    let mut registry = Registry::new();
    registry
        .register_job(SLOW, fast.clone(), fast_options())
        .unwrap();
    let survivor = Worker::new(db.app_worker().clone(), registry, worker_config()).unwrap();
    let recovered = survivor.recover_stale().await.unwrap();
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].status, "queued");
    run_due(&survivor, &db).await;
    assert_eq!(fast.runs.load(Ordering::SeqCst), 1);
    assert_eq!(claim_state(&admin, job).await, ("done".to_owned(), 2));
    db.drop_database().await;
}

/// M1 regression: a scheduled occurrence (default Retry::Never) that dies with its worker is
/// dead-lettered by jobs_recover_stale, which enqueues `jobs.schedule.advance` -> the chain goes on.
#[tokio::test]
async fn qa3_killed_worker_mid_scheduled_job_keeps_the_schedule_alive() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let admin = db.admin_pool().await;
    let spec = ScheduleSpec {
        name: ScheduleName::from_static("qa.nightly"),
        kind: SLOW,
        payload: json!({}),
        cron: CronSchedule::saudi("0 2 * * *").unwrap(),
        retry: Retry::Never,
    };
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    jobs::upsert_schedule(&mut tx, &spec, Utc::now())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let first = jobs_of_kind(&admin, SLOW.as_str()).await[0].0;
    make_due(&admin, first).await;

    let slow = slow_job(Duration::from_secs(60));
    let mut registry = Registry::new();
    registry
        .register_job(SLOW, slow.clone(), fast_options())
        .unwrap();
    let rt = spawn_killable(&db, registry, worker_config());
    let runs = slow.runs.clone();
    wait_until("scheduled job started", || runs.load(Ordering::SeqCst) == 1).await;
    rt.shutdown_background();
    tokio::time::sleep(Duration::from_millis(500)).await;
    expire_lease(&admin, first).await;

    let mut registry = Registry::new();
    registry
        .register_job(SLOW, slow_job(Duration::ZERO), fast_options())
        .unwrap();
    let survivor = Worker::new(db.app_worker().clone(), registry, worker_config()).unwrap();
    let recovered = survivor.recover_stale().await.unwrap();
    assert_eq!(recovered[0].status, "dead");
    run_due(&survivor, &db).await;
    let queued: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM job_claims WHERE kind = 'qa.slow' AND status = 'queued'",
    )
    .fetch_one(&admin)
    .await
    .unwrap();
    assert_eq!(
        queued, 1,
        "the schedule must still have its next occurrence queued"
    );
    db.drop_database().await;
}

/// M2 regression: the heartbeat task is aborted on drop, so a panicking handler stops renewing its
/// lease and the claim becomes recoverable.
#[tokio::test]
async fn qa4_a_panicking_handler_does_not_keep_its_lease_alive() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let job = jobs::enqueue(&mut tx, NewJob::new(SLOW, json!({})))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let admin = db.admin_pool().await;

    let panicky = SlowJob {
        runs: Arc::default(),
        delay: Duration::ZERO,
        panic: true,
    };
    let mut registry = Registry::new();
    registry
        .register_job(SLOW, panicky.clone(), fast_options())
        .unwrap();
    let config = WorkerConfig {
        lease_stale_after: Duration::from_secs(60),
        heartbeat_every: Duration::from_millis(200),
        ..worker_config()
    };
    let worker = Worker::new(db.app_worker().clone(), registry, config).unwrap();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let running = tokio::spawn(worker.run(async move {
        let _ = stop_rx.await;
    }));
    let runs = panicky.runs.clone();
    wait_until("handler ran", || runs.load(Ordering::SeqCst) == 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    expire_lease(&admin, job).await; // as if the lease were 1 h old
    tokio::time::sleep(Duration::from_millis(600)).await;

    let probe = Worker::new(db.app_worker().clone(), Registry::new(), worker_config()).unwrap();
    let recovered = probe.recover_stale().await.unwrap();
    let _ = stop_tx.send(());
    let _ = running.await;
    assert_eq!(
        recovered.len(),
        1,
        "the claim of a panicked job must become recoverable"
    );
    db.drop_database().await;
}

#[tokio::test]
async fn qa5_retry_and_backoff_boundaries() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let admin = db.admin_pool().await;

    // Retry::UpTo outside 2..=25 is refused before anything is written.
    for bad in [0_u8, 1, 26] {
        let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
        let result = jobs::enqueue(
            &mut tx,
            NewJob::new(SLOW, json!({})).retry(Retry::UpTo(bad)),
        )
        .await;
        assert!(
            matches!(result, Err(JobsError::InvalidRetry)),
            "UpTo({bad})"
        );
        tx.rollback().await.unwrap();
    }

    #[derive(Clone)]
    struct AlwaysRetry(Arc<AtomicU32>);
    impl JobHandler for AlwaysRetry {
        fn run<'a>(&'a self, _job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
            Box::pin(async move {
                self.0.fetch_add(1, Ordering::SeqCst);
                Err(JobFailure::retry("busy"))
            })
        }
    }

    // Never: a retryable failure dead-letters after exactly one run.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let once = jobs::enqueue(&mut tx, NewJob::new(SLOW, json!({})))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let counter = Arc::new(AtomicU32::new(0));
    let mut registry = Registry::new();
    registry
        .register_job(SLOW, AlwaysRetry(counter.clone()), fast_options())
        .unwrap();
    let fast = Worker::new(db.app_worker().clone(), registry, worker_config()).unwrap();
    run_due(&fast, &db).await;
    assert_eq!(claim_state(&admin, once).await, ("dead".to_owned(), 1));

    // UpTo(25): exactly 25 runs, then dead, then never claimed again.
    counter.store(0, Ordering::SeqCst);
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let max = jobs::enqueue(&mut tx, NewJob::new(SLOW, json!({})).retry(Retry::UpTo(25)))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for _ in 0..30 {
        tokio::time::sleep(Duration::from_millis(5)).await;
        run_due(&fast, &db).await;
    }
    assert_eq!(counter.load(Ordering::SeqCst), 25);
    assert_eq!(claim_state(&admin, max).await, ("dead".to_owned(), 25));

    // Real backoff: base 30 s, jitter 0-20 % -> next run in [24 s, 30 s]; attempt 2 -> [48 s, 60 s].
    let mut registry = Registry::new();
    registry
        .register_job(
            SLOW,
            AlwaysRetry(Arc::default()),
            JobOptions {
                backoff: Backoff::default(),
                timeout: Duration::from_secs(5),
            },
        )
        .unwrap();
    let real = Worker::new(db.app_worker().clone(), registry, worker_config()).unwrap();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let backed = jobs::enqueue(&mut tx, NewJob::new(SLOW, json!({})).retry(Retry::UpTo(3)))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // Lower bounds leave room for the time between rescheduling and the now() of the measurement.
    for (attempt, low, high) in [(1, 22.0, 30.5), (2, 46.0, 60.5)] {
        run_due(&real, &db).await;
        let wait: f64 = sqlx::query_scalar(
            "SELECT extract(epoch FROM run_at - now())::float8 FROM job_claims WHERE job_id = $1",
        )
        .bind(backed)
        .fetch_one(&admin)
        .await
        .unwrap();
        assert!(
            (low..=high).contains(&wait),
            "attempt {attempt}: backoff {wait} s"
        );
        make_due(&admin, backed).await;
    }
    run_due(&real, &db).await;
    assert_eq!(claim_state(&admin, backed).await, ("dead".to_owned(), 3));
    db.drop_database().await;
}
