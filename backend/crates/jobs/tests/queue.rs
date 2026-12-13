//! Internal jobs, schedules, outbox, recovery and shutdown on a real PostgreSQL (T-0110).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use chrono::{Duration as ChronoDuration, Utc};
use common::*;
use db::testing::TestDb;
use jobs::{
    BoxFuture, CronSchedule, DomainEvent, EventType, JobFailure, JobKind, NewJob, OUTBOX_DISPATCH,
    Registry, Retry, ScheduleName, ScheduleSpec, SystemContext, SystemTask, Worker,
};
use serde_json::json;
use uuid::Uuid;

const ECHO: JobKind = JobKind::from_static("demo.echo");

fn registry_with(handler: Recorder) -> Registry {
    let mut registry = Registry::new();
    registry
        .register_job(ECHO, handler, fast_options())
        .unwrap();
    registry
}

#[tokio::test]
async fn a_job_commits_and_rolls_back_with_the_callers_transaction() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let admin = db.admin_pool().await;

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    jobs::enqueue(&mut tx, NewJob::new(ECHO, json!({"n": 1})))
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert!(jobs_of_kind(&admin, ECHO.as_str()).await.is_empty());

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let job = jobs::enqueue(&mut tx, NewJob::new(ECHO, json!({"n": 2})))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(claim_state(&admin, job).await, ("queued".to_owned(), 0));

    // Invalid requests never reach the database.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    assert!(
        jobs::enqueue(&mut tx, NewJob::new(ECHO, json!([1])))
            .await
            .is_err()
    );
    let bad_retry = NewJob::new(ECHO, json!({})).retry(Retry::UpTo(26));
    assert!(jobs::enqueue(&mut tx, bad_retry).await.is_err());
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn each_job_runs_in_its_own_tenants_context() {
    let db = TestDb::create().await;
    let tenant_a = insert_tenant(&db, "A").await;
    let tenant_b = insert_tenant(&db, "B").await;
    for (tenant, n) in [(&tenant_a, 1), (&tenant_b, 2)] {
        let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
        jobs::enqueue(&mut tx, NewJob::new(ECHO, json!({"n": n})))
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let recorder = Recorder::new(Ok(()));
    let worker = Worker::new(
        db.app_worker().clone(),
        registry_with(recorder.clone()),
        worker_config(),
    )
    .unwrap();
    assert_eq!(run_due(&worker, &db).await, 2);

    let mut seen = recorder.seen.lock().unwrap().clone();
    seen.sort_by_key(|(_, _, payload)| payload["n"].as_i64());
    assert_eq!(seen.len(), 2);
    for ((tenant, setting, payload), (expected, n)) in
        seen.iter().zip([(&tenant_a, 1), (&tenant_b, 2)])
    {
        assert_eq!(*tenant, tenant_uuid(expected));
        assert_eq!(
            *setting,
            tenant_uuid(expected).to_string(),
            "app.tenant_id inside the job"
        );
        assert_eq!(payload["n"], n);
    }
    let admin = db.admin_pool().await;
    for (job, _) in jobs_of_kind(&admin, ECHO.as_str()).await {
        assert_eq!(
            job_result(&admin, job).await,
            (Some("done".to_owned()), 1, None)
        );
        assert_eq!(claim_state(&admin, job).await.0, "done");
    }
    db.drop_database().await;
}

#[tokio::test]
async fn a_retryable_failure_backs_off_then_dead_letters_after_max_attempts() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let job = jobs::enqueue(&mut tx, NewJob::new(ECHO, json!({})).retry(Retry::UpTo(3)))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let recorder = Recorder::new(Err(JobFailure::retry("upstream busy")));
    let worker = Worker::new(
        db.app_worker().clone(),
        registry_with(recorder.clone()),
        worker_config(),
    )
    .unwrap();
    let admin = db.admin_pool().await;

    run_due(&worker, &db).await;
    assert_eq!(claim_state(&admin, job).await, ("queued".to_owned(), 1));
    assert_eq!(
        job_result(&admin, job).await,
        (None, 1, Some("upstream busy".to_owned()))
    );
    for _ in 0..2 {
        tokio::time::sleep(Duration::from_millis(20)).await; // backoff = 1 ms
        run_due(&worker, &db).await;
    }
    assert_eq!(recorder.runs(), 3);
    assert_eq!(claim_state(&admin, job).await, ("dead".to_owned(), 3));
    assert_eq!(
        job_result(&admin, job).await,
        (Some("dead".to_owned()), 3, Some("upstream busy".to_owned()))
    );
    // Dead-lettered: never claimed again.
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(run_due(&worker, &db).await, 0);
    db.drop_database().await;
}

