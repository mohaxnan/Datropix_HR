//! T-0122 loans + end of service against a real PostgreSQL (TestDb), end to end: an employee
//! requests a loan, HR requests an advance on behalf → approvals → worker job → ACTIVE; the
//! December payroll run deducts the due installments (held by the run), HR settles the rest
//! early, the run is approved and locked → installments DEDUCTED, loans COMPLETED. Then an
//! end-of-service DRAFT (resignation under 2 years = no award, leave encashment, outstanding loan
//! deducted), recalculation, submit → reject → DRAFT, submit → confirm → loans settled by EOS,
//! the document data, database-level freezing, the rules as data, permissions and tenant
//! isolation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::Approvals;
use approvals::requests::{Decision, DecisionInput, RequestStatus};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use eos::Eos;
use eos::rules::{EosRules, TerminationType, WageComponent, default_rules};
use eos::settlement_list::SettlementFilter;
use eos::settlement_payments::{self, SettlementPaymentInput};
use eos::settlements::{
    EosRulesInput, EosRulesVersion, RecalculateInput, SettlementInput, SettlementStatus,
};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, PageRequest, TenantContext};
use loans::Loans;
use loans::loans::PayoutMethod;
use loans::loans::{CompletedVia, InstallmentStatus, LoanFilter, LoanInput, LoanKind, LoanStatus};
use payroll::Payroll;
use payroll::runs::{PayrollRunInput, RunStatus};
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
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    attendance::PERMISSIONS,
    payroll::PERMISSIONS,
    loans::PERMISSIONS,
    eos::PERMISSIONS,
]);

struct World {
    db: TestDb,
    tenant: TenantContext,
    loans: Loans,
    eos: Eos,
    payroll: Payroll,
    owner: Principal,
    hr: Principal,
    officer: Principal,
    staff: Principal,
    entity: Uuid,
    /// Hired 2020-01-01, linked to `staff`.
    senior: Uuid,
    /// Hired 2025-06-01.
    junior: Uuid,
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

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let officer =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrOfficer).await;
    let staff = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة تجريبية', 'Synthetic Co') \
         RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // The month is paid from live attendance: the confirmed sheet has its own tests (T-0149).
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    let employee = |code: &'static str, hire: &'static str| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'EGY', 'MALE', $3::date, $4) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(hire)
        .bind(entity)
    };
    let senior = employee("SAU01", "2020-01-01")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let junior = employee("SAU02", "2025-06-01")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    for (id, start, basic, housing, other) in [
        (senior, "2020-01-01", 1_000_000i64, 250_000i64, 50_000i64),
        (junior, "2025-06-01", 800_000, 200_000, 0),
    ] {
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance, other_allowances) VALUES ($1, $2, 'INDEFINITE', $3::date, 40, $4, $5, $6)",
        )
        .bind(t)
        .bind(id)
        .bind(start)
        .bind(basic)
        .bind(housing)
        .bind(other)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    people::directory::seed_user_link(&mut tx, senior, staff.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    World {
        loans: Loans::new(db.app_user().clone(), clock.clone()),
        eos: Eos::new(db.app_user().clone(), clock.clone()),
        payroll: Payroll::new(
            db.app_user().clone(),
            clock,
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        ),
        db,
        tenant,
        owner,
        hr,
        officer,
        staff,
        entity,
        senior,
        junior,
    }
}

async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            payroll::decision::DECISION_JOB,
            payroll::decision::DecisionHandler,
            jobs::JobOptions::default(),
        )
        .unwrap();
    registry
        .register_job(
            loans::decision::DECISION_JOB,
            loans::decision::DecisionHandler::new(Arc::new(payroll::time_locks::LockedMonths)),
            jobs::JobOptions::default(),
        )
        .unwrap();
    registry
        .register_job(
            eos::decision::DECISION_JOB,
            eos::decision::DecisionHandler {
                module: w.eos.clone(),
            },
            jobs::JobOptions::default(),
        )
        .unwrap();
    for kind in [
        payroll::decision::DECISION_JOB,
        loans::decision::DECISION_JOB,
        eos::decision::DECISION_JOB,
    ] {
        for event in [
            approvals::REQUEST_APPROVED,
            approvals::REQUEST_REJECTED,
            approvals::REQUEST_CANCELLED,
        ] {
            registry
                .subscribe(event, kind.clone(), Retry::UpTo(3))
                .unwrap();
        }
    }
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("eos-loans-test"),
    )
    .unwrap();
    for _ in 0..30 {
        if worker.run_once().await.unwrap() == 0 {
            break;
        }
    }
}

/// Decides `request` until it leaves IN_APPROVAL, by whichever of `deciders` may decide the step.
async fn decide_all(
    engine: &Approvals,
    w: &World,
    request: Uuid,
    decision: Decision,
    deciders: &[&Principal],
) {
    for _ in 0..4 {
        let detail = approvals::requests::get(engine, &caller(&w.owner), request)
            .await
            .unwrap();
        if detail.request.status != RequestStatus::InApproval {
            return;
        }
        let mut decided = false;
        for principal in deciders {
            let result = approvals::requests::decide(
                engine,
                &caller(principal),
                &meta(),
                request,
                &DecisionInput {
                    decision,
                    activation: detail.request.activation,
                    comment: None,
                },
            )
            .await;
            if result.is_ok() {
                decided = true;
                break;
            }
        }
        assert!(decided, "nobody could decide the step");
    }
}

async fn payslip_line(w: &World, run: Uuid, employee: Uuid, code: &str) -> Option<i64> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let lines: serde_json::Value = sqlx::query_scalar(
        "SELECT lines FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 AND employee_id = $3",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(run)
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    lines
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["code"] == code)
        .map(|l| l["amount"].as_i64().unwrap())
}

fn loan_input(employee: Option<Uuid>, kind: LoanKind, principal: i64, count: i32) -> LoanInput {
    LoanInput {
        employee_id: employee,
        kind,
        loan_type_id: None,
        principal: Money::from_halalas(principal),
        installment_count: Some(count),
        monthly_amount: None,
        first_month: "2026-12".to_owned(),
        note: Some("synthetic".to_owned()),
        guarantor_names: None,
        consent: None,
        payout_way: None,
        payout_due_on: None,
        file_ids: Vec::new(),
        idempotency_key: None,
    }
}

