//! T-0244 slice 9 against a real PostgreSQL: the run summary PDF (export right, audited, any calculated run, another
//! company's run not found) and the trial run: made and calculated only before the first locked run of its legal
//! entity, exported like any run, never sent (in the service and in the database, migration 0104), no lock while it
//! exists, never counted by the month order of S5, its flag never
//! changes, its payslips never the employee's, and it can be deleted. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, ErrorCode, FakeClock, Money, PageRequest, TenantContext};
use payroll::Payroll;
use payroll::payslip_pdf::PayslipLanguage;
use payroll::runs::{
    EntryKind, PayrollRun, PayrollRunInput, RunEntriesInput, RunEntryInput, RunStatus,
};
use serde_json::Value;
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
    module: Payroll,
    /// Holds payroll.run.manage and payroll.run.export.
    hr: Principal,
    /// Reads payroll runs; no export right.
    officer: Principal,
    /// Linked to E1.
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

/// 11 March 2027: December 2026 to February 2027 are over, and nobody has a punch.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let role = async |role| member_with_role(db.migrator(), db.app_user(), tenant, role).await;
    role(DefaultRole::Owner).await;
    let hr = role(DefaultRole::HrAdmin).await;
    let officer = role(DefaultRole::HrOfficer).await;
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
    let mut ids = Vec::new();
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
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, $3, 0)",
        )
        .bind(t)
        .bind(id)
        .bind(wage)
        .execute(&mut *tx)
        .await
        .unwrap();
        ids.push(id);
    }
    people::directory::seed_user_link(&mut tx, ids[0], employee.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2027, 3, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    World {
        db,
        tenant,
        module,
        hr,
        officer,
        employee,
        entity,
    }
}

fn month(w: &World, month: &str) -> PayrollRunInput {
    PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.into(),
    }
}

async fn trial(w: &World, of: &str) -> Result<PayrollRun, AppError> {
    payroll::trial::create(&w.module, &caller(&w.hr), &meta(), &month(w, of)).await
}

async fn calculate(w: &World, run: Uuid) -> Result<PayrollRun, AppError> {
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run).await
}

/// A live run of `of`: calculated, sent, then approved as the decision job does it.
async fn approved(w: &World, of: &str) -> Uuid {
    let run = payroll::runs::create(&w.module, &caller(&w.hr), &meta(), &month(w, of))
        .await
        .unwrap()
        .id;
    calculate(w, run).await.unwrap();
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    run
}

async fn lock(w: &World, run: Uuid) -> Result<PayrollRun, AppError> {
    payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run).await
}

fn refused(error: &AppError, code: ErrorCode, field: &str, detail: &str) {
    assert_eq!(error.code, code, "{error:?}");
    assert_eq!(
        (
            error.details[0].field.as_str(),
            error.details[0].code.as_str()
        ),
        (field, detail),
        "{error:?}"
    );
}

/// `statement` on the run as the table owner (no column grant in the way, the triggers still run), rolled back:
/// the SQLSTATE of the refusal, or None when it went through.
async fn refused_by_sql(w: &World, statement: &'static str, run: Uuid) -> Option<String> {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let done = sqlx::query(statement).bind(run).execute(&mut *tx).await;
    tx.rollback().await.unwrap();
    match done {
        Ok(_) => None,
        Err(error) => Some(
            error
                .as_database_error()
                .and_then(|e| e.code())
                .unwrap_or_default()
                .into_owned(),
        ),
    }
}

async fn employee_id(w: &World, code: &str) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar("SELECT id FROM employees WHERE employee_code = $1")
        .bind(code)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    id
}

async fn audit_after(w: &World, run: Uuid, action: &str) -> Vec<Value> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE entity_id = $1 AND action = $2 ORDER BY occurred_at",
    )
    .bind(run)
    .bind(action)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows
}