#[tokio::test]
async fn a_permanent_failure_or_a_timeout_is_handled_without_waiting_for_attempts() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let job = jobs::enqueue(&mut tx, NewJob::new(ECHO, json!({})).retry(Retry::UpTo(5)))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let admin = db.admin_pool().await;

    let recorder = Recorder::new(Err(JobFailure::permanent("bad reference")));
    let worker = Worker::new(
        db.app_worker().clone(),
        registry_with(recorder.clone()),
        worker_config(),
    )
    .unwrap();
    run_due(&worker, &db).await;
    assert_eq!(claim_state(&admin, job).await, ("dead".to_owned(), 1));

    // Timeout = retryable failure.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let slow_job = jobs::enqueue(&mut tx, NewJob::new(ECHO, json!({})).retry(Retry::UpTo(2)))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut slow = Recorder::new(Ok(()));
    slow.delay = Duration::from_secs(5);
    let mut registry = Registry::new();
    let mut options = fast_options();
    options.timeout = Duration::from_millis(50);
    registry.register_job(ECHO, slow, options).unwrap();
    let worker = Worker::new(db.app_worker().clone(), registry, worker_config()).unwrap();
    assert_eq!(run_due(&worker, &db).await, 1);
    assert_eq!(
        claim_state(&admin, slow_job).await,
        ("queued".to_owned(), 1)
    );
    assert_eq!(
        job_result(&admin, slow_job).await.2.as_deref(),
        Some("timed out")
    );
    db.drop_database().await;
}

#[tokio::test]
async fn a_stale_internal_claim_is_requeued_and_a_live_lease_is_kept_by_the_heartbeat() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let retryable = jobs::enqueue(&mut tx, NewJob::new(ECHO, json!({})).retry(Retry::UpTo(2)))
        .await
        .unwrap();
    let once = jobs::enqueue(&mut tx, NewJob::new(ECHO, json!({})))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let admin = db.admin_pool().await;

    // A worker claims both and dies.
    let mut system = db.app_worker().begin_without_tenant().await.unwrap();
    let leases: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT job_id, lease_token FROM jobs_claim('dead-worker', ARRAY['demo.echo'], 10)",
    )
    .fetch_all(&mut *system)
    .await
    .unwrap();
    system.commit().await.unwrap();
    assert_eq!(leases.len(), 2);

    // A fresh lease is not stale; a heartbeat keeps an old one alive.
    let worker = Worker::new(
        db.app_worker().clone(),
        registry_with(Recorder::new(Ok(()))),
        worker_config(),
    )
    .unwrap();
    assert!(worker.recover_stale().await.unwrap().is_empty());
    expire_lease(&admin, retryable).await;
    expire_lease(&admin, once).await;
    let lease_of_once = leases.iter().find(|(job, _)| *job == once).unwrap().1;
    let mut system = db.app_worker().begin_without_tenant().await.unwrap();
    let alive: bool = sqlx::query_scalar("SELECT jobs_heartbeat($1, $2)")
        .bind(once)
        .bind(lease_of_once)
        .fetch_one(&mut *system)
        .await
        .unwrap();
    let wrong_token: bool = sqlx::query_scalar("SELECT jobs_heartbeat($1, $2)")
        .bind(once)
        .bind(Uuid::now_v7())
        .fetch_one(&mut *system)
        .await
        .unwrap();
    system.commit().await.unwrap();
    assert!(alive);
    assert!(!wrong_token);

    let recovered = worker.recover_stale().await.unwrap();
    assert_eq!(recovered.len(), 1);
    assert_eq!(
        (recovered[0].job_id, recovered[0].status.as_str()),
        (retryable, "queued")
    );
    assert_eq!(
        claim_state(&admin, retryable).await,
        ("queued".to_owned(), 1)
    );
    assert_eq!(claim_state(&admin, once).await.0, "running");

    // No attempt left → dead-letter, never re-run.
    expire_lease(&admin, once).await;
    let recovered = worker.recover_stale().await.unwrap();
    assert_eq!(
        (recovered[0].job_id, recovered[0].status.as_str()),
        (once, "dead")
    );
    assert_eq!(
        job_result(&admin, once).await.0.as_deref(),
        Some("dead"),
        "the tenant's job row shows the dead-letter"
    );
    db.drop_database().await;
}