/// T-0154: payroll and end of service deduct a loan only once its payment to the employee is
/// recorded (written as `/disburse` does; the API path is tested in crates/loans).
async fn pay_out(w: &World, loan: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE loans SET disbursed_on = DATE '2026-11-30', disbursement_method = 'CASH', \
         disbursement_recorded_at = now() WHERE id = $1",
    )
    .bind(loan)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn loans_payroll_and_end_of_service_end_to_end() {
    let w = world().await;
    let (owner, hr, officer, staff) = (
        caller(&w.owner),
        caller(&w.hr),
        caller(&w.officer),
        caller(&w.staff),
    );
    let engine = &w.loans.approvals;

    // --- loans: request, validation, scope ------------------------------------------------------
    let loan = loans::loans::request(
        &w.loans,
        &staff,
        &meta(),
        &loan_input(None, LoanKind::Loan, 1_200_000, 3),
    )
    .await
    .unwrap();
    assert_eq!(loan.employee_id, w.senior);
    assert_eq!(loan.status, LoanStatus::Pending);
    assert_eq!(loan.outstanding.halalas(), 0);
    let amounts: Vec<i64> = loan
        .installments
        .iter()
        .map(|i| i.amount.halalas())
        .collect();
    assert_eq!(amounts, vec![400_000, 400_000, 400_000]);
    assert_eq!(loan.installments[2].due_month, "2027-02");

    let mut past = loan_input(None, LoanKind::Loan, 100_000, 1);
    past.first_month = "2026-11".to_owned();
    let error = loans::loans::request(&w.loans, &staff, &meta(), &past)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    // Staff: own loans only; on behalf is HR's.
    let error = loans::loans::request(
        &w.loans,
        &staff,
        &meta(),
        &loan_input(Some(w.junior), LoanKind::Advance, 100_000, 1),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let page = PageRequest::new(None, None).unwrap();
    let error = loans::loans::list(&w.loans, &staff, LoanFilter::default(), &page)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let mine = loans::loans::list(
        &w.loans,
        &staff,
        LoanFilter {
            employee_id: Some(w.senior),
            ..LoanFilter::default()
        },
        &page,
    )
    .await
    .unwrap();
    assert_eq!(mine.items.len(), 1);

    // Approved (missing manager → HR admin; HR then OWNER) → the job makes it ACTIVE.
    decide_all(
        engine,
        &w,
        loan.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.hr, &w.owner],
    )
    .await;
    drain(&w).await;
    let loan = loans::loans::get(&w.loans, &staff, loan.id).await.unwrap();
    assert_eq!(loan.status, LoanStatus::Active);
    // Not paid out yet: nothing is owed, the amount is its own figure (T-0193).
    assert_eq!(loan.outstanding.halalas(), 0);
    assert_eq!(
        loan.awaiting_payout_amount.map(Money::halalas),
        Some(1_200_000)
    );

    // HR asks an advance for the junior; the owner approves; a rejected one closes its schedule.
    let advance = loans::loans::request(
        &w.loans,
        &hr,
        &meta(),
        &loan_input(Some(w.junior), LoanKind::Advance, 300_000, 1),
    )
    .await
    .unwrap();
    let refused = loans::loans::request(
        &w.loans,
        &hr,
        &meta(),
        &loan_input(Some(w.junior), LoanKind::Loan, 900_000, 9),
    )
    .await
    .unwrap();
    decide_all(
        engine,
        &w,
        advance.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.owner],
    )
    .await;
    decide_all(
        engine,
        &w,
        refused.approval_request_id.unwrap(),
        Decision::Reject,
        &[&w.owner],
    )
    .await;
    drain(&w).await;
    let refused = loans::loans::get(&w.loans, &hr, refused.id).await.unwrap();
    assert_eq!(refused.status, LoanStatus::Rejected);
    assert!(
        refused
            .installments
            .iter()
            .all(|i| i.status == InstallmentStatus::Cancelled)
    );

    pay_out(&w, loan.id).await;
    pay_out(&w, advance.id).await;

    // --- payroll: the December run deducts the due installments ---------------------------------
    let run = create_run(
        &w.payroll,
        &hr,
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: "2026-12".to_owned(),
        },
    )
    .await
    .unwrap();
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), run.id)
        .await
        .unwrap();
    assert_eq!(
        payslip_line(&w, run.id, w.senior, "LOAN_INSTALLMENT").await,
        Some(400_000)
    );
    assert_eq!(
        payslip_line(&w, run.id, w.junior, "ADVANCE_RECOVERY").await,
        Some(300_000)
    );
    let held = loans::loans::get(&w.loans, &hr, loan.id).await.unwrap();
    assert_eq!(held.installments[0].payroll_run_id, Some(run.id));

    // Early settlement: the two later installments; the first stays with the run.
    let error = loans::loans::settle_early(&w.loans, &officer, &meta(), loan.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let settled = loans::loans::settle_early(&w.loans, &hr, &meta(), loan.id)
        .await
        .unwrap();
    assert_eq!(settled.settled_amount.halalas(), 800_000);
    assert_eq!(settled.left_in_payroll.halalas(), 400_000);
    assert_eq!(settled.loan.status, LoanStatus::Active);
    let error = loans::loans::settle_early(&w.loans, &hr, &meta(), loan.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);

    // Re-calculation holds the same installment again; review → owner approves → lock.
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), run.id)
        .await
        .unwrap();
    assert_eq!(
        payslip_line(&w, run.id, w.senior, "LOAN_INSTALLMENT").await,
        Some(400_000)
    );
    let reviewed = payroll::runs::review(&w.payroll, &hr, &meta(), run.id)
        .await
        .unwrap();
    decide_all(
        &w.payroll.attendance.approvals,
        &w,
        reviewed.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.owner],
    )
    .await;
    drain(&w).await;
    let locked = payroll::runs::lock(&w.payroll, &hr, &meta(), run.id)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
    let loan = loans::loans::get(&w.loans, &hr, loan.id).await.unwrap();
    assert_eq!(loan.status, LoanStatus::Completed);
    assert_eq!(loan.completed_via, Some(CompletedVia::Payroll));
    assert_eq!(loan.repaid.halalas(), 1_200_000);
    assert_eq!(loan.installments[0].status, InstallmentStatus::Deducted);
    assert_eq!(loan.installments[1].status, InstallmentStatus::Settled);
    let advance = loans::loans::get(&w.loans, &hr, advance.id).await.unwrap();
    assert_eq!(advance.status, LoanStatus::Completed);

    // --- end of service --------------------------------------------------------------------------
    // The junior has one more loan, 500 SAR × 5 from January (nothing held by a run).
    let mut later = loan_input(Some(w.junior), LoanKind::Loan, 500_000, 5);
    later.first_month = "2027-01".to_owned();
    let later = loans::loans::request(&w.loans, &hr, &meta(), &later)
        .await
        .unwrap();
    decide_all(
        engine,
        &w,
        later.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.owner],
    )
    .await;
    drain(&w).await;
    pay_out(&w, later.id).await;

    let input = SettlementInput {
        employee_id: w.junior,
        termination_type: TerminationType::Resignation,
        last_working_day: CivilDate::from_naive(date(2026, 12, 31)),
        note: None,
    };
    let error = eos::settlements::create(&w.eos, &officer, &meta(), &input)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let draft = eos::settlements::create(&w.eos, &hr, &meta(), &input)
        .await
        .unwrap();
    assert_eq!(draft.status, SettlementStatus::Draft);
    // 2025-06-01 … 2026-12-31 = 579 days: a resignation under 2 years earns no award.
    assert_eq!(draft.service_days, 579);
    assert_eq!(
        (
            draft.service.years,
            draft.service.months,
            draft.service.days
        ),
        (1, 7, 0)
    );
    assert_eq!(draft.wage_base.halalas(), 1_000_000);
    assert_eq!(draft.award_amount.halalas(), 0);
    assert_eq!(draft.award_fraction, "0/1");
    assert!(draft.leave_days_x100 > 0);
    // Leave encashment at basic + housing + other (10 000 SAR) / 30 per day, on the exact days of the balance
    // (1/36500 of a day) and rounded once (T-0152 S2); the days shown are those days floored to a hundredth.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let days = leave::payroll::annual_days(&mut tx, w.junior, date(2026, 12, 31))
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(draft.leave_days_x100, days.x100);
    assert_eq!(days.exact.div_euclid(365), days.x100);
    assert_eq!(
        draft.leave_encashment.halalas(),
        eos::rules::mul_div(1_000_000, i128::from(days.exact), 36_500 * 30)
    );
    let by_shown_days = eos::rules::mul_div(1_000_000, i128::from(days.x100), 3_000);
    assert!((by_shown_days..by_shown_days + 3_334).contains(&draft.leave_encashment.halalas()));
    assert_eq!(draft.loan_deduction.halalas(), 500_000);
    assert_eq!(
        draft.net_amount.halalas(),
        draft.leave_encashment.halalas() - 500_000
    );
    assert!(
        draft
            .warnings
            .contains(&"RULES_NEED_VERIFICATION".to_owned())
    );
    let error = eos::settlements::create(&w.eos, &hr, &meta(), &input)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    let error = eos::settlements::create(
        &w.eos,
        &hr,
        &meta(),
        &SettlementInput {
            // Before the junior's hire date (2025-06-01); checked before the open-settlement rule.
            last_working_day: CivilDate::from_naive(date(2025, 5, 1)),
            ..input.clone()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);

    // A different termination type: the full Art. 84 award (½ month × 579/365 years).
    let draft = eos::settlements::recalculate(
        &w.eos,
        &hr,
        &meta(),
        draft.id,
        &RecalculateInput {
            termination_type: Some(TerminationType::ContractEnd),
            last_working_day: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(draft.award_amount.halalas(), 793_151);
    assert_eq!(draft.award_fraction, "1/1");

    // Reads: officer yes, staff no.
    eos::settlements::get(&w.eos, &officer, draft.id)
        .await
        .unwrap();
    let error = eos::settlements::get(&w.eos, &staff, draft.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // Submit → frozen (service and database) → rejected → DRAFT again.
    let pending = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert_eq!(pending.status, SettlementStatus::PendingApproval);
    let error =
        eos::settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &RecalculateInput::default())
            .await
            .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let refused = sqlx::query("UPDATE eos_settlements SET award_amount = 1, net_amount = net_amount - award_amount + 1 WHERE id = $1")
        .bind(draft.id)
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
    decide_all(
        &w.eos.approvals,
        &w,
        pending.approval_request_id.unwrap(),
        Decision::Reject,
        &[&w.owner],
    )
    .await;
    drain(&w).await;
    let back = eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(back.status, SettlementStatus::Draft);

    // Submit again → the owner confirms → CONFIRMED, the loan settled by EOS.
    let pending = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    decide_all(
        &w.eos.approvals,
        &w,
        pending.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.owner],
    )
    .await;
    drain(&w).await;
    let confirmed = eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(confirmed.status, SettlementStatus::Confirmed);
    assert!(confirmed.confirmed_at.is_some());
    let later = loans::loans::get(&w.loans, &hr, later.id).await.unwrap();
    assert_eq!(later.status, LoanStatus::Completed);
    assert_eq!(later.completed_via, Some(CompletedVia::Eos));
    assert_eq!(later.outstanding.halalas(), 0);
    let error = eos::settlements::cancel(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);

    // The document data.
    let document = eos::settlements::document(&w.eos, &officer, draft.id)
        .await
        .unwrap();
    assert!(!document.is_draft);
    assert_eq!(document.employee.employee_code, "SAU02");
    assert_eq!(document.legal_entity.name_en, "Synthetic Co");
    let listed = eos::settlement_list::list(
        &w.eos,
        &hr,
        &SettlementFilter {
            employee_id: Some(w.junior),
            status: vec![SettlementStatus::Confirmed],
            ..SettlementFilter::default()
        },
        &page,
    )
    .await
    .unwrap();
    assert_eq!(listed.items.len(), 1);

    // --- rules as data ---------------------------------------------------------------------------
    let rules = eos::settlements::list_rules(&w.eos, &officer)
        .await
        .unwrap();
    assert_eq!(rules.items.len(), 1);
    assert!(rules.items[0].needs_verification);
    let mut bad = default_rules();
    bad.first_years = 99;
    let error = eos::settlements::create_rules_version(
        &w.eos,
        &hr,
        &meta(),
        &EosRulesInput {
            effective_from: CivilDate::from_naive(date(2027, 1, 1)),
            rules: bad,
            replaces_id: None,
            correction_reason: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    let mut richer = default_rules();
    richer.first_rate_bp = 6_000;
    let version = EosRulesInput {
        effective_from: CivilDate::from_naive(date(2027, 1, 1)),
        rules: richer,
        replaces_id: None,
        correction_reason: None,
    };
    let error = eos::settlements::create_rules_version(&w.eos, &officer, &meta(), &version)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let created = eos::settlements::create_rules_version(&w.eos, &owner, &meta(), &version)
        .await
        .unwrap();
    assert!(!created.needs_verification);
    let error = eos::settlements::create_rules_version(&w.eos, &hr, &meta(), &version)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    // A 2027 last day uses the new version (60 % of a month per year).
    let senior = eos::settlements::create(
        &w.eos,
        &hr,
        &meta(),
        &SettlementInput {
            employee_id: w.senior,
            termination_type: TerminationType::Art80Dismissal,
            last_working_day: CivilDate::from_naive(date(2027, 1, 31)),
            note: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(senior.award_amount.halalas(), 0);
    assert_eq!(senior.award_fraction, "0/1");
    assert_eq!(
        senior.rules_effective_from,
        CivilDate::from_naive(date(2027, 1, 1))
    );
    assert!(senior.full_award.halalas() > 0);
    eos::settlements::cancel(&w.eos, &hr, &meta(), senior.id)
        .await
        .unwrap();

    // --- tenant isolation ------------------------------------------------------------------------
    let other_tenant = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other_tenant,
        DefaultRole::HrAdmin,
    )
    .await;
    let error = eos::settlements::get(&w.eos, &caller(&stranger), draft.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = loans::loans::get(&w.loans, &caller(&stranger), later.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

/// QA B1 (PR #295): the loan deduction is frozen at submit; if the free loan balance moves while
/// the settlement waits for approval, the approval must NOT confirm (no double deduction, no loan
/// closed unpaid) — the settlement goes back to DRAFT with `LOANS_CHANGED` and no loan is touched.
#[tokio::test]
async fn approval_rechecks_the_loan_balance() {
    let w = world().await;
    let (hr, staff) = (caller(&w.hr), caller(&w.staff));
    let engine = &w.loans.approvals;
    let loans_changed = eos::decision::LOANS_CHANGED.to_owned();

    // --- case 1: a payroll run takes an installment while the settlement is pending -------------
    let loan = loans::loans::request(
        &w.loans,
        &staff,
        &meta(),
        &loan_input(None, LoanKind::Loan, 1_200_000, 3),
    )
    .await
    .unwrap();
    decide_all(
        engine,
        &w,
        loan.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.hr, &w.owner],
    )
    .await;
    drain(&w).await;
    pay_out(&w, loan.id).await;
    let senior_input = SettlementInput {
        employee_id: w.senior,
        termination_type: TerminationType::ContractEnd,
        last_working_day: CivilDate::from_naive(date(2026, 12, 31)),
        note: None,
    };
    let draft = eos::settlements::create(&w.eos, &hr, &meta(), &senior_input)
        .await
        .unwrap();
    assert_eq!(draft.loan_deduction.halalas(), 1_200_000);
    let pending = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    let run = create_run(
        &w.payroll,
        &hr,
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: "2026-12".to_owned(),
        },
    )
    .await
    .unwrap();
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), run.id)
        .await
        .unwrap();
    assert_eq!(
        payslip_line(&w, run.id, w.senior, "LOAN_INSTALLMENT").await,
        Some(400_000)
    );
    decide_all(
        &w.eos.approvals,
        &w,
        pending.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.owner],
    )
    .await;
    drain(&w).await;
    let back = eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(back.status, SettlementStatus::Draft);
    assert!(back.confirmed_at.is_none());
    assert!(back.warnings.contains(&loans_changed));
    let untouched = loans::loans::get(&w.loans, &hr, loan.id).await.unwrap();
    assert_eq!(untouched.status, LoanStatus::Active);
    assert!(
        untouched
            .installments
            .iter()
            .all(|i| i.status == InstallmentStatus::Scheduled)
    );
    // Recalculated: the run is open, so the settlement pays December and takes the whole loan (0176); then confirmed.
    let draft =
        eos::settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &RecalculateInput::default())
            .await
            .unwrap();
    assert_eq!(draft.loan_deduction.halalas(), 1_200_000);
    assert!(!draft.warnings.contains(&loans_changed));
    let pending = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    decide_all(
        &w.eos.approvals,
        &w,
        pending.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.owner],
    )
    .await;
    drain(&w).await;
    let confirmed = eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(confirmed.status, SettlementStatus::Confirmed);
    let loan = loans::loans::get(&w.loans, &hr, loan.id).await.unwrap();
    assert_eq!(loan.status, LoanStatus::Completed);
    let mut parts = loan.installments.iter();
    assert!(
        parts.all(|i| i.status == InstallmentStatus::Settled && i.payroll_run_id.is_none()),
        "no run holds a part of it any more"
    );

    // --- case 2: a new loan becomes ACTIVE while the settlement is pending ----------------------
    let junior_input = SettlementInput {
        employee_id: w.junior,
        termination_type: TerminationType::ContractEnd,
        last_working_day: CivilDate::from_naive(date(2026, 12, 31)),
        note: None,
    };
    let draft = eos::settlements::create(&w.eos, &hr, &meta(), &junior_input)
        .await
        .unwrap();
    assert_eq!(draft.loan_deduction.halalas(), 0);
    let pending = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    let mut advance = loan_input(Some(w.junior), LoanKind::Advance, 300_000, 1);
    advance.first_month = "2027-01".to_owned();
    let advance = loans::loans::request(&w.loans, &hr, &meta(), &advance)
        .await
        .unwrap();
    decide_all(
        engine,
        &w,
        advance.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.owner],
    )
    .await;
    drain(&w).await;
    pay_out(&w, advance.id).await;
    decide_all(
        &w.eos.approvals,
        &w,
        pending.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.owner],
    )
    .await;
    drain(&w).await;
    let back = eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(back.status, SettlementStatus::Draft);
    assert!(back.warnings.contains(&loans_changed));
    let open = loans::loans::get(&w.loans, &hr, advance.id).await.unwrap();
    assert_eq!(open.status, LoanStatus::Active);
    assert_eq!(open.outstanding.halalas(), 300_000);
    // Recalculated with the new advance; confirmed → the advance is settled by EOS.
    let draft =
        eos::settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &RecalculateInput::default())
            .await
            .unwrap();
    assert_eq!(draft.loan_deduction.halalas(), 300_000);
    let pending = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    decide_all(
        &w.eos.approvals,
        &w,
        pending.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.owner],
    )
    .await;
    drain(&w).await;
    let confirmed = eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(confirmed.status, SettlementStatus::Confirmed);
    let advance = loans::loans::get(&w.loans, &hr, advance.id).await.unwrap();
    assert_eq!(advance.status, LoanStatus::Completed);
    assert_eq!(advance.completed_via, Some(CompletedVia::Eos));
    assert_eq!(
        audited_decisions(&w, "eos.settlement.decide", draft.id).await,
        ["DRAFT", "CONFIRMED"]
    );
    assert_eq!(
        audited_decisions(&w, "loans.loan.decide", advance.id).await,
        ["ACTIVE"]
    );
}

