//! T-0244 slice 4 against a real PostgreSQL and the real worker runtime: calculate, send and lock queued with an
//! idempotency key. One key is one operation, one job and one result; a refusal is the operation's result and leaves
//! the run alone; a key used again for another request is refused; the right is checked when it is queued AND when
//! it runs; the requester reads his own operations, a payroll reader anyone's, nobody else and no other company;
//! a worker lost before or after the action committed is recovered without a second result. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use access::testing::{member_with_role, set_membership_status, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use jobs::{Backoff, JobOptions, Worker, WorkerConfig};
use kernel::{AppError, ErrorCode, FakeClock, TenantContext};
use payroll::Payroll;
use payroll::run_operations::{
    self, IDEMPOTENCY_KEY_REUSED, Operation, OperationStatus, RunAction, RunActionHandler,
};
use payroll::runs::{PayrollRunInput, RunStatus};
use sqlx::PgPool;
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    alerts::PERMISSIONS,
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    attendance::PERMISSIONS,
    payroll::PERMISSIONS,
]);

struct World {
    db: TestDb,
    tenant: TenantContext,
    /// The api side (app_user).
    module: Payroll,
    /// The worker side (app_worker).
    worker: Worker,
    hr: Principal,
    /// Holds payroll.run.read (every right).
    owner: Principal,
    /// No payroll right.
    employee: Principal,
    entity: Uuid,
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

fn clock() -> Arc<FakeClock> {
    Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2027, 3, 11, 9, 0, 0).unwrap(),
    ))
}

/// One legal entity with two paid employees; the month's attendance is read live.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let role = async |role| member_with_role(db.migrator(), db.app_user(), tenant, role).await;
    let owner = role(DefaultRole::Owner).await;
    let hr = role(DefaultRole::HrAdmin).await;
    let employee = role(DefaultRole::Employee).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence) \
         VALUES ($1, 'منشأة', 'Synthetic Main', '1', '12345') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    for (code, wage) in [("E1", 600_000i64), ("E2", 500_000)] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
             VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, $3)",
        )
        .bind(t)
        .bind(id)
        .bind(wage)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        clock(),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    let handler = RunActionHandler {
        module: Payroll::new(
            db.app_worker().clone(),
            clock(),
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        ),
        access: Arc::new(RoleAccess),
    };
    let options = JobOptions {
        backoff: Backoff {
            base: Duration::from_millis(1),
            max: Duration::from_millis(1),
        },
        timeout: Duration::from_secs(120),
    };
    let mut registry = jobs::Registry::new();
    for action in RunAction::ALL {
        registry
            .register_job(action.kind(), handler.clone(), options)
            .unwrap();
    }
    let worker = Worker::new(
        db.app_worker().clone(),
        registry,
        WorkerConfig {
            poll_interval: Duration::from_millis(20),
            ..WorkerConfig::new("test-worker")
        },
    )
    .unwrap();
    World {
        db,
        tenant,
        module,
        worker,
        hr,
        owner,
        employee,
        entity,
    }
}

async fn draft(w: &World, month: &str) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.into(),
    };
    match payroll::runs::create(&w.module, &caller(&w.hr), &meta(), &input).await {
        Ok(run) => run.id,
        // Two tests here need two open months of one entity, which the month order (0101) refuses through the
        // service: the later month is put in directly, as in `payroll_db.rs`.
        Err(error)
            if error.details.first().is_some_and(|detail| {
                detail.code == "PREVIOUS_UNCLOSED" || detail.code == "EARLIER_THAN_LATEST"
            }) =>
        {
            let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
                 SELECT $1, $2, m.d, (m.d + interval '1 month - 1 day')::date, $4 FROM (SELECT $3::date AS d) m RETURNING id",
            )
            .bind(*w.tenant.tenant_id.as_uuid())
            .bind(w.entity)
            .bind(format!("{month}-01"))
            .bind(w.hr.membership_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            id
        }
        Err(error) => panic!("{error:?}"),
    }
}

async fn start(
    w: &World,
    who: &Principal,
    action: RunAction,
    run: Uuid,
    key: Uuid,
) -> Result<Operation, AppError> {
    run_operations::start(
        &w.module,
        &caller(who),
        &meta(),
        action,
        run,
        key,
        payroll::runs::Accepts::default(),
    )
    .await
}