#[tokio::test]
async fn a_trial_run_is_calculated_and_exported_never_sent_and_deleted() {
    let w = world().await;
    let run = trial(&w, "2027-01").await.unwrap();
    assert!(run.is_trial);
    assert_eq!(run.status, RunStatus::Draft);
    assert_eq!(
        audit_after(&w, run.id, "payroll.run.create").await[0]["is_trial"],
        true
    );
    // It takes the month: no second run of it, trial or live.
    let error = trial(&w, "2027-01").await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "month", "DUPLICATE");
    let error = payroll::runs::create(&w.module, &caller(&w.hr), &meta(), &month(&w, "2027-01"))
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "month", "DUPLICATE");
    // It takes no entries (#829 B1): they would go with it when it is deleted and never be paid.
    let e1 = employee_id(&w, "E1").await;
    let entry = RunEntryInput {
        employee_id: e1,
        kind: EntryKind::Deduction,
        code: None,
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(10_000)),
        overtime_minutes: None,
        days: None,
        note: Some("synthetic".into()),
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    };
    let error = payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run.id, &entry)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "TRIAL_RUN");
    let bulk = RunEntriesInput {
        employee_ids: vec![e1],
        kind: EntryKind::Deduction,
        code: None,
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(10_000)),
        overtime_minutes: None,
        days: None,
        note: Some("synthetic".into()),
        idempotency_key: None,
        reason: None,
        payment_way: None,
    };
    let error = payroll::runs::add_entries(&w.module, &caller(&w.hr), &meta(), run.id, &bulk)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "TRIAL_RUN");

    let calculated = calculate(&w, run.id).await.unwrap();
    assert_eq!(calculated.status, RunStatus::Calculated);
    assert!(calculated.is_trial);
    assert_eq!(calculated.employee_count, 2);

    // Exported like any run: the summary PDF says TRIAL, and the export is audited.
    let pdf = payroll::summary_pdf::pdf(
        &w.module,
        &caller(&w.hr),
        &meta(),
        run.id,
        PayslipLanguage::En,
    )
    .await
    .unwrap();
    assert!(pdf.bytes.starts_with(b"%PDF-"));
    assert_eq!(pdf.file_name, "payroll-summary-2027-01-trial.pdf");
    let exported = audit_after(&w, run.id, "payroll.run.export_summary").await;
    assert_eq!(exported.len(), 1);
    assert_eq!(exported[0]["format"], "PDF");
    assert_eq!(exported[0]["language"], "EN");
    assert_eq!(exported[0]["is_trial"], true);

    // Never sent: the service, then the database.
    let error = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run.id)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "TRIAL_RUN");
    for statement in [
        "UPDATE payroll_runs SET status = 'REVIEWED', reviewed_at = now() WHERE id = $1",
        "UPDATE payroll_runs SET reviewed_at = now() WHERE id = $1",
        "UPDATE payroll_runs SET is_trial = false WHERE id = $1",
    ] {
        assert_eq!(
            refused_by_sql(&w, statement, run.id).await.as_deref(),
            Some("23514"),
            "{statement}"
        );
    }
    // Anything else of an open run still changes.
    let open = "UPDATE payroll_runs SET needs_recalculation = true WHERE id = $1";
    assert_eq!(refused_by_sql(&w, open, run.id).await, None);
    // A live run never becomes a trial run.
    let live = payroll::runs::create(&w.module, &caller(&w.hr), &meta(), &month(&w, "2027-02"))
        .await
        .unwrap();
    let flip = "UPDATE payroll_runs SET is_trial = true WHERE id = $1";
    assert_eq!(
        refused_by_sql(&w, flip, live.id).await.as_deref(),
        Some("23514")
    );
    let stored = payroll::runs::get(&w.module, &caller(&w.hr), run.id)
        .await
        .unwrap();
    assert_eq!(
        (stored.status, stored.approval_request_id),
        (RunStatus::Calculated, None)
    );

    // The employee never sees its payslip.
    let page = PageRequest::new(None, None).unwrap();
    let own = payroll::payslips::list_own(&w.module, &caller(&w.employee), &page)
        .await
        .unwrap();
    assert!(own.items.is_empty());
    let error = payroll::payslips::get_own(&w.module, &caller(&w.employee), run.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // Deleted: the month is free for the live run (after the live February, which would come before it, goes too).
    for gone in [run.id, live.id] {
        payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), gone)
            .await
            .unwrap();
    }
    let live = payroll::runs::create(&w.module, &caller(&w.hr), &meta(), &month(&w, "2027-01"))
        .await
        .unwrap();
    assert!(!live.is_trial);
}

