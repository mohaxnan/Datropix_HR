//! T-0244 slice 2 against a real PostgreSQL: a locked run is reopened only by a holder of `payroll.run.reopen`
//! (no default role but the owner), with a reason, at the version that was read; it is CALCULATED again, its
//! payslips are no longer the employee's, it needs a new calculation and a new approval request (the approved one
//! stays), and the reopening is audited with the reason. A recorded payment, a corrected payslip, a later run that
//! was sent or a deduction the lock settled keeps it locked, in the service and in the database (migration 0097).
//! Another company's run is not found. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput, RequestStatus};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext};
use payroll::Payroll;
use payroll::payments::{SalaryPaymentInput, SalaryPaymentTarget};
use payroll::reopen::{PayrollRunReopenInput, ReopenedPayslip};
use payroll::runs::{PayrollRun, PayrollRunInput, RunStatus};
use serde_json::Value;
use uuid::Uuid;

/// T-0244 S5: `payroll::runs::create`, also behind an earlier month that is still open (409 PREVIOUS_UNCLOSED) or
/// before the latest month (409 EARLIER_THAN_LATEST). These tests need several open months at once, or build months
/// newest first, as a reopened month or the release before S5 leaves them; such a run is written as `runs::create`
/// writes it. Every other answer is passed on.
async fn create_run(
    module: &payroll::Payroll,
    by: &access::Caller<'_>,
    meta: &audit::RequestMeta,
    input: &payroll::runs::PayrollRunInput,
) -> Result<payroll::runs::PayrollRun, kernel::AppError> {
    match payroll::runs::create(module, by, meta, input).await {
        Err(error)
            if error.details.first().is_some_and(|detail| {
                detail.code == "PREVIOUS_UNCLOSED" || detail.code == "EARLIER_THAN_LATEST"
            }) =>
        {
            let tenant = by.principal.tenant;
            let mut tx = module.database().begin_tenant(&tenant).await.unwrap();
            let id: uuid::Uuid = sqlx::query_scalar(
                "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
                 SELECT $1, $2, m.d, (m.d + interval '1 month - 1 day')::date, $4 FROM (SELECT $3::date AS d) m RETURNING id",
            )
            .bind(*tenant.tenant_id.as_uuid())
            .bind(input.legal_entity_id)
            .bind(format!("{}-01", input.month))
            .bind(by.principal.membership_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            payroll::runs::get(module, by, id).await
        }
        other => other,
    }
}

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

const REASON: &str = "The housing allowance of January was entered twice.";

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    owner: Principal,
    /// Holds every payroll right of the default HR admin: not the reopening.
    hr: Principal,
    /// Linked to E1.
    employee: Principal,
    entity: Uuid,
    /// E1 (a bank account on file) and E2.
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

/// 11 March 2027: December 2026 to February 2027 are over, and nobody has a punch.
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
    // A bank account on file for E1: synthetic bytes, never a real number.
    sqlx::query(
        "UPDATE employees SET iban_enc = decode(repeat('00', 29), 'hex'), iban_bidx = decode(repeat('01', 32), 'hex') \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(t)
    .bind(people[0])
    .execute(&mut *tx)
    .await
    .unwrap();
    people::directory::seed_user_link(&mut tx, people[0], employee.membership_id)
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
    let run = create_run(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
        .id;
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    run
}

/// The approval decision job, as the worker runs it.
async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            payroll::decision::DECISION_JOB,
            payroll::decision::DecisionHandler,
            jobs::JobOptions::default(),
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
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("payroll-reopen-test"),
    )
    .unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

/// Sent by HR, approved by the owner through the company's chain, locked by HR. Returns the approval request.
async fn lock(w: &World, run: Uuid) -> Uuid {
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
    approval
}

async fn reopen(
    w: &World,
    who: &Principal,
    run: Uuid,
    reason: &str,
    expected: i32,
) -> Result<PayrollRun, AppError> {
    let input = PayrollRunReopenInput {
        reason: reason.to_owned(),
        expected_reopen_count: expected,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(who), &meta(), run, &input).await
}

async fn run_of(w: &World, run: Uuid) -> PayrollRun {
    payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap()
}

fn assert_conflict(error: &AppError, field: &str, code: &str) {
    assert_eq!(error.code, ErrorCode::Conflict, "{error:?}");
    assert_eq!(
        (
            error.details[0].field.as_str(),
            error.details[0].code.as_str()
        ),
        (field, code)
    );
}

/// The reopening exactly as the service writes it, straight in SQL as the api's role: the trigger must refuse it.
async fn assert_trigger_refuses(w: &World, run: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let refused = sqlx::query(
        "UPDATE payroll_runs SET status = 'CALCULATED', needs_recalculation = true, approved_at = NULL, \
         locked_at = NULL, locked_by_membership_id = NULL, reopen_count = reopen_count + 1, reopened_at = now() \
         WHERE id = $1",
    )
    .bind(run)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(
        refused
            .as_database_error()
            .and_then(|e| e.code())
            .as_deref(),
        Some("23514")
    );
    tx.rollback().await.unwrap();
}

async fn copies(w: &World, run: Uuid, reopen_count: i32) -> Vec<ReopenedPayslip> {
    let page = PageRequest::new(None, None).unwrap();
    payroll::reopen::reopened_payslips(&w.module, &caller(&w.hr), run, reopen_count, &page)
        .await
        .unwrap()
        .items
}

async fn slips(w: &World, run: Uuid) -> Vec<payroll::payslips::Payslip> {
    let page = PageRequest::new(None, None).unwrap();
    payroll::payslips::list(&w.module, &caller(&w.hr), run, &page)
        .await
        .unwrap()
        .items
}

async fn own_payslips(w: &World) -> usize {
    let page = PageRequest::new(None, None).unwrap();
    payroll::payslips::list_own(&w.module, &caller(&w.employee), &page)
        .await
        .unwrap()
        .items
        .len()
}

#[tokio::test]
async fn a_locked_run_is_reopened_by_its_own_right_and_approved_again() {
    let w = world().await;
    let run = calculated(&w, "2027-01").await;
    let first_approval = lock(&w, run).await;
    assert_eq!(own_payslips(&w).await, 1);

    // HR may lock, not reopen: 403, and nothing changes.
    let error = reopen(&w, &w.hr, run, REASON, 0).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert_eq!(run_of(&w, run).await.status, RunStatus::Locked);
    // A reason of 10 to 500 characters, at the version read.
    let error = reopen(&w, &w.owner, run, "  too short ", 0)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(error.details[0].field, "reason");
    let error = reopen(&w, &w.owner, run, &"x".repeat(501), 0)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    // s776-5: blanks are no reason.
    let error = reopen(&w, &w.owner, run, &" ".repeat(12), 0)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    let error = reopen(&w, &w.owner, run, REASON, 1).await.unwrap_err();
    assert_conflict(&error, "expected_reopen_count", "STALE_VERSION");
    assert_eq!(run_of(&w, run).await.status, RunStatus::Locked);

    let locked_slips = slips(&w, run).await;
    assert!(copies(&w, run, 1).await.is_empty());
    let reopened = reopen(&w, &w.owner, run, REASON, 0).await.unwrap();
    assert_eq!(reopened.status, RunStatus::Calculated);
    assert!(reopened.needs_recalculation);
    assert_eq!(reopened.reopen_count, 1);
    assert!(reopened.reopened_at.is_some());
    assert_eq!((reopened.locked_at, reopened.approved_at), (None, None));
    assert!(reopened.payment.is_none());
    assert_eq!(reopened.approval_request_id, Some(first_approval));
    // Its payslips are not the employee's while it is open.
    assert_eq!(own_payslips(&w).await, 0);
    // d776-2: the approved version is kept, payslip by payslip.
    let kept = copies(&w, run, 1).await;
    assert_eq!(kept.len(), locked_slips.len());
    for (copy, slip) in kept.iter().zip(&locked_slips) {
        assert_eq!(
            (
                copy.employee_id,
                copy.net_amount,
                copy.gross_amount,
                &copy.lines
            ),
            (
                slip.employee_id,
                slip.net_amount,
                slip.gross_amount,
                &slip.lines
            )
        );
        assert_eq!(copy.approval_request_id, Some(first_approval));
        assert_eq!(copy.reopen_count, 1);
    }
    // Once only.
    let error = reopen(&w, &w.owner, run, REASON, 1).await.unwrap_err();
    assert_conflict(&error, "status", "RUN_NOT_LOCKED");

    // Audited with before, after and the reason.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<(Option<Value>, Option<Value>)> = sqlx::query_as(
        "SELECT before_data, after_data FROM audit_events \
         WHERE entity_id = $1 AND action = 'payroll.run.reopen'",
    )
    .bind(run)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(rows.len(), 1);
    let (before, after) = (rows[0].0.clone().unwrap(), rows[0].1.clone().unwrap());
    assert_eq!(before["status"], "LOCKED");
    assert_eq!(after["status"], "CALCULATED");
    assert_eq!(after["reason"], "REOPENED_BY_HAND");
    assert_eq!(after["written_reason"], REASON);
    assert_eq!(after["reopen_count"], 1);
    assert_eq!(after["payslips_copied"], 2);

    // Not sent as it is: calculated again first, then a new approval request; the approved one stays.
    let error = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap_err();
    assert_conflict(&error, "run", "ENTRIES_CHANGED");
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let second_approval = lock(&w, run).await;
    assert_ne!(second_approval, first_approval);
    let old = approvals::requests::get(
        &w.module.attendance.approvals,
        &caller(&w.owner),
        first_approval,
    )
    .await
    .unwrap();
    assert_eq!(old.request.status, RequestStatus::Approved);
    let locked = run_of(&w, run).await;
    assert_eq!((locked.status, locked.reopen_count), (RunStatus::Locked, 1));
    assert!(locked.payment.is_some(), "payments are tracked again");
    assert_eq!(
        copies(&w, run, 1).await,
        kept,
        "the copy outlives the new calculation"
    );
    assert_eq!(own_payslips(&w).await, 1);

    w.db.drop_database().await;
}

