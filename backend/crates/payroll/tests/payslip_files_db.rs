//! T-0244 S4 follow-ups against a real PostgreSQL, the real worker runtime and the real `files` service (object store
//! in memory): the payslip PDFs of a whole run as a queued operation. One key is one operation and one file per
//! employee; the files are listed and opened by payroll readers only while the run is as it was calculated; an
//! employee opens only his own file of a locked run; another company sees nothing; the files are removed when their
//! week is over. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use files::{Backend, Files, Owners, Storage};
use jobs::{Backoff, JobOptions, Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, ErrorCode, FakeClock, PageRequest, TenantContext};
use payroll::Payroll;
use payroll::payslip_files::{
    self, EXPIRE_JOB, ExpireHandler, PAYSLIP_FILES_JOB, PayslipFile, PayslipFiles,
    PayslipFilesHandler,
};
use payroll::payslips::PayslipsPdfInput;
use payroll::run_operations::{Operation, OperationStatus};
use payroll::runs::{PayrollRunInput, RunStatus};
use secrets::{Keyring, LocalKek};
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
    /// The api's file service with the payslip file owner.
    files: Files,
    /// The worker (app_worker) with the payslip file jobs.
    worker: Worker,
    owner: Principal,
    /// Reads, calculates, sends and locks runs.
    hr: Principal,
    /// Linked to E1; no payroll right but his own payslips.
    employee: Principal,
    entity: Uuid,
    /// E1 and E2.
    people: [Uuid; 2],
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
    let mut people = [Uuid::nil(); 2];
    for (index, (code, wage)) in [("E1", 600_000i64), ("E2", 500_000)]
        .into_iter()
        .enumerate()
    {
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
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, $3, 0)",
        )
        .bind(t)
        .bind(id)
        .bind(wage)
        .execute(&mut *tx)
        .await
        .unwrap();
        people[index] = id;
    }
    people::directory::seed_user_link(&mut tx, people[0], employee.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let keyring = Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(7))));
    let backend = Backend {
        storage: Storage::in_memory(),
        keyring,
    };
    let module = Payroll::new(
        db.app_user().clone(),
        clock(),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    let files = Files::new(
        db.app_user().clone(),
        Owners::none().with(Arc::new(PayslipFiles)),
        Some(backend.clone()),
    );
    let handler = PayslipFilesHandler {
        module: Payroll::new(
            db.app_worker().clone(),
            clock(),
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        ),
        access: Arc::new(RoleAccess),
        files: Some(backend),
    };
    let options = JobOptions {
        backoff: Backoff {
            base: Duration::from_millis(1),
            max: Duration::from_millis(1),
        },
        timeout: Duration::from_secs(300),
    };
    let mut registry = JobRegistry::new();
    registry
        .register_job(PAYSLIP_FILES_JOB, handler, options)
        .unwrap();
    registry
        .register_job(EXPIRE_JOB, ExpireHandler, options)
        .unwrap();
    // The approval decision of a run (its lock needs the approval applied).
    registry
        .register_job(
            payroll::decision::DECISION_JOB,
            payroll::decision::DecisionHandler,
            JobOptions::default(),
        )
        .unwrap();
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
        approvals::REQUEST_RETURNED,
    ] {
        registry
            .subscribe(event, payroll::decision::DECISION_JOB, Retry::UpTo(3))
            .unwrap();
    }
    let worker = Worker::new(
        db.app_worker().clone(),
        registry,
        WorkerConfig {
            poll_interval: Duration::from_millis(20),
            ..WorkerConfig::new("payslip-files-test")
        },
    )
    .unwrap();
    World {
        db,
        tenant,
        module,
        files,
        worker,
        owner,
        hr,
        employee,
        entity,
        people,
    }
}

async fn calculated(w: &World, month: &str) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.into(),
    };
    let run = payroll::runs::create(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
        .id;
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    run
}

/// Runs every due job until the queue is empty.
async fn drain(w: &World) {
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(5)).await;
        if w.worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

/// Sent by HR, approved by the owner through the company's chain, locked by HR.
async fn lock(w: &World, run: Uuid) {
    let approval = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap()
        .approval_request_id
        .unwrap();
    let engine = &w.module.attendance.approvals;
    let owner = caller(&w.owner);
    let detail = approvals::requests::get(engine, &owner, approval)
        .await
        .unwrap();
    let input = DecisionInput {
        decision: Decision::Approve,
        activation: detail.request.activation,
        comment: None,
    };
    approvals::requests::decide(engine, &owner, &meta(), approval, &input)
        .await
        .unwrap();
    drain(w).await;
    let locked = payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
}

async fn start(
    w: &World,
    who: &Principal,
    run: Uuid,
    key: Uuid,
    input: &PayslipsPdfInput,
) -> Result<Operation, AppError> {
    payslip_files::start(&w.module, &caller(who), &meta(), run, key, input).await
}

async fn list(w: &World, who: &Principal, operation: Uuid) -> Result<Vec<PayslipFile>, AppError> {
    let page = PageRequest::new(None, None).unwrap();
    payslip_files::list(&w.module, &caller(who), operation, &page)
        .await
        .map(|page| page.items)
}