async fn review_with_mark(
    w: &World,
    run: Uuid,
    key: Uuid,
    mark: &str,
) -> Result<Operation, AppError> {
    run_operations::start(
        &w.module,
        &caller(&w.hr),
        &meta(),
        RunAction::Review,
        run,
        key,
        payroll::runs::Accepts {
            repeats: Some(mark),
            unconfirmed: None,
        },
    )
    .await
}

async fn read(w: &World, who: &Principal, id: Uuid) -> Result<Operation, AppError> {
    run_operations::read(&w.module, &caller(who), id).await
}

async fn status_of(w: &World, run: Uuid) -> RunStatus {
    payroll::runs::get(&w.module, &caller(&w.owner), run)
        .await
        .unwrap()
        .status
}

/// Runs every due job once (a retry's backoff is 1 ms here).
async fn run_jobs(w: &World) -> usize {
    tokio::time::sleep(Duration::from_millis(5)).await;
    w.worker.run_once().await.unwrap()
}

async fn admin_count(admin: &PgPool, sql: &'static str, id: Uuid) -> i64 {
    sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(admin)
        .await
        .unwrap()
}

async fn calculations_audited(admin: &PgPool, run: Uuid) -> i64 {
    admin_count(
        admin,
        "SELECT count(*) FROM audit_events WHERE entity_id = $1 AND action = 'payroll.run.calculate'",
        run,
    )
    .await
}

fn detail_codes(error: &AppError) -> Vec<&str> {
    error
        .details
        .iter()
        .map(|detail| detail.code.as_str())
        .collect()
}

/// Two clicks with one key (also at the same time) → one operation and one job; the worker calculates the run
/// once, as the member who asked; the same key afterwards answers the finished operation and queues nothing.
#[tokio::test]
async fn one_key_is_one_operation_one_job_and_one_result() {
    let w = world().await;
    let admin = w.db.admin_pool().await;
    let run = draft(&w, "2027-02").await;
    let key = Uuid::now_v7();
    let (first, second) = tokio::join!(
        start(&w, &w.hr, RunAction::Calculate, run, key),
        start(&w, &w.hr, RunAction::Calculate, run, key),
    );
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_eq!(first.id, second.id);
    assert_eq!(first.job_id, second.job_id);
    assert_eq!(first.status, OperationStatus::Queued);
    assert_eq!(first.kind, "payroll.run.calculate");
    assert_eq!(first.subject_id, run);
    assert_eq!(
        admin_count(
            &admin,
            "SELECT count(*) FROM jobs WHERE tenant_id = $1 AND kind = 'payroll.run.calculate'",
            *w.tenant.tenant_id.as_uuid(),
        )
        .await,
        1
    );
    assert_eq!(
        status_of(&w, run).await,
        RunStatus::Draft,
        "nothing ran in the request"
    );

    assert_eq!(run_jobs(&w).await, 1);
    let done = read(&w, &w.hr, first.id).await.unwrap();
    assert_eq!(done.status, OperationStatus::Succeeded);
    assert_eq!(done.outcome.as_deref(), Some("CALCULATED"));
    assert!(done.started_at.is_some() && done.finished_at.is_some());
    assert_eq!(done.error_code, None);
    assert_eq!(status_of(&w, run).await, RunStatus::Calculated);
    assert_eq!(calculations_audited(&admin, run).await, 1);
    let actor: Uuid = sqlx::query_scalar(
        "SELECT actor_membership_id FROM audit_events WHERE entity_id = $1 AND action = 'payroll.run.calculate'",
    )
    .bind(run)
    .fetch_one(&admin)
    .await
    .unwrap();
    assert_eq!(actor, w.hr.membership_id, "the audit row names who asked");

    let again = start(&w, &w.hr, RunAction::Calculate, run, key)
        .await
        .unwrap();
    assert_eq!(again.id, first.id);
    assert_eq!(again.status, OperationStatus::Succeeded);
    assert_eq!(run_jobs(&w).await, 0, "no second job");
    assert_eq!(calculations_audited(&admin, run).await, 1);
    admin.close().await;
}