#[tokio::test]
async fn recovery_and_claim_doors_refuse_bad_arguments() {
    let db = TestDb::create().await;
    let mut system = db.app_worker().begin_without_tenant().await.unwrap();
    for (stale, limit) in [(59, 10), (86_401, 10), (60, 0), (60, 101)] {
        let mut savepoint = sqlx::Connection::begin(&mut *system).await.unwrap();
        let result = sqlx::query("SELECT * FROM jobs_recover_stale($1, $2)")
            .bind(stale)
            .bind(limit)
            .fetch_all(&mut *savepoint)
            .await;
        assert!(result.is_err(), "stale {stale} limit {limit}");
        savepoint.rollback().await.unwrap();
    }
    system.rollback().await.unwrap();

    // The api role may not run the worker doors.
    let mut api = db.app_user().begin_without_tenant().await.unwrap();
    let denied = sqlx::query("SELECT * FROM jobs_recover_stale(60, 10)")
        .fetch_all(&mut *api)
        .await
        .unwrap_err();
    assert_eq!(
        db::DbError::from(denied).sqlstate().as_deref(),
        Some("42501")
    );
    api.rollback().await.unwrap();
    db.drop_database().await;
}

/// T-0140 (UAT L9): two first reads registering the same schedule at the same time both succeed
/// (the second waits for the first, then updates instead of inserting), so no read answers 409;
/// one schedule and one queued occurrence result.
#[tokio::test]
async fn two_first_upserts_at_the_same_time_both_succeed() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let admin = db.admin_pool().await;
    let spec = ScheduleSpec {
        name: ScheduleName::from_static("demo.race"),
        kind: ECHO,
        payload: json!({}),
        cron: CronSchedule::saudi("0 5 * * *").unwrap(),
        retry: Retry::Never,
    };
    let now = Utc::now();
    let mut first = db.app_user().begin_tenant(&tenant).await.unwrap();
    jobs::upsert_schedule(&mut first, &spec, now).await.unwrap();
    // The second transaction starts before the first commits and blocks on the lock.
    let second = {
        let pool = db.app_user().clone();
        let spec = spec.clone();
        tokio::spawn(async move {
            let mut tx = pool.begin_tenant(&tenant).await.unwrap();
            let saved = jobs::upsert_schedule(&mut tx, &spec, now).await;
            tx.commit().await.unwrap();
            saved
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    first.commit().await.unwrap();
    let second = second.await.unwrap();
    assert!(
        second.is_ok(),
        "the second upsert must not conflict: {second:?}"
    );
    let schedules: i64 =
        sqlx::query_scalar("SELECT count(*) FROM job_schedules WHERE name = 'demo.race'")
            .fetch_one(&admin)
            .await
            .unwrap();
    assert_eq!(schedules, 1);
    assert_eq!(jobs_of_kind(&admin, ECHO.as_str()).await.len(), 1);
    db.drop_database().await;
}

#[tokio::test]
async fn a_schedule_runs_on_its_cron_time_and_queues_exactly_one_next_occurrence() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let admin = db.admin_pool().await;
    let spec = ScheduleSpec {
        name: ScheduleName::from_static("demo.nightly"),
        kind: ECHO,
        payload: json!({"scope": "all"}),
        cron: CronSchedule::saudi("0 2 * * *").unwrap(),
        retry: Retry::Never,
    };
    let now = Utc::now();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    jobs::upsert_schedule(&mut tx, &spec, now).await.unwrap();
    // A second upsert while an occurrence is queued does not queue another one.
    jobs::upsert_schedule(&mut tx, &spec, now).await.unwrap();
    tx.commit().await.unwrap();

    let first = jobs_of_kind(&admin, ECHO.as_str()).await;
    assert_eq!(first.len(), 1);
    let (first_job, _) = first[0];
    let run_at: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT run_at FROM job_claims WHERE job_id = $1")
            .bind(first_job)
            .fetch_one(&admin)
            .await
            .unwrap();
    assert_eq!(run_at, spec.cron.next_after(now).unwrap());

    let recorder = Recorder::new(Ok(()));
    let worker = Worker::new(
        db.app_worker().clone(),
        registry_with(recorder.clone()),
        worker_config(),
    )
    .unwrap();
    assert_eq!(
        run_due(&worker, &db).await,
        0,
        "not due before its cron time"
    );
    make_due(&admin, first_job).await;
    assert_eq!(run_due(&worker, &db).await, 1);
    assert_eq!(recorder.runs(), 1);

    let all = jobs_of_kind(&admin, ECHO.as_str()).await;
    assert_eq!(all.len(), 2, "exactly one next occurrence");
    let (second_job, payload) = all[1].clone();
    assert_eq!(payload, json!({"scope": "all"}));
    let next: (Option<Uuid>, Option<chrono::DateTime<Utc>>) =
        sqlx::query_as("SELECT next_job_id, next_run_at FROM job_schedules")
            .fetch_one(&admin)
            .await
            .unwrap();
    assert_eq!(next.0, Some(second_job));
    assert!(next.1.unwrap() > Utc::now() - ChronoDuration::minutes(1));

    // Disabled: the queued occurrence is skipped (handler not called) and the chain stops.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    jobs::disable_schedule(&mut tx, &spec.name).await.unwrap();
    tx.commit().await.unwrap();
    make_due(&admin, second_job).await;
    assert_eq!(run_due(&worker, &db).await, 1);
    assert_eq!(recorder.runs(), 1);
    assert_eq!(jobs_of_kind(&admin, ECHO.as_str()).await.len(), 2);
    assert_eq!(claim_state(&admin, second_job).await.0, "done");

    // Re-enabled: the chain restarts with one new occurrence.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    jobs::upsert_schedule(&mut tx, &spec, Utc::now())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(jobs_of_kind(&admin, ECHO.as_str()).await.len(), 3);

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let missing = jobs::disable_schedule(&mut tx, &ScheduleName::from_static("demo.none")).await;
    assert!(matches!(missing, Err(jobs::JobsError::NotFound)));
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn an_outbox_event_fans_out_once_to_its_subscribers() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let admin = db.admin_pool().await;
    let created = EventType::from_static("demo.thing.created");

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let event_id = jobs::publish(
        &mut tx,
        DomainEvent::new(created.clone(), json!({"thing_id": "t-1"})),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let recorder = Recorder::new(Ok(()));
    let mut registry = registry_with(recorder.clone());
    registry.subscribe(created, ECHO, Retry::UpTo(3)).unwrap();
    let worker = Worker::new(db.app_worker().clone(), registry, worker_config()).unwrap();

    assert_eq!(run_due(&worker, &db).await, 1, "the dispatch job");
    let published: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT published_at FROM outbox_events WHERE id = $1")
            .bind(event_id)
            .fetch_one(&admin)
            .await
            .unwrap();
    assert!(published.is_some());
    let fanned = jobs_of_kind(&admin, ECHO.as_str()).await;
    assert_eq!(fanned.len(), 1);
    assert_eq!(
        fanned[0].1,
        json!({"event_id": event_id, "event_type": "demo.thing.created", "event": {"thing_id": "t-1"}})
    );

    // A second dispatch of the same event (re-run after a crash) adds nothing.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    jobs::enqueue(
        &mut tx,
        NewJob::new(OUTBOX_DISPATCH, json!({"event_id": event_id})),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        run_due(&worker, &db).await,
        2,
        "subscriber + repeated dispatch"
    );
    assert_eq!(recorder.runs(), 1);
    assert_eq!(jobs_of_kind(&admin, ECHO.as_str()).await.len(), 1);

    // The api role cannot mark an event published (only the worker can).
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let denied = sqlx::query("UPDATE outbox_events SET published_at = NULL")
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        db::DbError::from(denied).sqlstate().as_deref(),
        Some("42501")
    );
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

struct CountingTask(Arc<AtomicU32>);

impl SystemTask for CountingTask {
    fn run<'a>(&'a self, context: &'a SystemContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            // A system task has no tenant: tenant tables read as empty.
            let mut tx = context.database().begin_without_tenant().await?;
            let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs")
                .fetch_one(&mut *tx)
                .await
                .map_err(db::DbError::from)?;
            tx.commit().await?;
            if visible == 0 {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
            Ok(())
        })
    }
}