/// Opens a file the way the api does: a link for this person, then the bytes.
async fn open(w: &World, who: &Principal, file_id: Uuid) -> Result<Vec<u8>, AppError> {
    let link = w.files.create_link(&caller(who), file_id).await?;
    let token = link.url.rsplit('/').next().unwrap().to_owned();
    let opened = w.files.open_link(&caller(who), &meta(), &token).await?;
    assert_eq!(opened.content_type, "application/pdf");
    Ok(opened.bytes)
}

async fn admin_count(admin: &PgPool, sql: &'static str, id: Uuid) -> i64 {
    sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(admin)
        .await
        .unwrap()
}

fn whole_run() -> PayslipsPdfInput {
    PayslipsPdfInput::default()
}

/// Who may queue, one key is one operation, one CLEAN generated file per employee, listed and opened by payroll
/// readers only, nothing for an employee of a run that is not locked or for another company; the run calculated again
/// closes the files.
#[tokio::test]
async fn the_payslip_files_of_a_run_are_made_once_and_opened_by_payroll_readers() {
    let w = world().await;
    let admin = w.db.admin_pool().await;
    let t = *w.tenant.tenant_id.as_uuid();
    let run = calculated(&w, "2027-02").await;

    let refused = start(&w, &w.employee, run, Uuid::now_v7(), &whole_run())
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let chosen = PayslipsPdfInput {
        employee_ids: Some(vec![w.people[0]]),
        language: None,
    };
    let refused = start(&w, &w.hr, run, Uuid::now_v7(), &chosen)
        .await
        .unwrap_err();
    assert_eq!(refused.details[0].code, "NOT_ALLOWED");
    let unknown = start(&w, &w.hr, Uuid::now_v7(), Uuid::now_v7(), &whole_run())
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);

    let key = Uuid::now_v7();
    let queued = start(&w, &w.hr, run, key, &whole_run()).await.unwrap();
    assert_eq!(queued.kind, "payroll.run.payslip_files");
    let again = start(&w, &w.hr, run, key, &whole_run()).await.unwrap();
    assert_eq!(again.id, queued.id);
    let english = PayslipsPdfInput {
        employee_ids: None,
        language: Some(payroll::payslip_pdf::PayslipLanguage::En),
    };
    let reused = start(&w, &w.hr, run, key, &english).await.unwrap_err();
    assert_eq!(
        reused.details[0].code,
        payroll::run_operations::IDEMPOTENCY_KEY_REUSED
    );
    // Their removal is queued once, a week after the operation was asked for.
    let expiry: Vec<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT run_at FROM jobs WHERE tenant_id = $1 AND kind = 'payroll.run.payslip_files_expire'",
    )
    .bind(t)
    .fetch_all(&admin)
    .await
    .unwrap();
    assert_eq!(expiry, [queued.created_at + chrono::TimeDelta::days(7)]);

    drain(&w).await;
    let done = payroll::run_operations::read(&w.module, &caller(&w.hr), queued.id)
        .await
        .unwrap();
    assert_eq!(
        done.status,
        OperationStatus::Succeeded,
        "{:?}",
        done.error_details
    );
    assert_eq!(done.outcome.as_deref(), Some("FILES_READY"));
    let made = list(&w, &w.hr, queued.id).await.unwrap();
    assert_eq!(
        made.iter()
            .map(|file| file.employee_code.as_str())
            .collect::<Vec<_>>(),
        ["E1", "E2"]
    );
    assert!(
        made.iter()
            .all(|file| file.current && !file.made_while_locked)
    );
    assert_eq!(
        admin_count(
            &admin,
            "SELECT count(*) FROM files WHERE tenant_id = $1 AND owner_type = 'payroll_payslip_file' \
             AND status = 'CLEAN' AND scanner = 'generated'",
            t,
        )
        .await,
        2
    );
    assert_eq!(
        admin_count(
            &admin,
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'payroll.payslip.files_made'",
            t,
        )
        .await,
        1
    );
    let bytes = open(&w, &w.hr, made[0].file_id).await.unwrap();
    assert!(bytes.starts_with(b"%PDF"));
    // The owner reads payroll too.
    assert!(open(&w, &w.owner, made[1].file_id).await.is_ok());

    // An employee: no list, and not even his own file of a run that is not locked.
    let hidden = list(&w, &w.employee, queued.id).await.unwrap_err();
    assert_eq!(hidden.code, ErrorCode::NotFound);
    let own = made
        .iter()
        .find(|file| file.employee_id == w.people[0])
        .unwrap();
    let hidden = open(&w, &w.employee, own.file_id).await.unwrap_err();
    assert_eq!(hidden.code, ErrorCode::NotFound);

    // Another company: no operation, no file, no row (RLS).
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let foreigner =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    assert_eq!(
        list(&w, &foreigner, queued.id).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        open(&w, &foreigner, made[0].file_id)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM payroll_payslip_files")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(visible, 0, "RLS");
    tx.rollback().await.unwrap();

    // Nobody attaches to or removes these files through the files service.
    let removed = w
        .files
        .remove(&caller(&w.owner), &meta(), made[0].file_id)
        .await
        .unwrap_err();
    assert_eq!(removed.code, ErrorCode::Forbidden);

    // No second set of files for the same key.
    assert_eq!(w.worker.run_once().await.unwrap(), 0);
    assert_eq!(
        admin_count(
            &admin,
            "SELECT count(*) FROM payroll_payslip_files WHERE operation_id = $1",
            queued.id,
        )
        .await,
        2
    );

    // Calculated again: the files no longer open (orphaned after the recalculation), and the list says so.
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let after = list(&w, &w.hr, queued.id).await.unwrap();
    assert!(after.iter().all(|file| !file.current));
    let closed = open(&w, &w.hr, made[0].file_id).await.unwrap_err();
    assert_eq!(
        (closed.code, closed.details[0].code.as_str()),
        (ErrorCode::Conflict, "RECALCULATED")
    );
    admin.close().await;
    w.db.drop_database().await;
}