/// T-0280 S4a: an allowance that reaches the last working day after the settlement was sent is never left out. The approval
/// sends it back to DRAFT; calculated again it carries the wage a run of that month pays.
#[tokio::test]
async fn approval_rechecks_the_last_wage() {
    let w = world().await;
    let hr = caller(&w.hr);
    let input = SettlementInput {
        employee_id: w.junior,
        termination_type: TerminationType::ContractEnd,
        last_working_day: CivilDate::from_naive(date(2026, 12, 31)),
        note: None,
    };
    let draft = eos::settlements::create(&w.eos, &hr, &meta(), &input)
        .await
        .unwrap();
    let before = draft.wage_base.halalas();
    let pending = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, effective_from) \
         VALUES ($1, $2, 'TRANSPORT', 'بدل النقل', 'Transport allowance', 60000, DATE '2026-01-01')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.junior)
    .execute(&mut *tx)
    .await
    .unwrap();
    // FIXED_AMOUNT * 2 for the housing of the contract, 2,000.
    sqlx::query(
        "INSERT INTO payroll_item_settings (tenant_id, item_kind, item_code, calculation, formula) \
         VALUES ($1, 'ALLOWANCE', 'HOUSING', 'FORMULA', $2)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(serde_json::json!([
        {"type": "VARIABLE", "key": "FIXED_AMOUNT"},
        {"type": "OPERATOR", "name": "TIMES"},
        {"type": "NUMBER", "value": "2"}
    ]))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let approve = async |request: Option<Uuid>| {
        let owner = [&w.owner];
        decide_all(
            &w.eos.approvals,
            &w,
            request.unwrap(),
            Decision::Approve,
            &owner,
        )
        .await;
        drain(&w).await;
    };
    approve(pending.approval_request_id).await;
    let back = eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(back.status, SettlementStatus::Draft);
    let code = eos::settlements::WAGE_CHANGED.to_owned();
    assert_eq!(back.warnings.iter().filter(|w| **w == code).count(), 1);

    let again =
        eos::settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &RecalculateInput::default())
            .await
            .unwrap();
    assert_eq!(again.wage_base.halalas(), before + 60_000 + 200_000);
    assert!(!again.warnings.contains(&code));
    let month = PayrollRunInput {
        legal_entity_id: w.entity,
        month: "2026-12".to_owned(),
    };
    let run = create_run(&w.payroll, &hr, &meta(), &month).await.unwrap();
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), run.id)
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let paid: i64 = sqlx::query_scalar(
        "SELECT (facts->'employment'->>'monthly_wage')::bigint FROM payroll_payslips WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(run.id)
    .bind(w.junior)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(again.wage_base.halalas(), paid);

    // The run pays his December: a salary of the settlement would follow the formula below (SALARY_CHANGED).
    let again =
        eos::settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &RecalculateInput::default())
            .await
            .unwrap();
    let to_the_run = payroll::last_salary::SettlementSalaryMonthInput {
        decision: payroll::last_salary::SettlementSalaryDecision::LeaveOut,
        reason: Some("Synthetic: the run pays it".to_owned()),
        seen_amount: again.salary_months[0].amount,
    };
    let of_december = (draft.id, "2026-12");
    let again = eos::last_salary::decide(&w.eos, &hr, &meta(), of_december, &to_the_run)
        .await
        .unwrap();
    let pending = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    // A formula changed after the sending does not reach it (ADR-0018, point 7).
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE payroll_item_settings SET formula = jsonb_set(formula, '{2,value}', '\"3\"') WHERE item_code = 'HOUSING'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    approve(pending.approval_request_id).await;
    let done = eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(done.status, SettlementStatus::Confirmed);
    assert_eq!(done.net_amount, again.net_amount);
    assert_eq!(done.wage_parts, again.wage_parts);
}