/// A refusal of the action is the operation's result (code + field details, never a second attempt); the run is as
/// the refusal left it. Calculate then send then lock, each queued: the lock of a run that is not approved fails.
#[tokio::test]
async fn a_refused_action_fails_with_its_code_and_the_run_is_unchanged() {
    let w = world().await;
    let run = draft(&w, "2027-02").await;
    let lock = start(&w, &w.hr, RunAction::Lock, run, Uuid::now_v7())
        .await
        .unwrap();
    assert_eq!(run_jobs(&w).await, 1);
    let failed = read(&w, &w.hr, lock.id).await.unwrap();
    assert_eq!(failed.status, OperationStatus::Failed);
    assert_eq!(failed.error_code.as_deref(), Some("CONFLICT"));
    assert!(
        failed
            .error_details
            .iter()
            .any(|detail| detail.field == "status"),
        "{:?}",
        failed.error_details
    );
    assert_eq!(failed.outcome, None);
    assert_eq!(status_of(&w, run).await, RunStatus::Draft);
    assert_eq!(run_jobs(&w).await, 0, "a refusal is not tried again");

    // Calculate and send through the queue: the review reaches the approvals engine as the member who asked.
    start(&w, &w.hr, RunAction::Calculate, run, Uuid::now_v7())
        .await
        .unwrap();
    run_jobs(&w).await;
    let review = start(&w, &w.hr, RunAction::Review, run, Uuid::now_v7())
        .await
        .unwrap();
    run_jobs(&w).await;
    let sent = read(&w, &w.hr, review.id).await.unwrap();
    assert_eq!(
        sent.status,
        OperationStatus::Succeeded,
        "{:?}",
        sent.error_details
    );
    assert_eq!(sent.outcome.as_deref(), Some("REVIEWED"));
    let stored = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert_eq!(stored.status, RunStatus::Reviewed);
    assert!(stored.approval_request_id.is_some());
}

/// The key of one request used for another run, other parameters or by another person: 422 code, nothing queued.
#[tokio::test]
async fn a_key_used_again_for_another_request_is_refused() {
    let w = world().await;
    let admin = w.db.admin_pool().await;
    let january = draft(&w, "2027-01").await;
    let february = draft(&w, "2027-02").await;
    let key = Uuid::now_v7();
    start(&w, &w.hr, RunAction::Calculate, january, key)
        .await
        .unwrap();
    let other_run = start(&w, &w.hr, RunAction::Calculate, february, key)
        .await
        .unwrap_err();
    assert_eq!(other_run.code, ErrorCode::ValidationFailed);
    assert_eq!(detail_codes(&other_run), [IDEMPOTENCY_KEY_REUSED]);
    let other_person = start(&w, &w.owner, RunAction::Calculate, january, key)
        .await
        .unwrap_err();
    assert_eq!(detail_codes(&other_person), [IDEMPOTENCY_KEY_REUSED]);
    review_with_mark(&w, january, key, "first-mark")
        .await
        .unwrap();
    let other_mark = review_with_mark(&w, january, key, "second-mark")
        .await
        .unwrap_err();
    assert_eq!(detail_codes(&other_mark), [IDEMPOTENCY_KEY_REUSED]);
    assert_eq!(
        admin_count(
            &admin,
            "SELECT count(*) FROM async_operations WHERE tenant_id = $1",
            *w.tenant.tenant_id.as_uuid(),
        )
        .await,
        2,
        "one calculate and one review (another kind may use the same key)"
    );
    admin.close().await;
}

/// No right: 403 before anything is queued. A member whose right is gone by the time the job runs (here:
/// suspended): FAILED FORBIDDEN and the run untouched.
#[tokio::test]
async fn the_right_is_checked_when_queued_and_again_when_it_runs() {
    let w = world().await;
    let run = draft(&w, "2027-02").await;
    let refused = start(&w, &w.employee, RunAction::Calculate, run, Uuid::now_v7())
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let unknown = start(
        &w,
        &w.hr,
        RunAction::Calculate,
        Uuid::now_v7(),
        Uuid::now_v7(),
    )
    .await
    .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);

    let queued = start(&w, &w.hr, RunAction::Calculate, run, Uuid::now_v7())
        .await
        .unwrap();
    set_membership_status(w.db.app_user(), &w.hr, "suspended").await;
    assert_eq!(run_jobs(&w).await, 1);
    let failed = read(&w, &w.owner, queued.id).await.unwrap();
    assert_eq!(failed.status, OperationStatus::Failed);
    assert_eq!(failed.error_code.as_deref(), Some("FORBIDDEN"));
    assert_eq!(status_of(&w, run).await, RunStatus::Draft);
}