#[tokio::test]
async fn a_recorded_payment_keeps_the_run_locked_also_in_the_database() {
    let w = world().await;
    let run = calculated(&w, "2027-01").await;
    lock(&w, run).await;
    let payslip = payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[0])
        .await
        .unwrap();
    let payment = SalaryPaymentInput {
        payslips: vec![SalaryPaymentTarget {
            payslip_id: payslip.id,
            expected_version: 0,
        }],
        paid_on: CivilDate::from_ymd(2027, 1, 30).unwrap(),
        method: loans::loans::PayoutMethod::BankTransfer,
        reference: Some("SYN-1".into()),
        method_reason: None,
        note: None,
        idempotency_key: Uuid::now_v7(),
    };
    payroll::payments::record(&w.module, &caller(&w.owner), &meta(), run, &payment)
        .await
        .unwrap();
    let error = reopen(&w, &w.owner, run, REASON, 0).await.unwrap_err();
    assert_conflict(&error, "run", "RUN_HAS_PAYMENTS");
    assert_trigger_refuses(&w, run).await;
    assert_eq!(run_of(&w, run).await.status, RunStatus::Locked);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_corrected_payslip_keeps_the_run_locked_also_in_the_database() {
    let w = world().await;
    let run = calculated(&w, "2027-01").await;
    lock(&w, run).await;
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO payroll_payslip_corrections (tenant_id, run_id, employee_id, seq, wrong_lines, right_lines, \
         net_difference, employer_difference, reason, created_by_membership_id) \
         VALUES ($1, $2, $3, 1, '[]', '[]', 0, 0, 'Synthetic correction', $4)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(run)
    .bind(w.people[1])
    .bind(w.owner.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let error = reopen(&w, &w.owner, run, REASON, 0).await.unwrap_err();
    assert_conflict(&error, "run", "RUN_HAS_CORRECTIONS");
    assert_trigger_refuses(&w, run).await;
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_later_sent_run_keeps_it_locked_and_a_later_open_run_is_calculated_again() {
    let w = world().await;
    let december = calculated(&w, "2026-12").await;
    lock(&w, december).await;
    let january = calculated(&w, "2027-01").await;
    assert!(!run_of(&w, january).await.needs_recalculation);
    // January is open: December may be reopened, and January asks for a new calculation.
    reopen(&w, &w.owner, december, REASON, 0).await.unwrap();
    assert!(run_of(&w, january).await.needs_recalculation);
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), december)
        .await
        .unwrap();
    lock(&w, december).await;
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), january)
        .await
        .unwrap();
    // January was sent: December stays locked.
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), january)
        .await
        .unwrap();
    let error = reopen(&w, &w.owner, december, REASON, 1).await.unwrap_err();
    assert_conflict(&error, "run", "LATER_RUN_SENT");
    assert_trigger_refuses(&w, december).await;
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_deduction_the_lock_settled_keeps_the_run_locked_also_in_the_database() {
    let w = world().await;
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    for statement in [
        "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
         VALUES ($1, $2, 'LOAN', 30000, 1, DATE '2027-01-01')",
        "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
         SELECT l.tenant_id, l.id, 1, DATE '2027-01-01', 30000 FROM loans l \
         WHERE l.tenant_id = $1 AND l.employee_id = $2",
        "UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE tenant_id = $1 AND employee_id = $2",
        "UPDATE loans SET disbursed_on = DATE '2026-12-20', disbursement_method = 'CASH', \
         disbursement_recorded_at = now() WHERE tenant_id = $1 AND employee_id = $2",
    ] {
        sqlx::query(statement)
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(w.people[1])
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let run = calculated(&w, "2027-01").await;
    lock(&w, run).await;
    let payslip = payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[1])
        .await
        .unwrap();
    assert!(
        payslip
            .lines
            .iter()
            .any(|line| line.code == "LOAN_INSTALLMENT" && line.amount == 30_000),
        "the lock deducted the installment"
    );
    let error = reopen(&w, &w.owner, run, REASON, 0).await.unwrap_err();
    assert_conflict(&error, "run", "RUN_SETTLED_DEDUCTIONS");
    assert_trigger_refuses(&w, run).await;
    w.db.drop_database().await;
}