/// T-0280 S7 (q1086-1): the engine of these tests asks no guard of the settlement. An approval that comes through all the same confirms
/// nothing while a month is owed: the decision job looks again.
#[tokio::test]
async fn the_decision_job_confirms_nothing_while_a_month_is_owed() {
    let w = world().await;
    let hr = caller(&w.hr);
    let input = SettlementInput {
        employee_id: w.junior,
        termination_type: TerminationType::ContractEnd,
        last_working_day: CivilDate::from_naive(date(2026, 12, 31)),
        note: None,
    };
    let draft = eos::settlements::create(&w.eos, &hr, &meta(), &input)
        .await
        .unwrap();
    let pending = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    let month = PayrollRunInput {
        legal_entity_id: w.entity,
        month: "2026-10".to_owned(),
    };
    let run = create_run(&w.payroll, &hr, &meta(), &month).await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for status in ["CALCULATED", "REVIEWED", "APPROVED", "LOCKED"] {
        sqlx::query(
            "UPDATE payroll_runs SET status = $2, locked_at = CASE WHEN $2 = 'LOCKED' THEN now() END WHERE id = $1",
        )
        .bind(run.id)
        .bind(status)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    decide_all(
        &w.loans.approvals,
        &w,
        pending.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.owner],
    )
    .await;
    drain(&w).await;
    let back = eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(back.status, SettlementStatus::Draft);
    let code = eos::earlier_months::EARLIER_MONTH_OWED;
    assert_eq!(back.warnings.iter().filter(|w| *w == code).count(), 1);
    assert_eq!(back.owed_months[0].month, "2026-10");
}