#[tokio::test]
async fn no_run_is_locked_while_a_trial_run_exists_and_no_trial_run_after_a_lock() {
    let w = world().await;
    // Made before the first lock; the live January before it is allowed (the month order ignores it).
    let early = trial(&w, "2027-02").await.unwrap();
    let january = approved(&w, "2027-01").await;
    // q821-2: the lock waits until the trial run is deleted, in the service and in the database.
    let error = lock(&w, january).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "run", "TRIAL_RUN_EXISTS");
    assert_eq!(
        (
            error.details[1].field.as_str(),
            error.details[1].code.as_str()
        ),
        ("trial_month:2027-02", "DRAFT")
    );
    let forced = "UPDATE payroll_runs SET status = 'LOCKED', locked_at = now() WHERE id = $1";
    assert_eq!(
        refused_by_sql(&w, forced, january).await.as_deref(),
        Some("23514")
    );
    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), early.id)
        .await
        .unwrap();
    assert_eq!(lock(&w, january).await.unwrap().status, RunStatus::Locked);
    // Now no new trial run, in the service and in the database.
    let error = trial(&w, "2027-03").await.unwrap_err();
    refused(
        &error,
        ErrorCode::Conflict,
        "legal_entity_id",
        "LIVE_RUN_LOCKED",
    );
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let inserted = sqlx::query(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, is_trial) \
         VALUES ($1, $2, DATE '2027-03-01', DATE '2027-03-31', true)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(
        inserted
            .as_database_error()
            .and_then(|e| e.code())
            .as_deref(),
        Some("23514")
    );
    tx.rollback().await.unwrap();
}

/// q821-1: the month order of S5 never counts a trial run, neither as the latest run nor as an earlier open one.
#[tokio::test]
async fn a_trial_run_does_not_block_the_live_months_around_it() {
    let w = world().await;
    let create = async |of: &str| {
        payroll::runs::create(&w.module, &caller(&w.hr), &meta(), &month(&w, of)).await
    };
    let trial_february = trial(&w, "2027-02").await.unwrap();
    calculate(&w, trial_february.id).await.unwrap();
    // Before it: not EARLIER_THAN_LATEST.
    let january = create("2027-01").await.unwrap();
    // After it: PREVIOUS_UNCLOSED names the open live January, never the trial February.
    let error = create("2027-03").await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "month", "PREVIOUS_UNCLOSED");
    assert_eq!(error.details[1].field, "previous_month:2027-01");
    // With January gone, an open trial February is no earlier unclosed month for March.
    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), january.id)
        .await
        .unwrap();
    let march = create("2027-03").await.unwrap();
    assert!(!march.is_trial);
}

#[tokio::test]
async fn the_summary_pdf_needs_the_export_right_and_a_calculated_run_of_the_company() {
    let w = world().await;
    let draft = payroll::runs::create(&w.module, &caller(&w.hr), &meta(), &month(&w, "2027-01"))
        .await
        .unwrap()
        .id;
    let pdf = async |who: &Principal, run: Uuid, language| {
        payroll::summary_pdf::pdf(&w.module, &caller(who), &meta(), run, language).await
    };
    let error = pdf(&w.hr, draft, PayslipLanguage::Ar).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "NOT_CALCULATED");
    calculate(&w, draft).await.unwrap();
    // A payroll reader without the export right, and an employee: 403.
    for who in [&w.officer, &w.employee] {
        let error = pdf(who, draft, PayslipLanguage::Ar).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    for language in [PayslipLanguage::Ar, PayslipLanguage::En] {
        let file = pdf(&w.hr, draft, language).await.unwrap();
        assert!(file.bytes.starts_with(b"%PDF-"));
        assert_eq!(file.file_name, "payroll-summary-2027-01.pdf");
    }
    assert_eq!(
        audit_after(&w, draft, "payroll.run.export_summary")
            .await
            .len(),
        2
    );
    // Another company's run, and an unknown one: 404.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = pdf(&stranger, draft, PayslipLanguage::Ar)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = pdf(&w.hr, Uuid::now_v7(), PayslipLanguage::Ar)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}