#[tokio::test]
async fn another_company_never_reopens_the_run_and_a_locked_run_changes_no_other_way() {
    let w = world().await;
    let run = calculated(&w, "2027-01").await;
    lock(&w, run).await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = reopen(&w, &stranger, run, REASON, 0).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = reopen(&w, &w.owner, Uuid::now_v7(), REASON, 0)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(run_of(&w, run).await.status, RunStatus::Locked);

    // The trigger: any other change of a locked run, a reopening that does not count itself, or a count on an open run.
    let open = calculated(&w, "2027-02").await;
    for (target, statement) in [
        (
            run,
            "UPDATE payroll_runs SET net_total = net_total + 1 WHERE id = $1",
        ),
        (
            run,
            "UPDATE payroll_runs SET status = 'CALCULATED', needs_recalculation = true, approved_at = NULL, \
             locked_at = NULL, locked_by_membership_id = NULL WHERE id = $1",
        ),
        (
            run,
            "UPDATE payroll_runs SET status = 'CALCULATED', needs_recalculation = true, approved_at = NULL, \
             locked_at = NULL, locked_by_membership_id = NULL, reopen_count = 1, reopened_at = now(), \
             net_total = net_total + 1 WHERE id = $1",
        ),
        (
            open,
            "UPDATE payroll_runs SET reopen_count = 1, reopened_at = now() WHERE id = $1",
        ),
    ] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let refused = sqlx::query(statement)
            .bind(target)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert_eq!(
            refused
                .as_database_error()
                .and_then(|e| e.code())
                .as_deref(),
            Some("23514"),
            "{statement}"
        );
        tx.rollback().await.unwrap();
    }
    w.db.drop_database().await;
}