/// The employee opens his own file of a locked run made while it was locked, never a colleague's; when the week is
/// over every file of the operation is removed and opens for nobody.
#[tokio::test]
async fn an_employee_opens_only_his_own_locked_file_and_expired_files_are_removed() {
    let w = world().await;
    let admin = w.db.admin_pool().await;
    let run = calculated(&w, "2027-02").await;
    lock(&w, run).await;
    let queued = start(&w, &w.hr, run, Uuid::now_v7(), &whole_run())
        .await
        .unwrap();
    drain(&w).await;
    let made = list(&w, &w.hr, queued.id).await.unwrap();
    assert_eq!(made.len(), 2);
    assert!(
        made.iter()
            .all(|file| file.current && file.made_while_locked)
    );
    let own = made
        .iter()
        .find(|file| file.employee_id == w.people[0])
        .unwrap();
    let colleague = made
        .iter()
        .find(|file| file.employee_id == w.people[1])
        .unwrap();
    assert!(
        open(&w, &w.employee, own.file_id)
            .await
            .unwrap()
            .starts_with(b"%PDF")
    );
    assert_eq!(
        open(&w, &w.employee, colleague.file_id)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );

    // T-0280 S1: when his pay group stops sharing, the file is closed to him like the payslip; HR still opens it.
    for (shared, version) in [(false, 1), (true, 2)] {
        let group = payroll::runs::get(&w.module, &caller(&w.hr), run)
            .await
            .unwrap()
            .pay_group_id;
        let input = serde_json::from_value(serde_json::json!({
            "pay_day": null,
            "attendance_source": null,
            "payslip_sharing": {"enabled": shared, "share_after_days": null, "email": true},
            "expected_version": version,
        }))
        .unwrap();
        payroll::pay_group_settings::set(&w.module, &caller(&w.owner), &meta(), group, &input)
            .await
            .unwrap();
        assert_eq!(open(&w, &w.employee, own.file_id).await.is_ok(), shared);
        assert!(open(&w, &w.hr, own.file_id).await.is_ok());
    }

    // The week is over.
    sqlx::query(
        "UPDATE job_claims SET run_at = now() - interval '1 second' \
         WHERE kind = 'payroll.run.payslip_files_expire' AND status = 'queued'",
    )
    .execute(&admin)
    .await
    .unwrap();
    drain(&w).await;
    assert_eq!(
        admin_count(
            &admin,
            "SELECT count(*) FROM files WHERE tenant_id = $1 AND owner_type = 'payroll_payslip_file' \
             AND status = 'REMOVED'",
            *w.tenant.tenant_id.as_uuid(),
        )
        .await,
        2
    );
    assert_eq!(
        open(&w, &w.hr, own.file_id).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        open(&w, &w.employee, own.file_id).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    admin.close().await;
    w.db.drop_database().await;
}

/// A worker without the file settings fails the operation (503) instead of leaving it waiting.
#[tokio::test]
async fn without_file_storage_the_operation_fails() {
    let w = world().await;
    let run = calculated(&w, "2027-02").await;
    let queued = start(&w, &w.hr, run, Uuid::now_v7(), &whole_run())
        .await
        .unwrap();
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            PAYSLIP_FILES_JOB,
            PayslipFilesHandler {
                module: Payroll::new(
                    w.db.app_worker().clone(),
                    clock(),
                    Arc::new(leave::calendar::LeaveCalendar),
                    None,
                ),
                access: Arc::new(RoleAccess),
                files: None,
            },
            JobOptions::default(),
        )
        .unwrap();
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("payslip-files-off"),
    )
    .unwrap();
    assert_eq!(worker.run_once().await.unwrap(), 1);
    let failed = payroll::run_operations::read(&w.module, &caller(&w.hr), queued.id)
        .await
        .unwrap();
    assert_eq!(failed.status, OperationStatus::Failed);
    assert_eq!(failed.error_code.as_deref(), Some("SERVICE_UNAVAILABLE"));
    w.db.drop_database().await;
}