/// The statuses the decision job wrote to the audit log for `action` on a record, oldest first (T-0223).
async fn audited_decisions(w: &World, action: &str, id: Uuid) -> Vec<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let statuses = sqlx::query_scalar(
        "SELECT after_data ->> 'status' FROM audit_events WHERE tenant_id = $1 AND action = $2 AND entity_id = $3 \
         AND actor_kind = 'SYSTEM' ORDER BY occurred_at",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(action)
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    statuses
}

fn says_below_law(settlement: &eos::settlements::Settlement) -> bool {
    settlement.warnings.iter().any(|w| w == "RULES_BELOW_LAW")
}

/// T-0290: a version saved before the legal limits were checked stays in force as it was saved and is listed with what
/// is below; the same values are refused in a new version; a settlement keeps the version it was calculated with.
#[tokio::test]
async fn rules_below_the_law_are_refused_and_saved_ones_are_listed() {
    let w = world().await;
    let hr = caller(&w.hr);
    let seeded = eos::settlements::list_rules(&w.eos, &hr).await.unwrap();
    assert_eq!(seeded.items.len(), 1);
    assert_eq!(seeded.items[0].below_law, vec![]);

    // As a company could save it until now: on the basic salary, 40 % of a month, a leave day = a month / 31.
    let mut low = default_rules();
    low.first_rate_bp = 4_000;
    low.wage_components = vec![WageComponent::Basic];
    low.leave_days_per_month = 31;
    let stored = serde_json::to_value(&low).unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO eos_rules (tenant_id, effective_from, rules, needs_verification) VALUES ($1, '2026-01-01', $2, false)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(&stored)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let listed = eos::settlements::list_rules(&w.eos, &hr).await.unwrap();
    let old = &listed.items[1];
    let named: Vec<(&str, &str)> = old
        .below_law
        .iter()
        .map(|b| (b.field.as_str(), b.article.as_str()))
        .collect();
    assert_eq!(
        named,
        vec![
            ("first_rate_bp", "84"),
            ("wage_components", "84"),
            ("leave_days_per_month", "111"),
        ]
    );
    assert_eq!(old.rules, low);

    // One year to the day on 8 000.00: 40 % of a month.
    let settlement = eos::settlements::create(
        &w.eos,
        &hr,
        &meta(),
        &SettlementInput {
            employee_id: w.junior,
            termination_type: TerminationType::ContractEnd,
            last_working_day: CivilDate::from_naive(date(2026, 5, 31)),
            note: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(settlement.award_amount.halalas(), 320_000);
    assert_eq!(settlement.rules_below_law, old.below_law);
    assert!(says_below_law(&settlement));
    let refused = eos::settlements::submit(&w.eos, &hr, &meta(), settlement.id)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(refused.details[0].field, "rules");
    assert_eq!(refused.details[0].code, "RULES_BELOW_LAW");
    assert!(refused.message.contains("rules.first_rate_bp (Art. 84)"));
    let draft = eos::settlements::get(&w.eos, &hr, settlement.id)
        .await
        .unwrap();
    assert_eq!(draft.status, SettlementStatus::Draft);

    // The same values again, in a new version: refused, each with its field, the articles in the text.
    let next = CivilDate::from_naive(date(2026, 3, 1));
    let error = eos::settlements::create_rules_version(
        &w.eos,
        &hr,
        &meta(),
        &EosRulesInput {
            effective_from: next,
            rules: low,
            replaces_id: None,
            correction_reason: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    let details: Vec<(&str, &str)> = error
        .details
        .iter()
        .map(|d| (d.field.as_str(), d.code.as_str()))
        .collect();
    assert_eq!(
        details,
        vec![
            ("rules.first_rate_bp", "BELOW_LEGAL_MINIMUM"),
            ("rules.wage_components", "BELOW_LEGAL_MINIMUM"),
            ("rules.leave_days_per_month", "BELOW_LEGAL_MINIMUM"),
        ]
    );
    assert!(error.message.contains("rules.first_rate_bp (Art. 84)"));
    assert!(
        error
            .message
            .contains("rules.leave_days_per_month (Art. 111)")
    );

    // A lawful version from a later day: the saved one and the settlement stay as they were.
    let created = eos::settlements::create_rules_version(
        &w.eos,
        &hr,
        &meta(),
        &EosRulesInput {
            effective_from: next,
            rules: default_rules(),
            replaces_id: None,
            correction_reason: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(created.below_law, vec![]);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let versions: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT rules FROM eos_rules WHERE tenant_id = $1 ORDER BY effective_from",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(versions.len(), 3);
    assert_eq!(versions[1], stored);
    let kept = eos::settlements::get(&w.eos, &hr, settlement.id)
        .await
        .unwrap();
    assert_eq!(kept.award_amount.halalas(), 320_000);
    assert_eq!(
        kept.rules_effective_from,
        CivilDate::from_naive(date(2026, 1, 1))
    );

    // Calculated again it follows the lawful version: half a month on 10 000.00, housing counts now, and it can be sent.
    let sent = eos::settlements::submit(&w.eos, &hr, &meta(), settlement.id)
        .await
        .unwrap();
    assert_eq!(sent.status, SettlementStatus::PendingApproval);
    assert_eq!(sent.award_amount.halalas(), 500_000);
    assert_eq!(sent.rules_effective_from, next);
    assert_eq!(sent.rules_below_law, vec![]);
    assert!(!says_below_law(&sent));
}

/// 40 % of a month for each of the first years, as a company could save it before the check.
fn low_rules() -> EosRules {
    EosRules {
        first_rate_bp: 4_000,
        ..default_rules()
    }
}

/// Saved as the release before did it, without the check.
async fn saved_before_the_check(w: &World, from: NaiveDate, rules: &EosRules) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO eos_rules (tenant_id, effective_from, rules, needs_verification) VALUES ($1, $2, $3, false)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(from)
    .bind(serde_json::to_value(rules).unwrap())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn new_version(w: &World, from: NaiveDate, rules: EosRules) {
    let input = EosRulesInput {
        effective_from: CivilDate::from_naive(from),
        rules,
        replaces_id: None,
        correction_reason: None,
    };
    eos::settlements::create_rules_version(&w.eos, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap();
}

/// A correction of `replaces` for its own day.
async fn corrected(
    w: &World,
    from: NaiveDate,
    replaces: Uuid,
    rules: EosRules,
) -> Result<EosRulesVersion, AppError> {
    let input = EosRulesInput {
        effective_from: CivilDate::from_naive(from),
        rules,
        replaces_id: Some(replaces),
        correction_reason: Some(" The rate was entered wrong. ".into()),
    };
    eos::settlements::create_rules_version(&w.eos, &caller(&w.hr), &meta(), &input).await
}

/// The versions and corrections that start on `from`.
async fn of_day(w: &World, from: NaiveDate) -> Vec<EosRulesVersion> {
    let hr = caller(&w.hr);
    let all = eos::settlements::list_rules(&w.eos, &hr).await.unwrap();
    let on = |v: &EosRulesVersion| v.effective_from.as_naive() == from;
    all.items.into_iter().filter(on).collect()
}

/// The junior leaves on 2026-05-31, one year to the day, on 10 000.00.
async fn draft_of_junior(w: &World) -> eos::settlements::Settlement {
    let input = SettlementInput {
        employee_id: w.junior,
        termination_type: TerminationType::ContractEnd,
        last_working_day: CivilDate::from_naive(date(2026, 5, 31)),
        note: None,
    };
    eos::settlements::create(&w.eos, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
}

/// q1059-1, q1059-9: the low version starts on the last working day itself. No later version can apply; that one is corrected for its
/// own day, stays readable, and the draft is sent with the correction.
#[tokio::test]
async fn a_low_version_that_starts_on_the_last_day_is_corrected() {
    let w = world().await;
    let hr = caller(&w.hr);
    let day = date(2026, 5, 31);
    eos::settlements::list_rules(&w.eos, &hr).await.unwrap();
    saved_before_the_check(&w, day, &low_rules()).await;
    let draft = draft_of_junior(&w).await;
    assert_eq!(draft.award_amount.halalas(), 400_000);
    new_version(&w, date(2026, 6, 1), default_rules()).await;
    let refused = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap_err();
    assert_eq!(refused.details[0].code, "RULES_BELOW_LAW");
    let text = &refused.message;
    assert!(
        text.contains("correct that version for the same day"),
        "{text}"
    );
    assert!(!text.contains("Add a rules version"), "{text}");

    let low = of_day(&w, day).await.remove(0);
    assert_eq!(draft.rules_version_id, Some(low.id));
    // The legal limits hold for a correction too.
    let error = corrected(&w, day, low.id, low_rules()).await.unwrap_err();
    assert_eq!(error.details[0].code, "BELOW_LEGAL_MINIMUM");
    let right = corrected(&w, day, low.id, default_rules()).await.unwrap();
    assert_eq!(right.replaces_id, Some(low.id));
    assert_eq!(
        right.correction_reason.as_deref(),
        Some("The rate was entered wrong.")
    );
    let now = of_day(&w, day).await;
    assert_eq!(now.len(), 2);
    assert_eq!(now[0].rules, low_rules());
    assert_eq!(now[0].replaced_by_id, Some(right.id));
    assert_eq!(now[1], right);

    // The draft keeps its amount until it is calculated again, and says so.
    let kept = eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(kept.award_amount.halalas(), 400_000);
    assert!(kept.warnings.iter().any(|w| w == "RULES_CORRECTED"));
    let sent = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert_eq!(sent.award_amount.halalas(), 500_000);
    assert_eq!(sent.rules_version_id, Some(right.id));
    assert!(!says_below_law(&sent));
    assert!(!sent.warnings.iter().any(|w| w == "RULES_CORRECTED"));
}

/// q1059-9: what a correction needs, and that only the newest of a day is corrected, also when two people do it at once.
#[tokio::test]
async fn a_correction_names_the_newest_version_of_its_day_and_a_reason() {
    let w = world().await;
    let hr = caller(&w.hr);
    eos::settlements::list_rules(&w.eos, &hr).await.unwrap();
    let day = date(2026, 1, 1);
    new_version(&w, day, default_rules()).await;
    let first = of_day(&w, day).await.remove(0).id;
    let send = async |from: NaiveDate, replaces: Option<Uuid>, reason: Option<&str>| {
        let input = EosRulesInput {
            effective_from: CivilDate::from_naive(from),
            rules: default_rules(),
            replaces_id: replaces,
            correction_reason: reason.map(str::to_owned),
        };
        let error = eos::settlements::create_rules_version(&w.eos, &hr, &meta(), &input)
            .await
            .unwrap_err();
        let detail = &error.details[0];
        (error.code, detail.field.clone(), detail.code.clone())
    };
    type Said = (ErrorCode, String, String);
    let bad = |field: &str, code: &str| -> Said {
        (ErrorCode::ValidationFailed, field.into(), code.into())
    };
    let taken =
        |field: &str, code: &str| -> Said { (ErrorCode::Conflict, field.into(), code.into()) };
    let why = Some("The rate was entered wrong.");
    let other = date(2026, 1, 2);
    assert_eq!(
        send(day, Some(first), None).await,
        bad("correction_reason", "REQUIRED")
    );
    assert_eq!(
        send(day, Some(first), Some("short")).await,
        bad("correction_reason", "LENGTH")
    );
    assert_eq!(
        send(other, None, why).await,
        bad("correction_reason", "NOT_ALLOWED")
    );
    assert_eq!(
        send(day, Some(Uuid::now_v7()), why).await,
        bad("replaces_id", "NOT_FOUND")
    );
    assert_eq!(
        send(other, Some(first), why).await,
        bad("effective_from", "DAY_MISMATCH")
    );
    assert_eq!(
        send(day, None, None).await,
        taken("effective_from", "DUPLICATE")
    );

    let (one, two) = tokio::join!(
        corrected(&w, day, first, default_rules()),
        corrected(&w, day, first, default_rules()),
    );
    let (stored, refused) = match (one, two) {
        (Ok(stored), Err(refused)) | (Err(refused), Ok(stored)) => (stored, refused),
        _ => panic!("one of the two is stored"),
    };
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(refused.details[0].code, "REPLACED");
    assert_eq!(
        send(day, Some(first), why).await,
        taken("replaces_id", "REPLACED")
    );
    // The correction itself can be corrected.
    let again = corrected(&w, day, stored.id, default_rules())
        .await
        .unwrap();
    assert_eq!(again.replaces_id, Some(stored.id));
    let generous = EosRules {
        first_rate_bp: 6_000,
        ..default_rules()
    };
    corrected(&w, day, again.id, generous).await.unwrap();
    let all = of_day(&w, day).await;
    assert_eq!(all.len(), 4);
    assert!(all[2].above_law.is_empty());
    assert_eq!(all[3].above_law, ["first_rate_bp"]);
    // The liability report names the correction it counts with (q1079-2).
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let report = eos::reporting::liabilities(&mut tx, &[], date(2026, 2, 1))
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(report.rules_version_id, all[3].id);
    assert!(report.rules_corrected);
}

/// q1059-9: a settlement already sent keeps the version it was calculated with, its amounts and its wage base, also when a
/// correction counts other parts of the wage. Its approver reads that the version was corrected since, and the approval confirms it.
#[tokio::test]
async fn a_correction_changes_no_settlement_already_sent() {
    let w = world().await;
    let hr = caller(&w.hr);
    eos::settlements::list_rules(&w.eos, &hr).await.unwrap();
    let day = date(2026, 1, 1);
    new_version(&w, day, default_rules()).await;
    let first = of_day(&w, day).await.remove(0);
    let counts = async || {
        let used = of_day(&w, day).await.remove(0).used_by;
        (used.drafts, used.sent, used.confirmed, used.paid)
    };
    assert_eq!(counts().await, (0, 0, 0, 0));
    let draft = draft_of_junior(&w).await;
    assert_eq!(counts().await, (1, 0, 0, 0));
    let sent = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert_eq!(counts().await, (0, 1, 0, 0));

    // Written past the check: a correction that counts the basic salary only.
    let basic = EosRules {
        wage_components: vec![WageComponent::Basic],
        ..default_rules()
    };
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO eos_rule_corrections (tenant_id, rules_id, seq, rules, reason, created_by_membership_id) \
         VALUES ($1, $2, 1, $3, 'Synthetic reason', $4)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(first.id)
    .bind(serde_json::to_value(&basic).unwrap())
    .bind(w.hr.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let read = async || eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    let says = |s: &eos::settlements::Settlement, code: &str| s.warnings.iter().any(|w| w == code);
    let waiting = read().await;
    assert_eq!(waiting.status, SettlementStatus::PendingApproval);
    assert!(says(&waiting, "RULES_CORRECTED"));
    assert!(!says(&waiting, "WAGE_CHANGED"));
    assert!(!says_below_law(&waiting));
    assert_eq!(waiting.rules_version_id, Some(first.id));

    let request = sent.approval_request_id.unwrap();
    decide_all(
        &w.eos.approvals,
        &w,
        request,
        Decision::Approve,
        &[&w.owner],
    )
    .await;
    drain(&w).await;
    let confirmed = read().await;
    assert_eq!(confirmed.status, SettlementStatus::Confirmed);
    assert!(!says(&confirmed, "RULES_CORRECTED"));
    assert_eq!(confirmed.lines, sent.lines);
    assert_eq!(confirmed.net_amount, sent.net_amount);
    assert_eq!(confirmed.rules_version_id, Some(first.id));
    assert_eq!(counts().await, (0, 0, 1, 0));
    let payment = SettlementPaymentInput {
        paid_on: CivilDate::from_naive(date(2026, 12, 11)),
        method: PayoutMethod::BankTransfer,
        reference: Some("TRF-1".into()),
        method_reason: None,
        payee_note: None,
        idempotency_key: Uuid::now_v7(),
    };
    settlement_payments::record(&w.eos, &hr, &meta(), draft.id, &payment)
        .await
        .unwrap();
    assert_eq!(counts().await, (0, 0, 0, 1));
}

/// q1059-7: a version between a low one and a later one takes over from its day; the later one is not asked.
#[tokio::test]
async fn a_version_added_in_the_middle_puts_the_draft_right() {
    let w = world().await;
    let hr = caller(&w.hr);
    eos::settlements::list_rules(&w.eos, &hr).await.unwrap();
    saved_before_the_check(&w, date(2026, 1, 1), &low_rules()).await;
    let generous = EosRules {
        first_rate_bp: 10_000,
        ..default_rules()
    };
    new_version(&w, date(2026, 7, 1), generous).await;
    let draft = draft_of_junior(&w).await;
    assert_eq!(draft.award_amount.halalas(), 400_000);
    assert!(says_below_law(&draft));
    // q1059-6: the liability report names the same value on a day of that version, and nothing later.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (as_of, below) in [
        (date(2026, 2, 1), draft.rules_below_law.clone()),
        (date(2026, 7, 1), vec![]),
    ] {
        let report = eos::reporting::liabilities(&mut tx, &[], as_of).await;
        assert_eq!(report.unwrap().below_law, below);
    }
    tx.rollback().await.unwrap();

    new_version(&w, date(2026, 3, 1), default_rules()).await;
    let sent = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert_eq!(sent.award_amount.halalas(), 500_000);
    assert_eq!(
        sent.rules_effective_from,
        CivilDate::from_naive(date(2026, 3, 1))
    );
    assert!(!says_below_law(&sent));
}

/// q1059-5, q1059-7: a settlement sent before the check, under a version that is low, keeps every amount while it waits, when it is
/// confirmed and after it is paid, whatever versions are added. While it waits it says what is below; that stops nothing.
#[tokio::test]
async fn a_settlement_already_sent_keeps_its_amounts() {
    let w = world().await;
    let hr = caller(&w.hr);
    eos::settlements::list_rules(&w.eos, &hr).await.unwrap();
    // The sending refuses a low version now: it is sent under a lawful one, which is then made low as the release before left it.
    let first = date(2026, 1, 1);
    saved_before_the_check(&w, first, &default_rules()).await;
    let draft = draft_of_junior(&w).await;
    let sent = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let made_low = sqlx::query("UPDATE eos_rules SET rules = $1 WHERE effective_from = $2")
        .bind(serde_json::to_value(low_rules()).unwrap())
        .bind(first)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(made_low.rows_affected(), 1);

    let read = async || eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    let same_amounts = |now: &eos::settlements::Settlement| {
        assert_eq!(now.lines, sent.lines);
        assert_eq!(now.award_amount, sent.award_amount);
        assert_eq!(now.net_amount, sent.net_amount);
        assert_eq!(now.rules_effective_from, sent.rules_effective_from);
    };
    new_version(&w, date(2026, 2, 1), default_rules()).await;
    let waiting = read().await;
    assert_eq!(waiting.status, SettlementStatus::PendingApproval);
    assert!(says_below_law(&waiting));
    assert_eq!(waiting.rules_below_law.len(), 1);
    assert_eq!(waiting.rules_below_law[0].field, "first_rate_bp");
    same_amounts(&waiting);

    let request = sent.approval_request_id.unwrap();
    decide_all(
        &w.eos.approvals,
        &w,
        request,
        Decision::Approve,
        &[&w.owner],
    )
    .await;
    drain(&w).await;
    let confirmed = read().await;
    assert_eq!(confirmed.status, SettlementStatus::Confirmed);
    assert!(!says_below_law(&confirmed));
    same_amounts(&confirmed);
    new_version(&w, date(2026, 3, 1), default_rules()).await;
    same_amounts(&read().await);

    let payment = SettlementPaymentInput {
        paid_on: CivilDate::from_naive(date(2026, 12, 11)),
        method: PayoutMethod::BankTransfer,
        reference: Some("TRF-1".into()),
        method_reason: None,
        payee_note: None,
        idempotency_key: Uuid::now_v7(),
    };
    settlement_payments::record(&w.eos, &hr, &meta(), draft.id, &payment)
        .await
        .unwrap();
    new_version(&w, date(2026, 4, 1), default_rules()).await;
    let paid = read().await;
    assert!(paid.payment.is_some());
    same_amounts(&paid);
}