/// s776-1: a later month sent while the reopening waits for its row is seen as sent.
#[tokio::test]
async fn a_later_run_sent_meanwhile_keeps_the_run_locked() {
    let w = world().await;
    let december = calculated(&w, "2026-12").await;
    lock(&w, december).await;
    let january = calculated(&w, "2027-01").await;
    // The sending of January, as its transaction holds the row until it commits.
    let mut sending = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'REVIEWED', reviewed_at = now() WHERE id = $1")
        .bind(january)
        .execute(&mut *sending)
        .await
        .unwrap();
    let (reopened, ()) = tokio::join!(reopen(&w, &w.owner, december, REASON, 0), async {
        let admin = w.db.admin_pool().await;
        for _ in 0..400 {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity WHERE datname = $1 AND wait_event_type = 'Lock'",
            )
            .bind(w.db.name())
            .fetch_one(&admin)
            .await
            .unwrap();
            if waiting >= 1 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        admin.close().await;
        sending.commit().await.unwrap();
    });
    assert_conflict(&reopened.unwrap_err(), "run", "LATER_RUN_SENT");
    assert_eq!(run_of(&w, december).await.status, RunStatus::Locked);
    w.db.drop_database().await;
}

/// d776-5: after the bank file was exported, only a request that says so reopens the run.
#[tokio::test]
async fn a_run_with_an_exported_bank_file_is_reopened_only_knowingly() {
    let w = world().await;
    let run = calculated(&w, "2027-01").await;
    lock(&w, run).await;
    // The export records itself on the locked run (the one change the trigger lets through).
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET wps_exported_at = now() WHERE id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(run_of(&w, run).await.wps_exported_at.is_some());
    let error = reopen(&w, &w.owner, run, REASON, 0).await.unwrap_err();
    assert_conflict(&error, "acknowledge_bank_file", "BANK_FILE_EXPORTED");
    assert_eq!(run_of(&w, run).await.status, RunStatus::Locked);
    let knowingly = PayrollRunReopenInput {
        reason: "Reopened; the exported bank file was not sent to the bank.".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: true,
    };
    let reopened = payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), run, &knowingly)
        .await
        .unwrap();
    assert_eq!(reopened.status, RunStatus::Calculated);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let after: Value = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE entity_id = $1 AND action = 'payroll.run.reopen'",
    )
    .bind(run)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(after["bank_file_acknowledged"], true);
    // Only a locked run records an export.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let refused = sqlx::query("UPDATE payroll_runs SET wps_exported_at = now() WHERE id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        refused
            .as_database_error()
            .and_then(|e| e.code())
            .as_deref(),
        Some("23514")
    );
    tx.rollback().await.unwrap();
    w.db.drop_database().await;
}