#[tokio::test]
async fn shutdown_stops_claiming_and_lets_the_running_job_finish() {
    let db = TestDb::create().await;
    let tenant = insert_tenant(&db, "A").await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let job = jobs::enqueue(&mut tx, NewJob::new(ECHO, json!({})))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut slow = Recorder::new(Ok(()));
    slow.delay = Duration::from_millis(300);
    let ticks = Arc::new(AtomicU32::new(0));
    let mut registry = registry_with(slow.clone());
    registry
        .register_system_task(
            JobKind::from_static("demo.tick"),
            Duration::from_secs(60),
            CountingTask(Arc::clone(&ticks)),
        )
        .unwrap();
    let worker = Worker::new(db.app_worker().clone(), registry, worker_config()).unwrap();

    let runs = slow.runs.clone();
    let ticked = Arc::clone(&ticks);
    let shutdown = async move {
        while runs.load(Ordering::SeqCst) == 0 || ticked.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), worker.run(shutdown))
        .await
        .expect("worker stops after the signal");

    let admin = db.admin_pool().await;
    assert_eq!(
        claim_state(&admin, job).await.0,
        "done",
        "finished during the grace period"
    );
    assert_eq!(
        ticks.load(Ordering::SeqCst),
        1,
        "system task ran once, saw no tenant rows"
    );

    // After the signal nothing new is claimed.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let later = jobs::enqueue(&mut tx, NewJob::new(ECHO, json!({})))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(claim_state(&admin, later).await.0, "queued");
    db.drop_database().await;
}