/// The member who asked reads his own; a payroll reader reads anyone's; anyone else and another company: 404.
#[tokio::test]
async fn the_requester_and_payroll_readers_read_an_operation() {
    let w = world().await;
    let run = draft(&w, "2027-02").await;
    let queued = start(&w, &w.hr, RunAction::Calculate, run, Uuid::now_v7())
        .await
        .unwrap();
    assert_eq!(read(&w, &w.hr, queued.id).await.unwrap().id, queued.id);
    assert_eq!(read(&w, &w.owner, queued.id).await.unwrap().id, queued.id);
    let hidden = read(&w, &w.employee, queued.id).await.unwrap_err();
    assert_eq!(hidden.code, ErrorCode::NotFound);
    let unknown = read(&w, &w.hr, Uuid::now_v7()).await.unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);

    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other_owner =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let elsewhere = read(&w, &other_owner, queued.id).await.unwrap_err();
    assert_eq!(elsewhere.code, ErrorCode::NotFound);
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM async_operations WHERE id = $1")
        .bind(queued.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(visible, 0, "RLS");
    tx.rollback().await.unwrap();
}

/// Takes the job's claim as a worker that is then lost (its lease is an hour old), and lets the survivor recover it.
async fn lose_the_worker(w: &World, admin: &PgPool, job: Uuid) {
    let mut tx = w.db.app_worker().begin_without_tenant().await.unwrap();
    let claimed: Vec<Uuid> =
        sqlx::query_scalar("SELECT job_id FROM jobs_claim('lost-worker', ARRAY[$1], 10)")
            .bind(RunAction::Calculate.kind().as_str())
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(claimed, [job]);
    sqlx::query("UPDATE job_claims SET locked_at = now() - interval '1 hour' WHERE job_id = $1")
        .bind(job)
        .execute(admin)
        .await
        .unwrap();
    let recovered = w.worker.recover_stale().await.unwrap();
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].status, "queued", "attempts are left");
}

/// A worker lost before the action ran: the job runs again and calculates once. A worker lost after the action
/// committed and before the operation was finished: the next attempt finds the run calculated since the operation
/// was asked for and reports it, without a second calculation.
#[tokio::test]
async fn a_lost_worker_is_recovered_and_the_result_stays_single() {
    let w = world().await;
    let admin = w.db.admin_pool().await;

    let before = draft(&w, "2027-01").await;
    let queued = start(&w, &w.hr, RunAction::Calculate, before, Uuid::now_v7())
        .await
        .unwrap();
    lose_the_worker(&w, &admin, queued.job_id).await;
    assert_eq!(run_jobs(&w).await, 1);
    let done = read(&w, &w.hr, queued.id).await.unwrap();
    assert_eq!(done.status, OperationStatus::Succeeded);
    assert_eq!(calculations_audited(&admin, before).await, 1);

    let after = draft(&w, "2027-02").await;
    let queued = start(&w, &w.hr, RunAction::Calculate, after, Uuid::now_v7())
        .await
        .unwrap();
    // What the lost worker did before it died: the operation RUNNING, the calculation committed.
    sqlx::query("UPDATE async_operations SET status = 'RUNNING', started_at = now() WHERE id = $1")
        .bind(queued.id)
        .execute(&admin)
        .await
        .unwrap();
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), after)
        .await
        .unwrap();
    lose_the_worker(&w, &admin, queued.job_id).await;
    assert_eq!(run_jobs(&w).await, 1);
    let done = read(&w, &w.hr, queued.id).await.unwrap();
    assert_eq!(done.status, OperationStatus::Succeeded);
    assert_eq!(done.outcome.as_deref(), Some("CALCULATED"));
    assert_eq!(
        calculations_audited(&admin, after).await,
        1,
        "not calculated twice"
    );
    admin.close().await;
}

/// The table refuses to change a finished operation (trigger), whoever writes.
#[tokio::test]
async fn a_finished_operation_never_changes() {
    let w = world().await;
    let admin = w.db.admin_pool().await;
    let run = draft(&w, "2027-02").await;
    let queued = start(&w, &w.hr, RunAction::Calculate, run, Uuid::now_v7())
        .await
        .unwrap();
    run_jobs(&w).await;
    let moved = sqlx::query("UPDATE async_operations SET status = 'RUNNING' WHERE id = $1")
        .bind(queued.id)
        .execute(&admin)
        .await
        .unwrap_err();
    assert_eq!(
        db::DbError::from(moved).sqlstate().as_deref(),
        Some("42501")
    );
    // The api role cannot move an operation at all.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let denied = sqlx::query("UPDATE async_operations SET status = 'FAILED' WHERE id = $1")
        .bind(queued.id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        db::DbError::from(denied).sqlstate().as_deref(),
        Some("42501")
    );
    admin.close().await;
}