/// s776-5: the right works without the owner role, given to a role of the company's own.
#[tokio::test]
async fn a_member_given_the_right_reopens_without_being_owner() {
    let w = world().await;
    let run = calculated(&w, "2027-01").await;
    lock(&w, run).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let role_id: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, 'run_reopener', 'دور', 'Custom') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for code in ["payroll.run.read", "payroll.run.reopen"] {
        sqlx::query(
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(role_id)
        .bind(code)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let reopener = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("run_reopener", DataScope::All)],
    )
    .await;
    let reopened = reopen(&w, &reopener, run, REASON, 0).await.unwrap();
    assert_eq!(
        (reopened.status, reopened.reopen_count),
        (RunStatus::Calculated, 1)
    );
    w.db.drop_database().await;
}

// --- T-0244 S4 follow-ups: the reopening queued with an Idempotency-Key -----------------------------------------

/// The worker of the queued run actions (app_worker, the real handler), retries without waiting.
fn action_worker(w: &World) -> Worker {
    let handler = payroll::run_operations::RunActionHandler {
        module: Payroll::new(
            w.db.app_worker().clone(),
            Arc::new(FakeClock::new(
                Utc.with_ymd_and_hms(2027, 3, 11, 9, 0, 0).unwrap(),
            )),
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        ),
        access: Arc::new(RoleAccess),
    };
    let options = jobs::JobOptions {
        backoff: jobs::Backoff {
            base: std::time::Duration::from_millis(1),
            max: std::time::Duration::from_millis(1),
        },
        timeout: std::time::Duration::from_secs(120),
    };
    let mut registry = JobRegistry::new();
    for action in payroll::run_operations::RunAction::ALL {
        registry
            .register_job(action.kind(), handler.clone(), options)
            .unwrap();
    }
    Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("payroll-reopen-queued-test"),
    )
    .unwrap()
}

/// Runs every due job of the worker: the reopen job and the outbox dispatch that a lock or a reopening queues.
async fn run_all(worker: &Worker) -> usize {
    let mut ran = 0;
    for _ in 0..10 {
        let claimed = worker.run_once().await.unwrap();
        if claimed == 0 {
            assert!(ran > 0, "a job ran");
            return ran;
        }
        ran += claimed;
    }
    panic!("the queue did not drain");
}

async fn queue_reopen(
    w: &World,
    who: &Principal,
    run: Uuid,
    key: Uuid,
    reason: &str,
    expected: i32,
) -> Result<payroll::run_operations::Operation, AppError> {
    let input = PayrollRunReopenInput {
        reason: reason.to_owned(),
        expected_reopen_count: expected,
        acknowledge_bank_file: false,
    };
    payroll::run_operations::start_reopen(&w.module, &caller(who), &meta(), run, key, &input).await
}

async fn audit_rows(w: &World, run: Uuid, action: &str) -> Vec<(Uuid, Value)> {
    let admin = w.db.admin_pool().await;
    let rows = sqlx::query_as(
        "SELECT actor_membership_id, after_data FROM audit_events WHERE entity_id = $1 AND action = $2 \
         ORDER BY occurred_at",
    )
    .bind(run)
    .bind(action)
    .fetch_all(&admin)
    .await
    .unwrap();
    admin.close().await;
    rows
}

/// The right and the reason are checked before anything is queued; the written reason goes to the audit entry of the
/// request (once, also when the key comes again with another reason), never to the operation; the worker reopens
/// once, as the member who asked (it holds the column right of 0107), and its audit entry names the operation.
#[tokio::test]
async fn a_queued_reopening_runs_once_with_its_reason_in_the_audit_only() {
    use payroll::run_operations::OperationStatus;
    let w = world().await;
    let run = calculated(&w, "2027-01").await;
    lock(&w, run).await;
    let key = Uuid::now_v7();

    let error = queue_reopen(&w, &w.hr, run, key, REASON, 0)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = queue_reopen(&w, &w.owner, run, key, " too short ", 0)
        .await
        .unwrap_err();
    assert_eq!(
        (error.code, error.details[0].field.as_str()),
        (ErrorCode::ValidationFailed, "reason")
    );
    let error = queue_reopen(&w, &w.owner, Uuid::now_v7(), key, REASON, 0)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    let queued = queue_reopen(&w, &w.owner, run, key, REASON, 0)
        .await
        .unwrap();
    assert_eq!(
        (queued.kind.as_str(), queued.status),
        ("payroll.run.reopen", OperationStatus::Queued)
    );
    assert!(
        !queued.request.to_string().contains("housing"),
        "no reason in the queue"
    );
    let again = queue_reopen(&w, &w.owner, run, key, "Another reason, written later.", 0)
        .await
        .unwrap();
    assert_eq!(again.id, queued.id);
    let other_terms = queue_reopen(&w, &w.owner, run, key, REASON, 1)
        .await
        .unwrap_err();
    assert_eq!(
        other_terms.details[0].code,
        payroll::run_operations::IDEMPOTENCY_KEY_REUSED
    );
    let requested = audit_rows(&w, run, "payroll.run.reopen_requested").await;
    assert_eq!(requested.len(), 1, "one audit entry of the request");
    assert_eq!(requested[0].0, w.owner.membership_id);
    assert_eq!(requested[0].1["written_reason"], REASON);
    assert_eq!(requested[0].1["operation_id"], queued.id.to_string());
    assert_eq!(
        run_of(&w, run).await.status,
        RunStatus::Locked,
        "nothing ran in the request"
    );

    let worker = action_worker(&w);
    run_all(&worker).await;
    let done = payroll::run_operations::read(&w.module, &caller(&w.owner), queued.id)
        .await
        .unwrap();
    assert_eq!(
        done.status,
        OperationStatus::Succeeded,
        "{:?}",
        done.error_details
    );
    assert_eq!(done.outcome.as_deref(), Some("CALCULATED"));
    let reopened = run_of(&w, run).await;
    assert_eq!(
        (reopened.status, reopened.reopen_count),
        (RunStatus::Calculated, 1)
    );
    let reopenings = audit_rows(&w, run, "payroll.run.reopen").await;
    assert_eq!(reopenings.len(), 1);
    assert_eq!(
        reopenings[0].0, w.owner.membership_id,
        "as the member who asked"
    );
    assert_eq!(
        reopenings[0].1["reason_asked_with_operation"],
        queued.id.to_string()
    );
    assert!(reopenings[0].1.get("written_reason").is_none());
    assert_eq!(
        copies(&w, run, 1).await.len(),
        2,
        "the locked version is kept"
    );

    assert_eq!(worker.run_once().await.unwrap(), 0, "no second job");
    let same = queue_reopen(&w, &w.owner, run, key, REASON, 0)
        .await
        .unwrap();
    assert_eq!(same.status, OperationStatus::Succeeded);
    assert_eq!(audit_rows(&w, run, "payroll.run.reopen").await.len(), 1);
    w.db.drop_database().await;
}

/// The guards are the reopening's own: a stale version and a run that is not locked are the operation's result, and
/// the run stays as it was.
#[tokio::test]
async fn a_queued_reopening_keeps_every_guard_of_the_reopening() {
    use payroll::run_operations::OperationStatus;
    let w = world().await;
    let run = calculated(&w, "2027-01").await;
    let worker = action_worker(&w);

    let open = queue_reopen(&w, &w.owner, run, Uuid::now_v7(), REASON, 0)
        .await
        .unwrap();
    run_all(&worker).await;
    let failed = payroll::run_operations::read(&w.module, &caller(&w.owner), open.id)
        .await
        .unwrap();
    assert_eq!(failed.status, OperationStatus::Failed);
    assert_eq!(failed.error_code.as_deref(), Some("CONFLICT"));
    assert_eq!(
        (
            failed.error_details[0].field.as_str(),
            failed.error_details[0].code.as_str()
        ),
        ("status", "RUN_NOT_LOCKED")
    );

    lock(&w, run).await;
    let stale = queue_reopen(&w, &w.owner, run, Uuid::now_v7(), REASON, 3)
        .await
        .unwrap();
    run_all(&worker).await;
    let failed = payroll::run_operations::read(&w.module, &caller(&w.owner), stale.id)
        .await
        .unwrap();
    assert_eq!(failed.status, OperationStatus::Failed);
    assert_eq!(
        (
            failed.error_details[0].field.as_str(),
            failed.error_details[0].code.as_str()
        ),
        ("expected_reopen_count", "STALE_VERSION")
    );
    let unchanged = run_of(&w, run).await;
    assert_eq!(
        (unchanged.status, unchanged.reopen_count),
        (RunStatus::Locked, 0)
    );
    assert!(audit_rows(&w, run, "payroll.run.reopen").await.is_empty());
    w.db.drop_database().await;
}
