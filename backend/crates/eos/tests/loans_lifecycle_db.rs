//! T-0154 B1: the whole life of a loan against a real PostgreSQL (TestDb): preview = server
//! schedule, approval, NO deduction before the payment is recorded, payment after a locked month
//! shifts the schedule, postpone (limit, held by payroll), reschedule, partial and full early
//! payment (principal = the non-cancelled installments after every change), the employee's change
//! request through approvals, nobody acts on his own loan, one-active policy, concurrency (one
//! payout / one settlement), timeline, statement PDF, HR summary. Plus the upgrade test: a loan
//! written before migration 0036 keeps its schedule and its payroll deduction to the halala.
//! Synthetic data only. (Lives in the eos crate: it has payroll, approvals and loans together.)
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::Approvals;
use approvals::requests::{CancelInput, Decision, DecisionInput, RequestStatus, ResubmitInput};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use files::{FileAction, FileOwner};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{CivilDate, ErrorCode, FakeClock, Money, TenantContext, TenantId};
use loans::Loans;
use loans::changes::{
    CloseLoanChangeInput, LoanChangeInput, LoanChangeKind, LoanChangeStatus,
    WithdrawLoanChangeInput,
};
use loans::consent::LoanConsentState;
use loans::consent_answer::{self, LoanConsentAnswerKind, LoanConsentInput, LoanConsentQuestion};
use loans::lifecycle::{
    CancelLoanInput, CorrectDisbursementInput, DisburseInput, PostponeInput, RescheduleInput,
    ReschedulePlanInput, SettleEffect, SettleInput,
};
use loans::loans::{
    CompletedVia, InstallmentState, InstallmentStatus, Loan, LoanFilter, LoanInput, LoanKind,
    LoanStage, LoanStatus, PayoutMethod,
};
use loans::paper::{LoanPapers, PAPER_OWNER_TYPE};
use loans::statement::StatementLanguage;
use loans::timeline::LoanEventKind;
use payroll::Payroll;
use payroll::runs::{PayrollRunInput, RunStatus};
use uuid::Uuid;

mod loan_entity;
mod loan_file;
mod loan_forgive;
mod loan_months;
mod loan_payout;
mod loan_repeat;
mod loan_types;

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
    payroll: Payroll,
    owner: Principal,
    hr: Principal,
    officer: Principal,
    staff: Principal,
    entity: Uuid,
    /// Hired 2020-01-01, linked to `staff`; wage 13,000.00.
    senior: Uuid,
    /// Hired 2025-06-01, linked to `hr` (his own loans).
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

fn civil(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_ymd(y, m, d).unwrap()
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
    let mut ids = Vec::new();
    for (code, hire) in [("LN01", "2020-01-01"), ("LN02", "2025-06-01")] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', $3::date, $4) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(hire)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance, other_allowances) VALUES ($1, $2, 'INDEFINITE', $3::date, 40, 1000000, 250000, 50000)",
        )
        .bind(t)
        .bind(id)
        .bind(hire)
        .execute(&mut *tx)
        .await
        .unwrap();
        ids.push(id);
    }
    people::directory::seed_user_link(&mut tx, ids[0], staff.membership_id)
        .await
        .unwrap();
    people::directory::seed_user_link(&mut tx, ids[1], hr.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    World {
        loans: Loans::new(db.app_user().clone(), clock.clone())
            .with_payroll_months(Arc::new(payroll::time_locks::LockedMonths))
            .with_leavers(Arc::new(eos::leavers::KnownLeavers)),
        payroll: Payroll::new(
            db.app_user().clone(),
            clock,
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        )
        .with_leavers(Arc::new(eos::leavers::KnownLeavers)),
        db,
        tenant,
        owner,
        hr,
        officer,
        staff,
        entity,
        senior: ids[0],
        junior: ids[1],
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
    for kind in [
        payroll::decision::DECISION_JOB,
        loans::decision::DECISION_JOB,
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
        WorkerConfig::new("loans-lifecycle-test"),
    )
    .unwrap();
    for _ in 0..30 {
        if worker.run_once().await.unwrap() == 0 {
            break;
        }
    }
}

async fn decide_all(engine: &Approvals, w: &World, request: Uuid, deciders: &[&Principal]) {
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
                    decision: Decision::Approve,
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

fn input(employee: Option<Uuid>, principal: i64, count: i32, first: &str) -> LoanInput {
    LoanInput {
        employee_id: employee,
        kind: LoanKind::Loan,
        loan_type_id: None,
        principal: Money::from_halalas(principal),
        installment_count: Some(count),
        monthly_amount: None,
        first_month: first.to_owned(),
        note: None,
        guarantor_names: None,
        consent: None,
        payout_way: None,
        payout_due_on: None,
        file_ids: Vec::new(),
        idempotency_key: None,
    }
}

/// The non-cancelled installments always sum to the principal.
fn assert_balanced(loan: &Loan) {
    let sum: i64 = loan
        .installments
        .iter()
        .filter(|i| i.status != InstallmentStatus::Cancelled)
        .map(|i| i.amount.halalas())
        .sum();
    assert_eq!(sum, loan.principal.halalas(), "principal = installments");
}

fn code(error: &kernel::AppError) -> &str {
    error.details.first().map_or("", |d| d.code.as_str())
}

async fn notices(w: &World, principal: &Principal, kind: &str) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND recipient_membership_id = $2 AND kind = $3",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(principal.membership_id)
    .bind(kind)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    count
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

/// Requests (as `who`) and approves (by HR, then the owner) a loan.
async fn approved(w: &World, who: &Principal, loan: &LoanInput) -> Loan {
    let created = loans::loans::request(&w.loans, &caller(who), &meta(), loan)
        .await
        .unwrap();
    decide_all(
        &w.loans.approvals,
        w,
        created.approval_request_id.unwrap(),
        &[&w.hr, &w.owner],
    )
    .await;
    drain(w).await;
    loans::loans::get(&w.loans, &caller(&w.owner), created.id)
        .await
        .unwrap()
}

/// T-0186 with a real record: a returned loan request is sent again, its facts stay the loan's, and
/// the follow-up rules read the loan's amount.
#[tokio::test]
async fn a_resubmitted_loan_request_shows_the_loan_itself() {
    let w = world().await;
    let engine = &w.loans.approvals;
    let staff = caller(&w.staff);
    let mut wanted = input(None, 300_000, 3, "2027-03");
    wanted.note = Some("synthetic private note".to_owned());
    let loan = loans::loans::request(&w.loans, &staff, &meta(), &wanted)
        .await
        .unwrap();
    let approval = loan.approval_request_id.unwrap();
    let first = approvals::requests::get(engine, &caller(&w.owner), approval)
        .await
        .unwrap()
        .request;
    assert_eq!(first.facts["principal"], 300_000);
    // T-0194: the first month is a fact; the note stays on the loan, for those who may read it.
    assert_eq!(first.facts["first_month"], "2027-03");
    assert!(!first.facts.to_string().contains("synthetic private note"));
    assert_eq!(loan.note.as_deref(), Some("synthetic private note"));
    // No manager: the first step waits with HR.
    approvals::requests::decide(
        engine,
        &caller(&w.hr),
        &meta(),
        approval,
        &DecisionInput {
            decision: Decision::Return,
            activation: first.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
    let again = approvals::requests::resubmit(
        engine,
        &staff,
        &meta(),
        approval,
        &ResubmitInput {
            facts: Some(serde_json::json!({ "principal": 1, "amount": 1 })),
            comment: None,
            answers: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(again.facts, first.facts);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let follow_up = approvals::requests::follow_up_facts(&mut tx, approval)
        .await
        .unwrap()
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(follow_up.amount, Some(loan.principal.halalas()));
    decide_all(engine, &w, approval, &[&w.hr, &w.owner]).await;
    drain(&w).await;
    let active = loans::loans::get(&w.loans, &caller(&w.owner), loan.id)
        .await
        .unwrap();
    assert_eq!(active.status, LoanStatus::Active);
    assert_eq!(active.principal.halalas(), 300_000);
    w.db.drop_database().await;
}

async fn lock_december(w: &World) -> Uuid {
    lock_month(w, "2026-12").await
}

/// Creates and calculates the payroll run of `month` ("YYYY-MM") for the legal entity.
async fn calculated_run(w: &World, month: &str) -> Uuid {
    let hr = caller(&w.hr);
    let run = create_run(
        &w.payroll,
        &hr,
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: month.to_owned(),
        },
    )
    .await
    .unwrap();
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), run.id)
        .await
        .unwrap();
    run.id
}

/// Runs `month` through calculate → review → approval → LOCKED.
async fn lock_month(w: &World, month: &str) -> Uuid {
    let hr = caller(&w.hr);
    let run = calculated_run(w, month).await;
    let reviewed = payroll::runs::review(&w.payroll, &hr, &meta(), run)
        .await
        .unwrap();
    decide_all(
        &w.payroll.attendance.approvals,
        w,
        reviewed.approval_request_id.unwrap(),
        &[&w.owner],
    )
    .await;
    drain(w).await;
    let locked = payroll::runs::lock(&w.payroll, &hr, &meta(), run)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
    run
}

/// T-0163 (s392-3): an employee's reschedule filed while February was open and approved after
/// February was locked must not put an installment into February (the March run would then take
/// two). The job applies it with payroll's locked months, as HR's direct change does: refused
/// (`NOT_APPLIED`, `LOCKED_MONTH`), the schedule is untouched, March takes one installment.
#[tokio::test]
async fn a_change_approved_after_a_month_locked_never_lands_in_it() {
    let w = world().await;
    let (hr, staff) = (caller(&w.hr), caller(&w.staff));
    // 3,000.00 in 3 from March 2027, paid out on the 11th of December (nothing locked: no shift).
    let loan = approved(&w, &w.staff, &input(None, 300_000, 3, "2027-03")).await;
    let loan = loans::lifecycle::disburse(
        &w.loans,
        &hr,
        &meta(),
        loan.id,
        &DisburseInput {
            paid_on: civil(2026, 12, 11),
            method: PayoutMethod::Cash,
            reference: None,
            note: None,
        },
    )
    .await
    .unwrap();
    let months: Vec<&str> = loan
        .installments
        .iter()
        .map(|i| i.due_month.as_str())
        .collect();
    assert_eq!(months, vec!["2027-03", "2027-04", "2027-05"]);

    // The employee asks to start from February (open today, so the request is filed).
    let change = loans::changes::create(
        &w.loans,
        &staff,
        &meta(),
        loan.id,
        &LoanChangeInput {
            kind: LoanChangeKind::Reschedule,
            installment_seqs: None,
            installment_count: Some(3),
            monthly_amount: None,
            from_month: Some("2027-02".to_owned()),
            amount: None,
            effect: None,
            intended_on: None,
            reason: Some("سبب تجريبي".to_owned()),
        },
    )
    .await
    .unwrap();
    assert_eq!(change.status, LoanChangeStatus::Pending);

    // February is locked before HR decides (its run holds nothing of this loan).
    let february = lock_month(&w, "2027-02").await;
    assert_eq!(
        payslip_line(&w, february, w.senior, "LOAN_INSTALLMENT").await,
        None
    );
    decide_all(
        &w.loans.approvals,
        &w,
        change.approval_request_id.unwrap(),
        &[&w.hr, &w.owner],
    )
    .await;
    drain(&w).await;

    let changes = loans::changes::list(&w.loans, &hr, loan.id).await.unwrap();
    assert_eq!(changes.items[0].status, LoanChangeStatus::NotApplied);
    assert_eq!(
        changes.items[0].outcome_code.as_deref(),
        Some("LOCKED_MONTH")
    );
    let after = loans::loans::get(&w.loans, &hr, loan.id).await.unwrap();
    assert!(
        after
            .installments
            .iter()
            .filter(|i| i.status != InstallmentStatus::Cancelled)
            .all(|i| i.due_month.as_str() != "2027-02"),
        "no installment in the locked month"
    );
    assert_eq!(after.schedule_version, loan.schedule_version);
    assert_balanced(&after);
    // The next run takes one installment, not two.
    let march = calculated_run(&w, "2027-03").await;
    assert_eq!(
        payslip_line(&w, march, w.senior, "LOAN_INSTALLMENT").await,
        Some(100_000)
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_loan_from_request_to_repaid() {
    let w = world().await;
    let (hr, officer, staff, owner) = (
        caller(&w.hr),
        caller(&w.officer),
        caller(&w.staff),
        caller(&w.owner),
    );

    // §23 check 1: the preview equals the server schedule (5,000 in 7: the last takes the rest).
    let request = input(None, 500_000, 7, "2026-12");
    let preview = loans::loans::preview(&w.loans, &staff, &request)
        .await
        .unwrap();
    assert!(preview.eligible);
    let amounts: Vec<i64> = preview
        .schedule
        .iter()
        .map(|p| p.amount.halalas())
        .collect();
    assert_eq!(
        amounts,
        vec![71_428, 71_428, 71_428, 71_428, 71_428, 71_428, 71_432]
    );
    assert_eq!(preview.schedule[6].balance_after.halalas(), 0);
    // 71,432 of a 13,000.00 wage = 5.5 %: under the 10 % default, no consent asked.
    assert_eq!(preview.installment_share_bp, Some(550));
    assert_eq!(preview.consent_required, Some(false));

    // Approved → AWAITING_PAYOUT; the December run holds nothing of it (§23 check 3).
    let loan = approved(&w, &w.staff, &request).await;
    assert_eq!(loan.stage, LoanStage::AwaitingPayout);
    let planned: Vec<i64> = loan
        .installments
        .iter()
        .map(|i| i.amount.halalas())
        .collect();
    assert_eq!(planned, amounts);
    let december = lock_december(&w).await;
    assert_eq!(
        payslip_line(&w, december, w.senior, "LOAN_INSTALLMENT").await,
        None,
        "no deduction before the payment is recorded"
    );

    // Paid out on the 11th, after December was locked: the schedule moves one whole month.
    let error = loans::lifecycle::disburse(
        &w.loans,
        &officer,
        &meta(),
        loan.id,
        &DisburseInput {
            paid_on: civil(2026, 12, 11),
            method: PayoutMethod::Cash,
            reference: None,
            note: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let bank_without_ref = loans::lifecycle::disburse(
        &w.loans,
        &hr,
        &meta(),
        loan.id,
        &DisburseInput {
            paid_on: civil(2026, 12, 11),
            method: PayoutMethod::BankTransfer,
            reference: None,
            note: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(code(&bank_without_ref), "REQUIRED");
    let paid = DisburseInput {
        paid_on: civil(2026, 12, 11),
        method: PayoutMethod::BankTransfer,
        reference: Some("TRX-SYNTH-1".to_owned()),
        note: Some("Synthetic".to_owned()),
    };
    let loan = loans::lifecycle::disburse(&w.loans, &hr, &meta(), loan.id, &paid)
        .await
        .unwrap();
    assert_eq!(loan.stage, LoanStage::Repaying);
    assert_eq!(loan.installments[0].due_month, "2027-01");
    assert_eq!(loan.installments[6].due_month, "2027-07");
    assert_eq!(loan.schedule_version, 2);
    assert_balanced(&loan);
    assert_eq!(notices(&w, &w.staff, "LOAN_SHIFTED").await, 1);
    assert_eq!(notices(&w, &w.staff, "LOAN_DISBURSED").await, 1);
    // Once only.
    let again = loans::lifecycle::disburse(&w.loans, &hr, &meta(), loan.id, &paid)
        .await
        .unwrap_err();
    assert_eq!(code(&again), "ALREADY_DISBURSED");

    // §23 check 4: postpone seq 2 → after the last month; a third one this year is refused.
    let postpone = |seqs: Vec<i32>, version: i32| PostponeInput {
        installment_seqs: seqs,
        reason: "Synthetic postpone reason".to_owned(),
        schedule_version: version,
    };
    let loan = loans::lifecycle::postpone(&w.loans, &hr, &meta(), loan.id, &postpone(vec![2], 2))
        .await
        .unwrap();
    let second = loan.installments.iter().find(|i| i.seq == 2).unwrap();
    assert_eq!(second.due_month, "2027-08");
    assert_eq!(second.postponed_from_month.as_deref(), Some("2027-02"));
    assert_eq!(second.state, InstallmentState::Postponed);
    assert_balanced(&loan);
    // A retry with the old version changes nothing.
    let stale = loans::lifecycle::postpone(&w.loans, &hr, &meta(), loan.id, &postpone(vec![3], 2))
        .await
        .unwrap_err();
    assert_eq!(code(&stale), "STALE");
    let loan = loans::lifecycle::postpone(&w.loans, &hr, &meta(), loan.id, &postpone(vec![3], 3))
        .await
        .unwrap();
    let limit = loans::lifecycle::postpone(&w.loans, &hr, &meta(), loan.id, &postpone(vec![4], 4))
        .await
        .unwrap_err();
    assert_eq!(code(&limit), "POSTPONE_LIMIT");
    // An installment a calculated run holds never moves.
    hold(&w, loan.id, 1, Some(december)).await;
    let held =
        loans::lifecycle::postpone(&w.loans, &owner, &meta(), loan.id, &postpone(vec![1], 4))
            .await
            .unwrap_err();
    assert_eq!(code(&held), "IN_PAYROLL");
    hold(&w, loan.id, 1, None).await;

    // §23 check 5: reschedule the free balance from March at 1,000.00 a month.
    let free: i64 = loan
        .installments
        .iter()
        .filter(|i| i.status == InstallmentStatus::Scheduled)
        .map(|i| i.amount.halalas())
        .sum();
    let loan = loans::lifecycle::reschedule(
        &w.loans,
        &hr,
        &meta(),
        loan.id,
        &RescheduleInput {
            from_month: "2027-03".to_owned(),
            installment_count: None,
            monthly_amount: Some(Money::from_halalas(100_000)),
            reason: "Synthetic reschedule reason".to_owned(),
            schedule_version: 4,
        },
    )
    .await
    .unwrap();
    assert_balanced(&loan);
    let open: Vec<&loans::loans::LoanInstallment> = loan
        .installments
        .iter()
        .filter(|i| i.status == InstallmentStatus::Scheduled)
        .collect();
    assert_eq!(open.iter().map(|i| i.amount.halalas()).sum::<i64>(), free);
    assert!(open.iter().all(|i| i.schedule_version == 5));
    assert_eq!(open[0].due_month, "2027-03");
    assert!(
        loan.installments
            .iter()
            .any(|i| i.state == InstallmentState::Rescheduled)
    );

    // The employee asks to postpone; HR approves; the system applies it.
    let change = loans::changes::create(
        &w.loans,
        &staff,
        &meta(),
        loan.id,
        &LoanChangeInput {
            kind: LoanChangeKind::Postpone,
            installment_seqs: Some(vec![open[0].seq]),
            installment_count: None,
            monthly_amount: None,
            from_month: None,
            amount: None,
            effect: None,
            intended_on: None,
            reason: Some("سبب تجريبي".to_owned()),
        },
    )
    .await
    .unwrap();
    assert_eq!(change.status, LoanChangeStatus::Pending);
    let twice = loans::changes::create(
        &w.loans,
        &staff,
        &meta(),
        loan.id,
        &LoanChangeInput {
            kind: LoanChangeKind::Settle,
            installment_seqs: None,
            installment_count: None,
            monthly_amount: None,
            from_month: None,
            amount: None,
            effect: None,
            intended_on: None,
            reason: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(code(&twice), "PENDING_REQUEST");
    decide_all(
        &w.loans.approvals,
        &w,
        change.approval_request_id.unwrap(),
        &[&w.hr, &w.owner],
    )
    .await;
    drain(&w).await;
    let changes = loans::changes::list(&w.loans, &hr, loan.id).await.unwrap();
    // The yearly limit (2) is used up by HR's postpones: approved but not applied.
    assert_eq!(changes.items[0].status, LoanChangeStatus::NotApplied);
    assert_eq!(
        changes.items[0].outcome_code.as_deref(),
        Some("POSTPONE_LIMIT")
    );
    assert_eq!(notices(&w, &w.staff, "LOAN_CHANGE_DECIDED").await, 1);
    let loan = loans::loans::get(&w.loans, &hr, loan.id).await.unwrap();
    assert_balanced(&loan);

    // §23 check 6: a partial payment of whole installments settles the last ones.
    let last_two: i64 = {
        let mut open: Vec<&loans::loans::LoanInstallment> = loan
            .installments
            .iter()
            .filter(|i| i.status == InstallmentStatus::Scheduled)
            .collect();
        open.sort_by(|a, b| a.due_month.cmp(&b.due_month));
        open.iter().rev().take(2).map(|i| i.amount.halalas()).sum()
    };
    let settle = |amount: Option<i64>, version: i32| SettleInput {
        amount: amount.map(Money::from_halalas),
        effect: Some(SettleEffect::FewerInstallments),
        paid_on: civil(2026, 12, 10),
        method: PayoutMethod::Cash,
        reference: None,
        note: None,
        schedule_version: version,
        change_request_id: None,
        idempotency_key: None,
    };
    let version = loan.schedule_version;
    let partial = loans::lifecycle::settle(
        &w.loans,
        &hr,
        &meta(),
        loan.id,
        Some(&settle(Some(last_two), version)),
    )
    .await
    .unwrap();
    assert_eq!(partial.settled_amount.halalas(), last_two);
    assert!(partial.payment_id.is_some());
    assert_balanced(&partial.loan);
    // A partial amount that is not whole installments re-plans the rest at the same instalment.
    let loan = partial.loan;
    let odd = loans::lifecycle::settle(
        &w.loans,
        &hr,
        &meta(),
        loan.id,
        Some(&settle(Some(100_001), loan.schedule_version)),
    )
    .await
    .unwrap();
    assert_balanced(&odd.loan);
    assert_eq!(odd.loan.status, LoanStatus::Active);

    // Two clicks on the full payment at once: exactly one goes through.
    let version = odd.loan.schedule_version;
    let full = settle(None, version);
    let m = meta();
    let (a, b) = tokio::join!(
        loans::lifecycle::settle(&w.loans, &hr, &m, loan.id, Some(&full)),
        loans::lifecycle::settle(&w.loans, &owner, &m, loan.id, Some(&full)),
    );
    assert!(a.is_ok() != b.is_ok(), "exactly one settlement");
    let done = loans::loans::get(&w.loans, &hr, loan.id).await.unwrap();
    assert_eq!(done.status, LoanStatus::Completed);
    assert_eq!(done.stage, LoanStage::Repaid);
    assert_eq!(done.completed_via, Some(CompletedVia::EarlySettlement));
    assert_eq!(done.repaid.halalas(), 500_000);
    assert_balanced(&done);
    assert_eq!(notices(&w, &w.staff, "LOAN_COMPLETED").await, 1);

    // History and statement.
    let timeline = loans::timeline::timeline(&w.loans, &staff, loan.id)
        .await
        .unwrap();
    let kinds: Vec<LoanEventKind> = timeline.items.iter().map(|e| e.kind).collect();
    for kind in [
        LoanEventKind::Requested,
        LoanEventKind::Approved,
        LoanEventKind::Disbursed,
        LoanEventKind::Shifted,
        LoanEventKind::Postponed,
        LoanEventKind::Rescheduled,
        LoanEventKind::ChangeRequested,
        LoanEventKind::ChangeDecided,
        LoanEventKind::SettledEarly,
        LoanEventKind::Completed,
    ] {
        assert!(kinds.contains(&kind), "{kind:?}");
    }
    let pdf = loans::statement::pdf(&w.loans, &staff, &meta(), loan.id, StatementLanguage::Ar)
        .await
        .unwrap();
    assert!(pdf.bytes.starts_with(b"%PDF"));

    // HR totals come from the server, over every matching loan.
    let summary = loans::loans::summary(&w.loans, &officer, LoanFilter::default())
        .await
        .unwrap();
    assert_eq!(summary.count, 1);
    assert_eq!(summary.principal_total.halalas(), 500_000);
    assert_eq!(summary.repaid_total.halalas(), 500_000);
    w.db.drop_database().await;
}

/// Sets (or clears) the payroll run holding installment `seq` (as a calculated run does).
async fn hold(w: &World, loan: Uuid, seq: i32, run: Option<Uuid>) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE loan_installments SET payroll_run_id = $3 WHERE tenant_id = $1 AND loan_id = $2 AND seq = $4",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(loan)
    .bind(run)
    .bind(seq)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn nobody_acts_on_his_own_loan_and_payout_happens_once() {
    let w = world().await;
    let (hr, owner) = (caller(&w.hr), caller(&w.owner));
    // HR's own advance (junior is linked to `hr`): the engine never lets him approve it, and he
    // can neither pay it out nor cancel it.
    let own = approved(
        &w,
        &w.hr,
        &LoanInput {
            kind: LoanKind::Advance,
            loan_type_id: None,
            // 15 % of his wage: his own yes (T-0228).
            consent: Some(true),
            ..input(None, 200_000, 1, "2027-01")
        },
    )
    .await;
    assert_eq!(own.employee_id, w.junior);
    assert_eq!(own.stage, LoanStage::AwaitingPayout);
    let paid = DisburseInput {
        paid_on: civil(2026, 12, 11),
        method: PayoutMethod::Cash,
        reference: None,
        note: None,
    };
    let error = loans::lifecycle::disburse(&w.loans, &hr, &meta(), own.id, &paid)
        .await
        .unwrap_err();
    assert_eq!(code(&error), "OWN_LOAN");
    let error = loans::lifecycle::cancel(
        &w.loans,
        &hr,
        &meta(),
        own.id,
        &CancelLoanInput {
            reason: "Synthetic cancel reason".to_owned(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(code(&error), "OWN_LOAN");
    // Two payouts at once (owner + owner): exactly one is recorded.
    let m = meta();
    let (a, b) = tokio::join!(
        loans::lifecycle::disburse(&w.loans, &owner, &m, own.id, &paid),
        loans::lifecycle::disburse(&w.loans, &owner, &m, own.id, &paid),
    );
    assert!(a.is_ok() != b.is_ok(), "exactly one payout");
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM loan_events WHERE tenant_id = $1 AND loan_id = $2 AND kind = 'DISBURSED'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(own.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(events, 1);
    // The database refuses a second payment record and cancelling a paid-out loan.
    let refused =
        sqlx::query("UPDATE loans SET disbursement_ref = 'X' WHERE tenant_id = $1 AND id = $2")
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(own.id)
            .execute(&mut *tx)
            .await;
    assert!(refused.is_err());
    tx.rollback().await.unwrap();

    // A second approved loan, not paid out: cancelled by the owner; its schedule is cancelled.
    let other = approved(&w, &w.staff, &input(None, 120_000, 3, "2027-01")).await;
    let cancelled = loans::lifecycle::cancel(
        &w.loans,
        &owner,
        &meta(),
        other.id,
        &CancelLoanInput {
            reason: "Synthetic cancel reason".to_owned(),
        },
    )
    .await
    .unwrap();
    assert_eq!(cancelled.stage, LoanStage::Cancelled);
    assert!(
        cancelled
            .installments
            .iter()
            .all(|i| i.status == InstallmentStatus::Cancelled)
    );

    // The one-active policy (off by default): on, a second open request is refused.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'loans.one_active', 'boolean', 'true')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let first = loans::loans::request(
        &w.loans,
        &caller(&w.staff),
        &meta(),
        &input(None, 100_000, 1, "2027-01"),
    )
    .await
    .unwrap();
    let error = loans::loans::request(
        &w.loans,
        &caller(&w.staff),
        &meta(),
        &input(None, 100_000, 1, "2027-02"),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(code(&error), "ONE_ACTIVE");
    assert_eq!(first.stage, LoanStage::AwaitingApproval);
    w.db.drop_database().await;
}

/// The guard of «nobody's deductions change»: a loan written before migration 0036 keeps its
/// schedule, counts as paid out, and a payroll run holds exactly what it held before, to the
/// halala; a loan written after 0036 waits for its payment record.
#[tokio::test]
async fn loans_from_before_0036_keep_their_schedule_and_deductions() {
    let db = TestDb::create_empty().await;
    let migrator = db.migrator();
    db::migrations::MIGRATOR.run_to(34, migrator).await.unwrap();
    let t = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, 'شركة', 'Synthetic Co')")
        .bind(t)
        .execute(migrator)
        .await
        .unwrap();
    let mut tx = migrator.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(t.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'E') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) VALUES \
         ($1, 'OLD1', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $2) RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let loan: Uuid = sqlx::query_scalar(
        "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
         VALUES ($1, $2, 'LOAN', 1000000, 3, DATE '2026-11-01') RETURNING id",
    )
    .bind(t)
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for planned in loans::schedule::plan(1_000_000, 3, date(2026, 11, 1)) {
        sqlx::query(
            "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(t)
        .bind(loan)
        .bind(planned.seq)
        .bind(planned.due_month)
        .bind(planned.amount)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    sqlx::query("UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE id = $1")
        .bind(loan)
        .execute(&mut *tx)
        .await
        .unwrap();
    // T-0163 (s392-2): an advance still PENDING (in approval) when 0036 runs.
    let pending: Uuid = sqlx::query_scalar(
        "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
         VALUES ($1, $2, 'ADVANCE', 250050, 1, DATE '2026-12-01') RETURNING id",
    )
    .bind(t)
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) VALUES ($1, $2, 1, DATE '2026-12-01', 250050)",
    )
    .bind(t)
    .bind(pending)
    .execute(&mut *tx)
    .await
    .unwrap();
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
         VALUES ($1, $2, DATE '2026-12-01', DATE '2026-12-31') RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let schedule = |rows: Vec<(i32, NaiveDate, i64, String)>| rows;
    let read = "SELECT seq, due_month, amount, status FROM loan_installments WHERE loan_id = $1 ORDER BY seq";
    let mut tx = migrator.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(t.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let before = schedule(
        sqlx::query_as(read)
            .bind(loan)
            .fetch_all(&mut *tx)
            .await
            .unwrap(),
    );
    tx.commit().await.unwrap();

    // Upgrade (0035 belongs to T-0148 and may be missing on this branch).
    db::migrations::MIGRATOR.run(migrator).await.unwrap();

    let tenant = TenantContext {
        tenant_id: TenantId::from_uuid(t),
    };
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let after = schedule(
        sqlx::query_as(read)
            .bind(loan)
            .fetch_all(&mut *tx)
            .await
            .unwrap(),
    );
    assert_eq!(before, after, "the schedule is unchanged to the halala");
    let (required, version): (bool, i32) =
        sqlx::query_as("SELECT payout_required, schedule_version FROM loans WHERE id = $1")
            .bind(loan)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert!(!required, "a loan from before 0036 counts as paid out");
    assert_eq!(version, 1);
    // The December run holds the November and December installments, as before T-0154.
    let budgets = std::collections::HashMap::from([(employee, i64::MAX / 4)]);
    let held = loans::payroll::hold_for_run(&mut tx, run, date(2026, 12, 1), &budgets, false)
        .await
        .unwrap();
    let expected: i64 = before
        .iter()
        .filter(|(_, month, _, _)| *month <= date(2026, 12, 1))
        .map(|(_, _, amount, _)| amount)
        .sum();
    assert_eq!(held[&employee].total(), expected);
    assert_eq!(
        held[&employee].lines,
        vec![("LOAN_INSTALLMENT".to_owned(), 666_666)]
    );
    // T-0163 (s392-2, spec 13 §20.1): the advance PENDING at upgrade keeps the pre-T-0154 rule.
    // It counts as paid out (`payout_required = false`, no payment record can be written for
    // it), so once approved the next calculation deducts it like before: 2,500.50 to the halala.
    let (status, required): (String, bool) =
        sqlx::query_as("SELECT status, payout_required FROM loans WHERE id = $1")
            .bind(pending)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(status, "PENDING");
    assert!(!required, "a loan pending at upgrade counts as paid out");
    // Approved: the same UPDATE the decision job runs.
    sqlx::query("UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE id = $1")
        .bind(pending)
        .execute(&mut *tx)
        .await
        .unwrap();
    let held = loans::payroll::hold_for_run(&mut tx, run, date(2026, 12, 1), &budgets, false)
        .await
        .unwrap();
    let mut lines = held[&employee].lines.clone();
    lines.sort();
    assert_eq!(
        lines,
        vec![
            ("ADVANCE_RECOVERY".to_owned(), 250_050),
            ("LOAN_INSTALLMENT".to_owned(), 666_666),
        ]
    );
    assert_eq!(held[&employee].total(), expected + 250_050);
    // A loan written after 0036 waits for its payment record.
    let fresh: Uuid = sqlx::query_scalar(
        "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
         VALUES ($1, $2, 'ADVANCE', 50000, 1, DATE '2026-12-01') RETURNING id",
    )
    .bind(t)
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let required: bool = sqlx::query_scalar("SELECT payout_required FROM loans WHERE id = $1")
        .bind(fresh)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(required);
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

// --- T-0164: payroll never locks with changed loan deductions -----------------------------------

/// The senior's 3,000.00 loan in 3 from March 2027, paid out on the 11th of December (no shift).
async fn march_loan(w: &World) -> Loan {
    let loan = approved(w, &w.staff, &input(None, 300_000, 3, "2027-03")).await;
    loans::lifecycle::disburse(
        &w.loans,
        &caller(&w.hr),
        &meta(),
        loan.id,
        &DisburseInput {
            paid_on: civil(2026, 12, 11),
            method: PayoutMethod::Cash,
            reference: None,
            note: None,
        },
    )
    .await
    .unwrap()
}

/// HR reschedules the free balance into 3 installments from `from` ("YYYY-MM").
async fn reschedule_from(w: &World, loan: &Loan, from: &str) -> Result<Loan, kernel::AppError> {
    loans::lifecycle::reschedule(
        &w.loans,
        &caller(&w.hr),
        &meta(),
        loan.id,
        &RescheduleInput {
            from_month: from.to_owned(),
            installment_count: Some(3),
            monthly_amount: None,
            reason: "سبب تجريبي".to_owned(),
            schedule_version: loan.schedule_version,
        },
    )
    .await
}

/// Sends a calculated run for approval and lets the owner approve it (APPROVED, not locked).
async fn approve_run(w: &World, run: Uuid) {
    let reviewed = payroll::runs::review(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    decide_all(
        &w.payroll.attendance.approvals,
        w,
        reviewed.approval_request_id.unwrap(),
        &[&w.owner],
    )
    .await;
    drain(w).await;
}

/// The month of the earliest SCHEDULED installment.
fn first_open(loan: &Loan) -> String {
    loan.installments
        .iter()
        .filter(|i| i.status == InstallmentStatus::Scheduled)
        .map(|i| i.due_month.clone())
        .min()
        .unwrap()
}

async fn run_status(w: &World, run: Uuid) -> RunStatus {
    payroll::runs::get(&w.payroll, &caller(&w.hr), run)
        .await
        .unwrap()
        .status
}

/// The refusal of a stale run: `run`/`INPUTS_CHANGED` + the senior (LN01) as `LOAN_CHANGED`.
fn assert_inputs_changed(error: &kernel::AppError) {
    assert_eq!(error.code, ErrorCode::Conflict);
    let details: Vec<(&str, &str)> = error
        .details
        .iter()
        .map(|d| (d.field.as_str(), d.code.as_str()))
        .collect();
    assert_eq!(
        details,
        vec![("run", "INPUTS_CHANGED"), ("employee:LN01", "LOAN_CHANGED")]
    );
}

/// Recalculates, approves and locks `run`; returns the senior's loan line of it.
async fn recalculate_and_lock(w: &World, run: Uuid) -> Option<i64> {
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    approve_run(w, run).await;
    let locked = payroll::runs::lock(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
    payslip_line(w, run, w.senior, "LOAN_INSTALLMENT").await
}

/// T-0164 (s394-2): February is calculated (the loan starts in March: nothing held), then HR
/// moves the schedule to start in February (still open). The stale run cannot even be sent: 409
/// `INPUTS_CHANGED` (T-0217; the next tests have the lock's own check). Recalculated it locks with
/// the installment, and March takes one installment, not two. The other employee (no loan) is
/// untouched throughout.
#[tokio::test]
async fn a_run_calculated_before_a_loan_change_never_locks_with_the_old_deductions() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let february = calculated_run(&w, "2027-02").await;
    assert_eq!(
        payslip_line(&w, february, w.senior, "LOAN_INSTALLMENT").await,
        None
    );
    let moved = reschedule_from(&w, &loan, "2027-02").await.unwrap();
    assert_eq!(first_open(&moved), "2027-02");
    assert_balanced(&moved);

    let error = payroll::runs::review(&w.payroll, &caller(&w.hr), &meta(), february)
        .await
        .unwrap_err();
    assert_inputs_changed(&error);
    assert_eq!(run_status(&w, february).await, RunStatus::Calculated);
    let still = loans::loans::get(&w.loans, &caller(&w.hr), loan.id)
        .await
        .unwrap();
    assert!(
        still
            .installments
            .iter()
            .all(|i| i.status != InstallmentStatus::Deducted),
        "nothing deducted by the refused run"
    );

    assert_eq!(recalculate_and_lock(&w, february).await, Some(100_000));
    assert_eq!(
        payslip_line(&w, february, w.junior, "LOAN_INSTALLMENT").await,
        None
    );
    let march = calculated_run(&w, "2027-03").await;
    assert_eq!(
        payslip_line(&w, march, w.senior, "LOAN_INSTALLMENT").await,
        Some(100_000)
    );
    w.db.drop_database().await;
}

/// T-0164: an APPROVED month counts as closed for loan changes, like a LOCKED one.
#[tokio::test]
async fn a_loan_change_against_an_approved_month_is_refused() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let february = calculated_run(&w, "2027-02").await;
    approve_run(&w, february).await;
    assert_eq!(run_status(&w, february).await, RunStatus::Approved);

    let error = reschedule_from(&w, &loan, "2027-02").await.unwrap_err();
    assert_eq!(code(&error), "LOCKED_MONTH");
    let after = loans::loans::get(&w.loans, &caller(&w.hr), loan.id)
        .await
        .unwrap();
    assert_eq!(after.schedule_version, loan.schedule_version);
    // The approved run locks as before: it holds nothing of this loan, nothing changed.
    let locked = payroll::runs::lock(&w.payroll, &caller(&w.hr), &meta(), february)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
    w.db.drop_database().await;
}

/// T-0164 (s394-1): a loan change and a payroll transition of the same month at the same moment,
/// in both orders. Every transition holds its run `FOR UPDATE` for its whole transaction (as
/// below); the change's month check meets that lock.
/// - Transition first: the change is refused at once (409 `PAYROLL_BUSY`), nothing moved.
/// - Change first: the sending waits for the change to commit, and then sees it (`INPUTS_CHANGED`). After recalculation:
///   one installment in February, one in March. Once February is sent, no change can come before its approval (l951-1).
#[tokio::test]
async fn a_loan_change_and_a_payroll_transition_at_the_same_moment() {
    use loans::PayrollMonths;

    let w = world().await;
    let loan = march_loan(&w).await;
    let february = calculated_run(&w, "2027-02").await;
    let tenant = *w.tenant.tenant_id.as_uuid();

    // Transition first: a payroll transaction holds the February run.
    let mut payroll_tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("SELECT id FROM payroll_runs WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tenant)
        .bind(february)
        .execute(&mut *payroll_tx)
        .await
        .unwrap();
    let error = reschedule_from(&w, &loan, "2027-02").await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(code(&error), "PAYROLL_BUSY");
    payroll_tx.commit().await.unwrap();
    let after = loans::loans::get(&w.loans, &caller(&w.hr), loan.id)
        .await
        .unwrap();
    assert_eq!(after.schedule_version, loan.schedule_version);
    assert_eq!(first_open(&after), "2027-03");

    // Change first: the change holds the runs (February is calculated: open) and has written, not yet committed, while
    // the run is sent.
    let mut change_tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let runs = payroll::time_locks::LockedMonths
        .hold_runs(&mut change_tx, w.senior, date(2027, 2, 1), &[])
        .await
        .unwrap();
    assert_eq!(runs.len(), 1);
    assert!(runs[0].open);
    // As a reschedule writes it: the free row is cancelled and a new one is added (a row never
    // moves earlier).
    sqlx::query(
        "UPDATE loan_installments SET status = 'CANCELLED', cancel_reason = 'RESCHEDULED', closed_at = now() \
         WHERE tenant_id = $1 AND loan_id = $2 AND seq = 3",
    )
    .bind(tenant)
    .bind(loan.id)
    .execute(&mut *change_tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount, schedule_version) \
         VALUES ($1, $2, 4, '2027-02-01', 100000, $3)",
    )
    .bind(tenant)
    .bind(loan.id)
    .bind(loan.schedule_version + 1)
    .execute(&mut *change_tx)
    .await
    .unwrap();
    let (hr, m) = (caller(&w.hr), meta());
    let mut sending = Box::pin(payroll::runs::review(&w.payroll, &hr, &m, february));
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(500), &mut sending)
            .await
            .is_err(),
        "the sending waits for the loan change"
    );
    change_tx.commit().await.unwrap();
    assert_inputs_changed(&sending.await.unwrap_err());
    assert_eq!(run_status(&w, february).await, RunStatus::Calculated);

    // Neither lost nor doubled.
    assert_eq!(recalculate_and_lock(&w, february).await, Some(100_000));
    let march = calculated_run(&w, "2027-03").await;
    assert_eq!(
        payslip_line(&w, march, w.senior, "LOAN_INSTALLMENT").await,
        Some(100_000)
    );
    w.db.drop_database().await;
}

// --- T-0166: an approved loan change always ends in a visible state -----------------------------

/// A worker like [`drain`]'s (3 attempts per decision job), whose loans decision retries come
/// after `backoff` instead of the real 30 s.
fn worker_with_backoff(w: &World, backoff: std::time::Duration) -> Worker {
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
            jobs::JobOptions {
                backoff: jobs::Backoff {
                    base: backoff,
                    max: backoff,
                },
                timeout: std::time::Duration::from_secs(30),
            },
        )
        .unwrap();
    for kind in [
        payroll::decision::DECISION_JOB,
        loans::decision::DECISION_JOB,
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
    Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("loans-change-busy-test"),
    )
    .unwrap()
}

/// Runs every job that is due now.
async fn run_due(worker: &Worker) {
    for _ in 0..30 {
        if worker.run_once().await.unwrap() == 0 {
            break;
        }
    }
}

/// The employee asks to reschedule `loan` from February 2027; HR and the owner approve it (the
/// decision job is not run yet).
async fn approved_reschedule_request(w: &World, loan: &Loan) -> Uuid {
    let change = loans::changes::create(
        &w.loans,
        &caller(&w.staff),
        &meta(),
        loan.id,
        &LoanChangeInput {
            kind: LoanChangeKind::Reschedule,
            installment_seqs: None,
            installment_count: Some(3),
            monthly_amount: None,
            from_month: Some("2027-02".to_owned()),
            amount: None,
            effect: None,
            intended_on: None,
            reason: Some("سبب تجريبي".to_owned()),
        },
    )
    .await
    .unwrap();
    let approval = change.approval_request_id.unwrap();
    decide_all(&w.loans.approvals, w, approval, &[&w.hr, &w.owner]).await;
    approval
}

/// A payroll transaction holding the run (as every run transition does), so the change's month
/// check answers `PAYROLL_BUSY`.
async fn hold_run(w: &World, run: Uuid) -> db::TenantTx {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("SELECT id FROM payroll_runs WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

async fn change_of(w: &World, loan: Uuid) -> loans::changes::LoanChangeRequest {
    let mut changes = loans::changes::list(&w.loans, &caller(&w.hr), loan)
        .await
        .unwrap();
    assert_eq!(changes.items.len(), 1);
    changes.items.remove(0)
}

/// T-0166 (s395-1): payroll is busy on the first attempt and free on the next: the change is
/// applied on the retry, exactly once (running the decision again changes nothing).
#[tokio::test]
async fn a_change_retried_after_payroll_was_busy_is_applied_once() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let february = calculated_run(&w, "2027-02").await;
    let approval = approved_reschedule_request(&w, &loan).await;
    let worker = worker_with_backoff(&w, std::time::Duration::from_millis(300));

    // First attempt: February is busy -> the job is retried later, the request is still PENDING.
    let payroll_tx = hold_run(&w, february).await;
    run_due(&worker).await;
    assert_eq!(
        change_of(&w, loan.id).await.status,
        LoanChangeStatus::Pending
    );
    payroll_tx.commit().await.unwrap();
    let unchanged = loans::loans::get(&w.loans, &caller(&w.hr), loan.id)
        .await
        .unwrap();
    assert_eq!(unchanged.schedule_version, loan.schedule_version);

    // The retry, with payroll free: applied.
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    run_due(&worker).await;
    let change = change_of(&w, loan.id).await;
    assert_eq!(change.status, LoanChangeStatus::Applied);
    assert_eq!(change.outcome_code, None);
    let after = loans::loans::get(&w.loans, &caller(&w.hr), loan.id)
        .await
        .unwrap();
    assert_eq!(after.schedule_version, loan.schedule_version + 1);
    assert_eq!(first_open(&after), "2027-02");
    assert_balanced(&after);
    assert_eq!(notices(&w, &w.staff, "LOAN_CHANGE_DECIDED").await, 1);

    // The same decision delivered again (a duplicate or late retry) is a no-op.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let copied = sqlx::query(
        "INSERT INTO jobs (tenant_id, kind, payload, max_attempts) \
         SELECT tenant_id, kind, payload, 3 FROM jobs \
         WHERE kind = $1 AND payload -> 'event' ->> 'request_id' = $2",
    )
    .bind(loans::decision::DECISION_JOB.as_str())
    .bind(approval.to_string())
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(copied.rows_affected(), 1);
    tx.commit().await.unwrap();
    run_due(&worker).await;
    let again = loans::loans::get(&w.loans, &caller(&w.hr), loan.id)
        .await
        .unwrap();
    assert_eq!(again.schedule_version, after.schedule_version);
    assert_eq!(again.installments.len(), after.installments.len());
    assert_eq!(
        change_of(&w, loan.id).await.status,
        LoanChangeStatus::Applied
    );
    assert_eq!(notices(&w, &w.staff, "LOAN_CHANGE_DECIDED").await, 1);
    w.db.drop_database().await;
}

/// T-0166 (s395-1): payroll stays busy for every attempt. The last attempt records NOT_APPLIED
/// (`PAYROLL_BUSY`) and tells the employee, as any other NOT_APPLIED; the schedule is untouched.
#[tokio::test]
async fn a_change_whose_retries_run_out_on_busy_payroll_ends_not_applied() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let february = calculated_run(&w, "2027-02").await;
    approved_reschedule_request(&w, &loan).await;
    let worker = worker_with_backoff(&w, std::time::Duration::from_millis(1));

    let payroll_tx = hold_run(&w, february).await;
    let mut status = LoanChangeStatus::Pending;
    for _ in 0..100 {
        run_due(&worker).await;
        status = change_of(&w, loan.id).await.status;
        if status != LoanChangeStatus::Pending {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    payroll_tx.commit().await.unwrap();

    assert_eq!(status, LoanChangeStatus::NotApplied);
    let change = change_of(&w, loan.id).await;
    assert_eq!(change.outcome_code.as_deref(), Some("PAYROLL_BUSY"));
    assert!(change.decided_at.is_some());
    let after = loans::loans::get(&w.loans, &caller(&w.hr), loan.id)
        .await
        .unwrap();
    assert_eq!(after.schedule_version, loan.schedule_version);
    assert_eq!(after.installments.len(), loan.installments.len());
    assert_eq!(first_open(&after), "2027-03");
    assert_balanced(&after);
    assert_eq!(notices(&w, &w.staff, "LOAN_CHANGE_DECIDED").await, 1);
    // Nothing is left to retry: the change stays NOT_APPLIED.
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    run_due(&worker).await;
    assert_eq!(
        change_of(&w, loan.id).await.status,
        LoanChangeStatus::NotApplied
    );
    w.db.drop_database().await;
}

// --- T-0193: one early payment, the figures before the payout, what the approver is shown --------

fn asks(kind: LoanChangeKind) -> LoanChangeInput {
    LoanChangeInput {
        kind,
        installment_seqs: None,
        installment_count: None,
        monthly_amount: None,
        from_month: None,
        amount: None,
        effect: None,
        intended_on: None,
        reason: Some("سبب تجريبي".to_owned()),
    }
}

async fn ask(
    w: &World,
    loan: Uuid,
    change: &LoanChangeInput,
) -> Result<loans::changes::LoanChangeRequest, kernel::AppError> {
    loans::changes::create(&w.loans, &caller(&w.staff), &meta(), loan, change).await
}

/// The approvers say yes (the decision job is not run).
async fn say_yes(w: &World, change: &loans::changes::LoanChangeRequest) {
    let approval = change.approval_request_id.unwrap();
    decide_all(&w.loans.approvals, w, approval, &[&w.hr, &w.owner]).await;
}

async fn change_by_id(w: &World, loan: Uuid, id: Uuid) -> loans::changes::LoanChangeRequest {
    loans::changes::list(&w.loans, &caller(&w.hr), loan)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|c| c.id == id)
        .unwrap()
}

/// A cash payment of `amount` against the schedule `loan` shows.
fn payment(loan: &Loan, amount: i64, request: Option<Uuid>) -> SettleInput {
    SettleInput {
        amount: Some(Money::from_halalas(amount)),
        effect: None,
        paid_on: civil(2026, 12, 11),
        method: PayoutMethod::Cash,
        reference: None,
        note: None,
        schedule_version: loan.schedule_version,
        change_request_id: request,
        idempotency_key: None,
    }
}

async fn loan_of(w: &World, id: Uuid) -> Loan {
    loans::loans::get(&w.loans, &caller(&w.hr), id)
        .await
        .unwrap()
}

async fn payments(w: &World, loan: Uuid) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM loan_payments WHERE tenant_id = $1 AND loan_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(loan)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    count
}

/// While an approved early payment waits to be recorded, it can only be recorded on its request,
/// and only once, whoever tries and however many at the same moment.
#[tokio::test]
async fn an_approved_early_payment_is_recorded_once_and_only_on_its_request() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let (hr, owner) = (caller(&w.hr), caller(&w.owner));
    let m = meta();
    let mut wanted = asks(LoanChangeKind::Settle);
    wanted.amount = Some(Money::from_halalas(100_000));
    let change = ask(&w, loan.id, &wanted).await.unwrap();
    say_yes(&w, &change).await;
    drain(&w).await;
    assert_eq!(
        change_of(&w, loan.id).await.status,
        LoanChangeStatus::Approved
    );

    // Not linked: refused with and without a body, and nothing is written.
    let unlinked = payment(&loan, 100_000, None);
    for input in [Some(&unlinked), None] {
        let refused = loans::lifecycle::settle(&w.loans, &hr, &m, loan.id, input)
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::Conflict);
        assert_eq!(refused.details[0].field, "change_request_id");
        assert_eq!(code(&refused), "APPROVED_REQUEST_OPEN");
    }
    // Nor a second request for the same money.
    let twice = ask(&w, loan.id, &wanted).await.unwrap_err();
    assert_eq!(code(&twice), "PENDING_REQUEST");
    // No right, and another company.
    let linked = payment(&loan, 100_000, Some(change.id));
    let officer = caller(&w.officer);
    let refused = loans::lifecycle::settle(&w.loans, &officer, &m, loan.id, Some(&linked))
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let elsewhere = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        elsewhere,
        DefaultRole::HrAdmin,
    )
    .await;
    for input in [Some(&linked), Some(&unlinked), None] {
        let refused = loans::lifecycle::settle(&w.loans, &caller(&stranger), &m, loan.id, input)
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::NotFound);
    }
    assert_eq!(payments(&w, loan.id).await, 0);
    assert_eq!(
        loan_of(&w, loan.id).await.schedule_version,
        loan.schedule_version
    );

    // Two windows at once, one through the request and one beside it: only the linked one.
    let (through, beside) = tokio::join!(
        loans::lifecycle::settle(&w.loans, &hr, &m, loan.id, Some(&linked)),
        loans::lifecycle::settle(&w.loans, &owner, &m, loan.id, Some(&unlinked)),
    );
    let paid = through.unwrap();
    assert!(["APPROVED_REQUEST_OPEN", "STALE"].contains(&code(&beside.unwrap_err())));
    assert_eq!(paid.settled_amount.halalas(), 100_000);
    assert_balanced(&paid.loan);
    assert_eq!(payments(&w, loan.id).await, 1);
    assert_eq!(
        change_of(&w, loan.id).await.status,
        LoanChangeStatus::Applied
    );
    // The same click again.
    let retry = loans::lifecycle::settle(&w.loans, &hr, &m, loan.id, Some(&linked))
        .await
        .unwrap_err();
    assert_eq!(code(&retry), "STALE");

    // The next request, recorded by two people at the same moment through the request itself.
    let next = ask(&w, loan.id, &wanted).await.unwrap();
    say_yes(&w, &next).await;
    drain(&w).await;
    let linked = payment(&paid.loan, 100_000, Some(next.id));
    let (a, b) = tokio::join!(
        loans::lifecycle::settle(&w.loans, &hr, &m, loan.id, Some(&linked)),
        loans::lifecycle::settle(&w.loans, &owner, &m, loan.id, Some(&linked)),
    );
    assert!(a.is_ok() != b.is_ok(), "exactly one payment");
    assert_eq!(payments(&w, loan.id).await, 2);
    let after = loan_of(&w, loan.id).await;
    assert_eq!(after.outstanding.halalas(), 100_000);
    assert_balanced(&after);
    w.db.drop_database().await;
}

/// HR records the payment while the employee's request still waits for its approver: the request is
/// closed at its approval instead of waiting for the same money again.
#[tokio::test]
async fn an_early_payment_recorded_before_the_approval_closes_the_request() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let hr = caller(&w.hr);
    let m = meta();
    let mut wanted = asks(LoanChangeKind::Settle);
    wanted.amount = Some(Money::from_halalas(100_000));
    let first = ask(&w, loan.id, &wanted).await.unwrap();
    let unlinked = payment(&loan, 100_000, None);
    let paid = loans::lifecycle::settle(&w.loans, &hr, &m, loan.id, Some(&unlinked))
        .await
        .unwrap()
        .loan;
    say_yes(&w, &first).await;
    drain(&w).await;
    let closed = change_by_id(&w, loan.id, first.id).await;
    assert_eq!(closed.status, LoanChangeStatus::NotApplied);
    assert_eq!(closed.outcome_code.as_deref(), Some("PAID_MEANWHILE"));
    assert_eq!(notices(&w, &w.staff, "LOAN_CHANGE_DECIDED").await, 1);

    // A new request is counted from now on; its decision and a payment beside it at the same
    // moment: either the payment is in and the request closed, or the payment is refused.
    let second = ask(&w, loan.id, &wanted).await.unwrap();
    say_yes(&w, &second).await;
    let unlinked = payment(&paid, 100_000, None);
    let (beside, ()) = tokio::join!(
        loans::lifecycle::settle(&w.loans, &hr, &m, loan.id, Some(&unlinked)),
        drain(&w),
    );
    let second = change_by_id(&w, loan.id, second.id).await;
    match beside {
        Ok(_) => {
            assert_eq!(second.status, LoanChangeStatus::NotApplied);
            assert_eq!(second.outcome_code.as_deref(), Some("PAID_MEANWHILE"));
            assert_eq!(payments(&w, loan.id).await, 2);
        }
        Err(refused) => {
            assert_eq!(code(&refused), "APPROVED_REQUEST_OPEN");
            assert_eq!(second.status, LoanChangeStatus::Approved);
            assert_eq!(payments(&w, loan.id).await, 1);
        }
    }
    assert_balanced(&loan_of(&w, loan.id).await);
    w.db.drop_database().await;
}

/// An approved loan is not owed before it is paid out; after an early payment only what payroll
/// holds is said to stay with payroll.
#[tokio::test]
async fn nothing_is_owed_before_the_payout_and_payroll_keeps_only_what_it_holds() {
    let w = world().await;
    let hr = caller(&w.hr);
    let m = meta();
    let loan = approved(&w, &w.staff, &input(None, 300_000, 3, "2027-03")).await;
    assert_eq!(loan.stage, LoanStage::AwaitingPayout);
    assert_eq!(loan.outstanding.halalas(), 0);
    assert_eq!(
        loan.awaiting_payout_amount.map(Money::halalas),
        Some(300_000)
    );
    let totals = loans::loans::summary(&w.loans, &hr, LoanFilter::default())
        .await
        .unwrap();
    assert_eq!(totals.outstanding_total.halalas(), 0);
    assert_eq!(totals.this_month_total.halalas(), 0);
    assert_eq!(totals.awaiting_payout, 1);
    assert_eq!(
        totals.awaiting_payout_total.map(Money::halalas),
        Some(300_000)
    );

    let loan = loans::lifecycle::disburse(
        &w.loans,
        &hr,
        &m,
        loan.id,
        &DisburseInput {
            paid_on: civil(2026, 12, 11),
            method: PayoutMethod::Cash,
            reference: None,
            note: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(loan.outstanding.halalas(), 300_000);
    assert_eq!(loan.awaiting_payout_amount, None);
    let shown = serde_json::to_value(&loan).unwrap();
    assert!(shown.get("awaiting_payout_amount").is_none());
    let totals = loans::loans::summary(&w.loans, &hr, LoanFilter::default())
        .await
        .unwrap();
    assert_eq!(totals.outstanding_total.halalas(), 300_000);
    assert_eq!(totals.awaiting_payout, 0);
    assert_eq!(totals.awaiting_payout_total, None);

    // March is held by a calculated run; one of the two free installments is paid early.
    calculated_run(&w, "2027-03").await;
    let held = loan_of(&w, loan.id).await;
    assert_eq!(held.in_payroll.halalas(), 100_000);
    let partial = loans::lifecycle::settle(
        &w.loans,
        &hr,
        &m,
        loan.id,
        Some(&payment(&held, 100_000, None)),
    )
    .await
    .unwrap();
    assert_eq!(partial.loan.outstanding.halalas(), 200_000);
    assert_eq!(partial.left_in_payroll.halalas(), 100_000);
    w.db.drop_database().await;
}

/// The approver reads what is asked from the request: months, amounts, the new plan. Never the
/// employee's reason.
#[tokio::test]
async fn the_approver_sees_what_a_loan_change_asks() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let facts_of = |change: loans::changes::LoanChangeRequest| {
        let w = &w;
        async move {
            approvals::requests::get(
                &w.loans.approvals,
                &caller(&w.owner),
                change.approval_request_id.unwrap(),
            )
            .await
            .unwrap()
            .request
            .facts
        }
    };

    let mut wanted = asks(LoanChangeKind::Postpone);
    wanted.installment_seqs = Some(vec![2, 2]);
    let refused = ask(&w, loan.id, &wanted).await.unwrap_err();
    assert_eq!(code(&refused), "INVALID_VALUE");
    wanted.installment_seqs = Some(vec![2, 1]);
    let change = ask(&w, loan.id, &wanted).await.unwrap();
    assert_eq!(
        facts_of(change.clone()).await,
        serde_json::json!({
            "kind": "POSTPONE", "loan_id": loan.id, "months": "2027-03,2027-04", "postponed_amount": 200_000,
        })
    );
    say_yes(&w, &change).await;
    drain(&w).await;

    let mut wanted = asks(LoanChangeKind::Reschedule);
    wanted.from_month = Some("2027-04".to_owned());
    wanted.monthly_amount = Some(Money::from_halalas(150_000));
    let change = ask(&w, loan.id, &wanted).await.unwrap();
    assert_eq!(
        facts_of(change.clone()).await,
        serde_json::json!({
            "kind": "RESCHEDULE", "loan_id": loan.id, "from_month": "2027-04", "last_month": "2027-05",
            "installment_count": 2, "monthly_amount": 150_000,
        })
    );
    say_yes(&w, &change).await;
    drain(&w).await;
    assert_eq!(first_open(&loan_of(&w, loan.id).await), "2027-04");

    // Part of the balance, then (after HR recorded that) all of it.
    let mut wanted = asks(LoanChangeKind::Settle);
    wanted.amount = Some(Money::from_halalas(150_000));
    wanted.intended_on = Some(civil(2027, 1, 10));
    let change = ask(&w, loan.id, &wanted).await.unwrap();
    assert_eq!(
        facts_of(change.clone()).await,
        serde_json::json!({
            "kind": "SETTLE", "loan_id": loan.id, "settle_amount": 150_000, "effect": "FEWER_INSTALLMENTS",
            "intended_on": "2027-01-10",
        })
    );
    say_yes(&w, &change).await;
    drain(&w).await;
    let now = loan_of(&w, loan.id).await;
    loans::lifecycle::settle(
        &w.loans,
        &caller(&w.hr),
        &meta(),
        loan.id,
        Some(&payment(&now, 150_000, Some(change.id))),
    )
    .await
    .unwrap();
    let change = ask(&w, loan.id, &asks(LoanChangeKind::Settle))
        .await
        .unwrap();
    assert_eq!(
        facts_of(change).await,
        serde_json::json!({
            "kind": "SETTLE", "loan_id": loan.id, "settle_amount": 150_000, "effect": "FULL",
        })
    );
    w.db.drop_database().await;
}

// --- T-0196: correcting the payout record, an approved early payment nobody paid -----------------

const CLOSING: &str = "Synthetic closing reason";

fn correction(
    day: u32,
    method: PayoutMethod,
    reference: Option<&str>,
    seen: i32,
) -> CorrectDisbursementInput {
    CorrectDisbursementInput {
        paid_on: civil(2026, 12, day),
        method,
        reference: reference.map(str::to_owned),
        reason: "Synthetic correction reason".to_owned(),
        corrections_seen: seen,
    }
}

async fn correct(
    w: &World,
    who: &Principal,
    loan: Uuid,
    input: &CorrectDisbursementInput,
) -> Result<Loan, kernel::AppError> {
    loans::lifecycle::correct_disbursement(&w.loans, &caller(who), &meta(), loan, input).await
}

async fn close(
    w: &World,
    who: &Principal,
    loan: Uuid,
    request: Uuid,
) -> Result<loans::changes::LoanChangeRequest, kernel::AppError> {
    let input = CloseLoanChangeInput {
        reason: CLOSING.to_owned(),
    };
    loans::changes::close(&w.loans, &caller(who), &meta(), loan, request, &input).await
}

async fn withdraw(
    w: &World,
    who: &Principal,
    loan: Uuid,
    request: Uuid,
) -> Result<loans::changes::LoanChangeRequest, kernel::AppError> {
    let input = WithdrawLoanChangeInput { reason: None };
    loans::changes::withdraw(&w.loans, &caller(who), &meta(), loan, request, &input).await
}

/// The HR administrator of another company.
async fn stranger(w: &World) -> Principal {
    let elsewhere = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        elsewhere,
        DefaultRole::HrAdmin,
    )
    .await
}

/// An approved request of the senior to pay 1,000.00 of `loan` early.
async fn approved_settle(w: &World, loan: Uuid) -> loans::changes::LoanChangeRequest {
    let mut wanted = asks(LoanChangeKind::Settle);
    wanted.amount = Some(Money::from_halalas(100_000));
    let change = ask(w, loan, &wanted).await.unwrap();
    say_yes(w, &change).await;
    drain(w).await;
    let change = change_by_id(w, loan, change.id).await;
    assert_eq!(change.status, LoanChangeStatus::Approved);
    change
}

/// The SQLSTATE the database refuses `sql` with ($1 = `id`), run as the api's own role.
async fn refused_by_the_database(w: &World, sql: &'static str, id: Uuid) -> String {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = sqlx::query(sql)
        .bind(id)
        .execute(&mut *tx)
        .await
        .expect_err(sql);
    tx.rollback().await.unwrap();
    error
        .as_database_error()
        .and_then(|e| e.code())
        .unwrap()
        .into_owned()
}

/// Date, method and reference can be put right with a reason; the first entry, the amount and the
/// schedule stay, and of two people at once one is told that the record changed.
#[tokio::test]
async fn a_payout_record_is_corrected_and_its_first_entry_stays() {
    use PayoutMethod::{BankTransfer, Cash, Cheque};
    let w = world().await;
    let loan = march_loan(&w).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE loans SET decided_at = '2026-12-01T06:00:00Z' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(loan.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let run = calculated_run(&w, "2027-03").await;
    let held = payslip_line(&w, run, w.senior, "LOAN_INSTALLMENT").await;
    assert!(held.is_some());
    let before = loan_of(&w, loan.id).await;
    let shown = serde_json::to_value(before.disbursement.as_ref().unwrap()).unwrap();
    assert!(shown.get("first_entry").is_none() && shown.get("corrections").is_none());

    let mut before_approval = correction(1, Cash, None, 0);
    before_approval.paid_on = civil(2026, 11, 30);
    let mut short = correction(5, Cash, None, 0);
    short.reason = " قصير ".to_owned();
    for (input, expected) in [
        (correction(12, Cash, None, 0), "IN_THE_FUTURE"),
        (before_approval, "BEFORE_APPROVAL"),
        (correction(5, BankTransfer, Some("  "), 0), "REQUIRED"),
        (correction(5, Cheque, Some(&"1".repeat(61)), 0), "TOO_LONG"),
        (short, "LENGTH"),
        (correction(11, Cash, None, 0), "NOTHING_CHANGED"),
        (correction(5, Cash, None, 1), "STALE"),
        (correction(5, Cash, None, -1), "STALE"),
    ] {
        let refused = correct(&w, &w.hr, loan.id, &input).await.unwrap_err();
        assert_eq!(code(&refused), expected);
    }
    // No right to pay out, another company.
    let right = correction(5, Cash, None, 0);
    for who in [&w.officer, &w.staff] {
        let refused = correct(&w, who, loan.id, &right).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::Forbidden);
    }
    let refused = correct(&w, &stranger(&w).await, loan.id, &right)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);

    // The date alone, then method and reference.
    let first = correct(&w, &w.hr, loan.id, &right).await.unwrap();
    let paid = first.disbursement.unwrap();
    assert_eq!((paid.paid_on, paid.method), (civil(2026, 12, 5), Cash));
    assert_eq!(paid.first_entry.unwrap().paid_on, civil(2026, 12, 11));
    let transfer = correction(5, BankTransfer, Some(" SYN-REF-1 "), 1);
    correct(&w, &w.owner, loan.id, &transfer).await.unwrap();
    // The reference alone, by two people who saw the same record.
    let (one, two) = (
        correction(5, BankTransfer, Some("SYN-REF-2"), 2),
        correction(5, BankTransfer, Some("SYN-REF-3"), 2),
    );
    let (a, b) = tokio::join!(
        correct(&w, &w.hr, loan.id, &one),
        correct(&w, &w.owner, loan.id, &two),
    );
    assert!(a.is_ok() != b.is_ok(), "exactly one correction");
    let refused = a.err().or(b.err()).unwrap();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(code(&refused), "STALE");

    let after = loan_of(&w, loan.id).await;
    let paid = after.disbursement.clone().unwrap();
    assert_eq!(
        (paid.paid_on, paid.method),
        (civil(2026, 12, 5), BankTransfer)
    );
    assert!(["SYN-REF-2", "SYN-REF-3"].contains(&paid.reference.as_deref().unwrap()));
    let entry = paid.first_entry.clone().unwrap();
    assert_eq!(
        (entry.paid_on, entry.method, entry.reference),
        (civil(2026, 12, 11), Cash, None)
    );
    let references: Vec<Option<&str>> = paid
        .corrections
        .iter()
        .map(|c| c.reference.as_deref())
        .collect();
    assert_eq!(
        references,
        vec![None, Some("SYN-REF-1"), paid.reference.as_deref()]
    );
    assert_eq!(paid.corrections[0].reason, "Synthetic correction reason");
    assert_eq!(
        paid.recorded_at,
        before.disbursement.as_ref().unwrap().recorded_at
    );
    // The list and the employee see the same record; nothing else moved.
    let page = kernel::PageRequest::new(Some(10), None).unwrap();
    let his = LoanFilter {
        employee_id: Some(w.senior),
        ..LoanFilter::default()
    };
    let listed = loans::loans::list(&w.loans, &caller(&w.staff), his, &page)
        .await
        .unwrap();
    assert_eq!(listed.items[0].disbursement, after.disbursement);
    assert_eq!(after.principal, before.principal);
    assert_eq!(after.outstanding, before.outstanding);
    assert_eq!(after.schedule_version, before.schedule_version);
    assert_eq!(after.installments, before.installments);
    assert_eq!(
        payslip_line(&w, run, w.senior, "LOAN_INSTALLMENT").await,
        held
    );
    let timeline = loans::timeline::timeline(&w.loans, &caller(&w.staff), loan.id)
        .await
        .unwrap();
    let corrected: Vec<_> = timeline
        .items
        .iter()
        .filter(|e| e.kind == LoanEventKind::DisbursementCorrected)
        .collect();
    assert_eq!(corrected.len(), 3);
    assert_eq!(
        corrected[0].reason.as_deref(),
        Some("Synthetic correction reason")
    );
    assert_eq!(notices(&w, &w.staff, "LOAN_DISBURSED").await, 1);

    // Neither the reference nor the reason reaches the audit log, and the records stay.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Vec<String> = sqlx::query_scalar(
        "SELECT to_jsonb(audit_events)::text FROM audit_events WHERE tenant_id = $1 \
         AND action = 'loans.loan.correct_disbursement'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(audited.len(), 3);
    assert!(
        audited
            .iter()
            .all(|row| !row.contains("SYN-REF") && !row.contains("Synthetic correction"))
    );
    for sql in [
        "UPDATE loan_disbursement_corrections SET paid_on = DATE '2026-12-02' WHERE loan_id = $1",
        "DELETE FROM loan_disbursement_corrections WHERE loan_id = $1",
    ] {
        assert_eq!(refused_by_the_database(&w, sql, loan.id).await, "42501");
    }
    w.db.drop_database().await;
}

/// Only a recorded payout can be corrected, and nobody corrects the one of his own loan.
#[tokio::test]
async fn only_a_recorded_payout_of_somebody_else_is_corrected() {
    let w = world().await;
    let input = correction(11, PayoutMethod::Cheque, Some("SYN-1"), 0);
    let waiting = approved(&w, &w.staff, &input_of(2)).await;
    let refused = correct(&w, &w.hr, waiting.id, &input).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(code(&refused), "NOT_DISBURSED");
    // As the loans from before 0036: repaying without a payment record.
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let old: Uuid = sqlx::query_scalar(
        "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month, status, \
         decided_at, payout_required) VALUES ($1, $2, 'LOAN', 100000, 1, DATE '2027-01-01', 'ACTIVE', now(), false) \
         RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.senior)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let refused = correct(&w, &w.hr, old, &input).await.unwrap_err();
    assert_eq!(code(&refused), "NOT_DISBURSED");

    let own = own_paid_loan(&w).await;
    let refused = correct(&w, &w.hr, own.id, &input).await.unwrap_err();
    assert_eq!(code(&refused), "OWN_LOAN");
    correct(&w, &w.owner, own.id, &input).await.unwrap();
    w.db.drop_database().await;
}

fn input_of(count: i32) -> LoanInput {
    input(None, 200_000, count, "2027-03")
}

/// HR's own loan, approved and paid out by the owner.
async fn own_paid_loan(w: &World) -> Loan {
    let own = approved(w, &w.hr, &input_of(2)).await;
    assert_eq!(own.employee_id, w.junior);
    loans::lifecycle::disburse(
        &w.loans,
        &caller(&w.owner),
        &meta(),
        own.id,
        &DisburseInput {
            paid_on: civil(2026, 12, 11),
            method: PayoutMethod::Cash,
            reference: None,
            note: None,
        },
    )
    .await
    .unwrap()
}

/// HR ends an approved early payment nobody paid: the employee is told, and afterwards a payment is
/// recorded without a request and a new request can be sent.
#[tokio::test]
async fn hr_closes_an_approved_early_payment_nobody_paid() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let m = meta();
    let hr = caller(&w.hr);

    // Not while it waits for its approver, and not another kind of request.
    let pending = ask(&w, loan.id, &asks(LoanChangeKind::Settle))
        .await
        .unwrap();
    for refused in [
        close(&w, &w.hr, loan.id, pending.id).await,
        withdraw(&w, &w.staff, loan.id, pending.id).await,
    ] {
        let refused = refused.unwrap_err();
        assert_eq!(refused.code, ErrorCode::Conflict);
        assert_eq!(code(&refused), "NOT_OPEN");
    }
    let approval = pending.approval_request_id.unwrap();
    let no_comment = CancelInput { comment: None };
    let staff = caller(&w.staff);
    approvals::requests::cancel(&w.loans.approvals, &staff, &m, approval, &no_comment)
        .await
        .unwrap();
    drain(&w).await;
    let mut later = asks(LoanChangeKind::Postpone);
    later.installment_seqs = Some(vec![3]);
    let postponed = ask(&w, loan.id, &later).await.unwrap();
    say_yes(&w, &postponed).await;
    drain(&w).await;
    let refused = close(&w, &w.hr, loan.id, postponed.id).await.unwrap_err();
    assert_eq!(code(&refused), "NOT_OPEN");

    let told = notices(&w, &w.staff, "LOAN_CHANGE_DECIDED").await;
    let change = approved_settle(&w, loan.id).await;
    let other = approved(&w, &w.staff, &input_of(2)).await;
    for who in [&w.officer, &w.staff] {
        let refused = close(&w, who, loan.id, change.id).await.unwrap_err();
        assert_eq!(refused.code, ErrorCode::Forbidden);
    }
    let elsewhere = stranger(&w).await;
    for refused in [
        close(&w, &elsewhere, loan.id, change.id).await,
        close(&w, &w.hr, loan.id, Uuid::now_v7()).await,
        close(&w, &w.hr, other.id, change.id).await,
    ] {
        assert_eq!(refused.unwrap_err().code, ErrorCode::NotFound);
    }
    let short = CloseLoanChangeInput {
        reason: "قصير".to_owned(),
    };
    let refused = loans::changes::close(&w.loans, &hr, &m, loan.id, change.id, &short)
        .await
        .unwrap_err();
    assert_eq!(code(&refused), "LENGTH");

    let closed = close(&w, &w.hr, loan.id, change.id).await.unwrap();
    assert_eq!(closed.status, LoanChangeStatus::NotApplied);
    assert_eq!(closed.outcome_code.as_deref(), Some("NOT_PAID"));
    assert_eq!(closed.close_reason.as_deref(), Some(CLOSING));
    assert!(closed.closed_at.is_some());
    assert_eq!(closed.decided_at, change.decided_at);
    // Approved, then closed: two notices about this request.
    assert_eq!(notices(&w, &w.staff, "LOAN_CHANGE_DECIDED").await, told + 2);
    let timeline = loans::timeline::timeline(&w.loans, &caller(&w.staff), loan.id)
        .await
        .unwrap();
    let last = timeline.items.last().unwrap();
    assert_eq!(last.kind, LoanEventKind::ChangeClosed);
    assert_eq!(last.change_request_id, Some(change.id));
    assert_eq!(last.reason.as_deref(), Some(CLOSING));

    // Closed once; nothing can be paid on it, but the loan is free again.
    let refused = close(&w, &w.hr, loan.id, change.id).await.unwrap_err();
    assert_eq!(code(&refused), "NOT_OPEN");
    let now = loan_of(&w, loan.id).await;
    let linked = payment(&now, 100_000, Some(change.id));
    let refused = loans::lifecycle::settle(&w.loans, &hr, &m, loan.id, Some(&linked))
        .await
        .unwrap_err();
    assert_eq!(code(&refused), "NOT_APPROVED");
    let unlinked = payment(&now, 100_000, None);
    loans::lifecycle::settle(&w.loans, &hr, &m, loan.id, Some(&unlinked))
        .await
        .unwrap();
    let next = approved_settle(&w, loan.id).await;

    // The database keeps a closed request closed and closes nothing that was not approved to be paid.
    for (sql, id) in [
        (
            "UPDATE loan_change_requests SET status = 'APPROVED', outcome_code = NULL, closed_at = NULL, \
             closed_by_membership_id = NULL, close_reason = NULL WHERE id = $1",
            change.id,
        ),
        (
            "UPDATE loan_change_requests SET close_reason = 'Synthetic other reason' WHERE id = $1",
            change.id,
        ),
        (
            "UPDATE loan_change_requests SET status = 'NOT_APPLIED', outcome_code = 'NOT_PAID' WHERE id = $1",
            next.id,
        ),
        (
            "UPDATE loan_change_requests SET status = 'NOT_APPLIED', outcome_code = 'NOT_PAID', closed_at = now(), \
             closed_by_membership_id = requested_by_membership_id WHERE id = $1",
            next.id,
        ),
        (
            "UPDATE loan_change_requests SET status = 'NOT_APPLIED', outcome_code = 'WITHDRAWN', closed_at = now(), \
             closed_by_membership_id = requested_by_membership_id WHERE id = $1",
            postponed.id,
        ),
    ] {
        assert_eq!(refused_by_the_database(&w, sql, id).await, "23514", "{sql}");
    }
    w.db.drop_database().await;
}

/// The employee withdraws his own; a payment and a closing at the same moment never both count.
#[tokio::test]
async fn an_approved_early_payment_is_withdrawn_or_paid_never_both() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let change = approved_settle(&w, loan.id).await;
    // Not his: HR may read it, so he learns that it exists; another company does not.
    let refused = withdraw(&w, &w.hr, loan.id, change.id).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let refused = withdraw(&w, &stranger(&w).await, loan.id, change.id)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);
    let withdrawn = withdraw(&w, &w.staff, loan.id, change.id).await.unwrap();
    assert_eq!(withdrawn.status, LoanChangeStatus::NotApplied);
    assert_eq!(withdrawn.outcome_code.as_deref(), Some("WITHDRAWN"));
    let shown = serde_json::to_value(&withdrawn).unwrap();
    assert!(shown["closed_at"].is_string() && shown.get("close_reason").is_none());
    assert_eq!(notices(&w, &w.staff, "LOAN_CHANGE_DECIDED").await, 1);

    // HR's own request on his own loan: he may withdraw it, not close it.
    let own = own_paid_loan(&w).await;
    let change = loans::changes::create(
        &w.loans,
        &caller(&w.hr),
        &meta(),
        own.id,
        &asks(LoanChangeKind::Settle),
    )
    .await
    .unwrap();
    let approval = change.approval_request_id.unwrap();
    decide_all(&w.loans.approvals, &w, approval, &[&w.owner]).await;
    drain(&w).await;
    let refused = close(&w, &w.hr, own.id, change.id).await.unwrap_err();
    assert_eq!(code(&refused), "OWN_LOAN");
    withdraw(&w, &w.hr, own.id, change.id).await.unwrap();

    // Recorded by the owner while HR closes it.
    let change = approved_settle(&w, loan.id).await;
    let (m, owner) = (meta(), caller(&w.owner));
    let linked = payment(&loan, 100_000, Some(change.id));
    let (paid, closed) = tokio::join!(
        loans::lifecycle::settle(&w.loans, &owner, &m, loan.id, Some(&linked)),
        close(&w, &w.hr, loan.id, change.id),
    );
    let after = change_by_id(&w, loan.id, change.id).await;
    match (paid, closed) {
        (Ok(_), Err(refused)) => {
            assert_eq!(code(&refused), "NOT_OPEN");
            assert_eq!(after.status, LoanChangeStatus::Applied);
            assert_eq!(payments(&w, loan.id).await, 1);
        }
        (Err(refused), Ok(_)) => {
            assert_eq!(code(&refused), "NOT_APPROVED");
            assert_eq!(after.status, LoanChangeStatus::NotApplied);
            assert_eq!(payments(&w, loan.id).await, 0);
        }
        (paid, closed) => panic!("both or neither: {paid:?} {closed:?}"),
    }
    assert_balanced(&loan_of(&w, loan.id).await);

    // Closed at the moment its approval is applied: refused or done, and neither waits for ever.
    let change = ask(&w, loan.id, &asks(LoanChangeKind::Settle))
        .await
        .unwrap();
    say_yes(&w, &change).await;
    let (closed, ()) = tokio::join!(close(&w, &w.hr, loan.id, change.id), drain(&w));
    let after = change_by_id(&w, loan.id, change.id).await;
    if let Err(refused) = closed {
        assert_eq!(code(&refused), "NOT_OPEN");
        assert_eq!(after.status, LoanChangeStatus::Approved);
    } else {
        assert_eq!(after.outcome_code.as_deref(), Some("NOT_PAID"));
    }
    w.db.drop_database().await;
}

/// Migration 0047 on a database with loans: what was recorded stays as it was and can be used.
#[tokio::test]
async fn loans_from_before_0047_keep_their_requests_and_history() {
    let db = TestDb::create_empty().await;
    db::migrations::MIGRATOR
        .run_to(42, db.migrator())
        .await
        .unwrap();
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let request: Uuid = sqlx::query_scalar(
        "WITH e AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'E') RETURNING id), \
         p AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
           family_name_en, nationality, gender, hire_date, legal_entity_id) SELECT $1, 'OLD1', 'موظف', 'تجريبي', \
           'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', id FROM e RETURNING id), \
         l AS (INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
           SELECT $1, id, 'LOAN', 100000, 1, DATE '2027-01-01' FROM p RETURNING id, employee_id), \
         r AS (INSERT INTO loan_change_requests (tenant_id, loan_id, employee_id, kind, requested_by_membership_id) \
           SELECT $1, id, employee_id, 'SETTLE', $2 FROM l RETURNING id, loan_id), \
         h AS (INSERT INTO loan_events (tenant_id, loan_id, kind, change_request_id) \
           SELECT $1, loan_id, 'CHANGE_REQUESTED', id FROM r) \
         SELECT id FROM r",
    )
    .bind(t)
    .bind(hr.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE loan_change_requests SET status = 'APPROVED', decided_at = now() WHERE id = $1",
    )
    .bind(request)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    db::migrations::MIGRATOR.run(db.migrator()).await.unwrap();

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let kept: (String, bool, i64) = sqlx::query_as(
        "SELECT r.status, r.closed_at IS NULL, (SELECT count(*) FROM loan_events e WHERE e.tenant_id = $1 \
         AND e.loan_id = r.loan_id) FROM loan_change_requests r WHERE r.tenant_id = $1 AND r.id = $2",
    )
    .bind(t)
    .bind(request)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(kept, ("APPROVED".to_owned(), true, 1));
    // The release before this one still records the payment.
    sqlx::query("UPDATE loan_change_requests SET status = 'APPLIED' WHERE id = $1")
        .bind(request)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    db.drop_database().await;
}

/// T-0208: the signed paper of a loan. The employee and HR open and add it, only HR with the right to
/// change loans removes it, never on his own loan; a manager learns only that it is there.
#[tokio::test]
async fn the_paper_of_a_loan_is_for_the_employee_and_hr() {
    let w = world().await;
    let loan = loans::loans::request(
        &w.loans,
        &caller(&w.staff),
        &meta(),
        &input(None, 300_000, 3, "2027-01"),
    )
    .await
    .unwrap();
    assert_eq!((loan.file_count, loan.unusable_file_count), (0, 0));

    // A manager of the senior who sees the loans of his team, and a colleague who sees his own.
    let mut team = Vec::new();
    for (code, role, scope) in [
        ("LN03", "manager", DataScope::Team),
        ("LN04", "employee", DataScope::OwnSelf),
    ] {
        let person = member(w.db.migrator(), w.db.app_user(), w.tenant, &[(role, scope)]).await;
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) \
             RETURNING id",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(code)
        .bind(w.entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        people::directory::seed_user_link(&mut tx, id, person.membership_id)
            .await
            .unwrap();
        if role == "manager" {
            sqlx::query("UPDATE employees SET manager_id = $3 WHERE tenant_id = $1 AND id = $2")
                .bind(w.tenant.tenant_id.as_uuid())
                .bind(w.senior)
                .bind(id)
                .execute(&mut *tx)
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
        team.push(person);
    }
    let elsewhere = stranger(&w).await;
    let (yes, no, nothing) = (Ok(()), Err(ErrorCode::Forbidden), Err(ErrorCode::NotFound));
    // Open, have a failed check repeated, add, remove.
    for (who, rights, name) in [
        (&w.staff, [yes, yes, yes, no], "the employee"),
        (&w.officer, [yes, yes, yes, no], "HR officer"),
        (&w.hr, [yes; 4], "HR administrator"),
        (&team[0], [no; 4], "manager"),
        (&team[1], [nothing; 4], "colleague"),
        (&elsewhere, [nothing; 4], "another company"),
    ] {
        assert_eq!(paper_rights(&w, who, loan.id).await, rights, "{name}");
    }
    let own = loans::loans::request(
        &w.loans,
        &caller(&w.hr),
        &meta(),
        &input(None, 100_000, 1, "2027-01"),
    )
    .await
    .unwrap();
    assert_eq!(
        paper_rights(&w, &w.hr, own.id).await,
        [yes, yes, yes, no],
        "his own loan"
    );

    // Everyone who sees the loan sees that there is a paper.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
         uploaded_by_membership_id) VALUES ($1, $2, $3, 'synthetic-agreement.pdf', 'application/pdf', 10, \
         sha256('synthetic'::bytea), $4)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(PAPER_OWNER_TYPE)
    .bind(loan.id)
    .bind(w.staff.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE files SET status = 'QUARANTINED', uploaded_at = now() WHERE tenant_id = $1 AND owner_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(loan.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let seen = loans::loans::get(&w.loans, &caller(&team[0]), loan.id)
        .await
        .unwrap();
    assert_eq!((seen.file_count, seen.unusable_file_count), (1, 0));

    // Refused: the paper stays, and nothing more changes.
    let request = loan.approval_request_id.unwrap();
    let detail = approvals::requests::get(&w.loans.approvals, &caller(&w.owner), request)
        .await
        .unwrap();
    approvals::requests::decide(
        &w.loans.approvals,
        &caller(&w.hr),
        &meta(),
        request,
        &DecisionInput {
            decision: Decision::Reject,
            activation: detail.request.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
    drain(&w).await;
    let closed = Err(ErrorCode::Conflict);
    assert_eq!(
        paper_rights(&w, &w.hr, loan.id).await,
        [yes, yes, closed, closed]
    );
    w.db.drop_database().await;
}

/// The answers of the files module's question for: open, check again, add, remove.
async fn paper_rights(w: &World, who: &Principal, loan: Uuid) -> [Result<(), ErrorCode>; 4] {
    let mut answers = [Ok(()); 4];
    for (answer, action) in answers.iter_mut().zip([
        FileAction::Open,
        FileAction::CheckAgain,
        FileAction::Attach,
        FileAction::Remove,
    ]) {
        let mut tx = w.db.app_user().begin_tenant(&who.tenant).await.unwrap();
        *answer = LoanPapers
            .authorize(&mut tx, &caller(who), loan, action)
            .await
            .map_err(|error| error.code);
    }
    answers
}

/// A signed paper on the loan, as the files module stores it after the upload.
async fn add_paper(w: &World, loan: Uuid) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
         uploaded_by_membership_id) VALUES ($1, $2, $3, 'synthetic-consent.pdf', 'application/pdf', 10, \
         sha256('synthetic'::bytea), $4) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(PAPER_OWNER_TYPE)
    .bind(loan)
    .bind(w.hr.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    paper_is(w, id, "QUARANTINED").await;
    id
}

async fn paper_is(w: &World, id: Uuid, status: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE files SET status = $3, uploaded_at = now(), scanned_at = now(), scanner = 'test' \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(id)
    .bind(status)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// The owner approves step after step until the request is decided or a step is refused.
async fn owner_approves(
    engine: &Approvals,
    w: &World,
    request: Uuid,
) -> Result<(), kernel::AppError> {
    for _ in 0..4 {
        let detail = approvals::requests::get(engine, &caller(&w.owner), request).await?;
        if detail.request.status != RequestStatus::InApproval {
            break;
        }
        let input = DecisionInput {
            decision: Decision::Approve,
            activation: detail.request.activation,
            comment: None,
        };
        approvals::requests::decide(engine, &caller(&w.owner), &meta(), request, &input).await?;
    }
    Ok(())
}

async fn pay(w: &World, loan: Uuid) -> Result<Loan, kernel::AppError> {
    let paid = DisburseInput {
        paid_on: civil(2026, 12, 11),
        method: PayoutMethod::Cash,
        reference: None,
        note: None,
    };
    loans::lifecycle::disburse(&w.loans, &caller(&w.hr), &meta(), loan, &paid).await
}

fn needs_consent(error: &kernel::AppError) {
    assert_eq!(error.code, ErrorCode::Conflict);
    let detail = &error.details[0];
    assert_eq!(
        (detail.field.as_str(), detail.code.as_str()),
        ("consent", "CONSENT_REQUIRED")
    );
}

/// T-0228: above a tenth of the wage HR's tick is no consent. The last approval waits for a signed paper
/// that passed the check; the employee's own tick counts at once.
#[tokio::test]
async fn a_loan_above_a_tenth_of_the_wage_waits_for_his_own_yes() {
    let w = world().await;
    let engine = w
        .loans
        .approvals
        .clone()
        .with_decide_guard(loans::decide_guard(w.loans.approvals.clock.clone()));
    // 1,500.00 a month of 13,000.00 = 11.5 %.
    let wanted = LoanInput {
        consent: Some(true),
        ..input(Some(w.senior), 300_000, 2, "2027-03")
    };
    let loan = loans::loans::request(&w.loans, &caller(&w.hr), &meta(), &wanted)
        .await
        .unwrap();
    assert_eq!(loan.consent_at, None);
    let check = loan.consent_check.unwrap();
    assert_eq!(check.state, LoanConsentState::Missing);
    assert_eq!((check.share_bp, check.limit_bp), (Some(1_154), 1_000));
    let request = loan.approval_request_id.unwrap();
    needs_consent(&owner_approves(&engine, &w, request).await.unwrap_err());
    let paper = add_paper(&w, loan.id).await;
    needs_consent(&owner_approves(&engine, &w, request).await.unwrap_err());
    paper_is(&w, paper, "CLEAN").await;
    owner_approves(&engine, &w, request).await.unwrap();
    drain(&w).await;
    let paid = pay(&w, loan.id).await.unwrap();
    assert_eq!(paid.stage, LoanStage::Repaying);

    let own = LoanInput {
        consent: Some(true),
        ..input(None, 200_000, 1, "2027-09")
    };
    let own = loans::loans::request(&w.loans, &caller(&w.staff), &meta(), &own)
        .await
        .unwrap();
    assert!(own.consent_at.is_some());
    assert_eq!(own.consent_check.unwrap().state, LoanConsentState::Given);
    // His own request: HR decides it.
    let request = own.approval_request_id.unwrap();
    decide_all(&engine, &w, request, &[&w.hr, &w.owner]).await;
    drain(&w).await;
    let own = loans::loans::get(&w.loans, &caller(&w.hr), own.id)
        .await
        .unwrap();
    assert_eq!(own.stage, LoanStage::AwaitingPayout);
    w.db.drop_database().await;
}

/// T-0228: two loans that pass the limit only together, approved as before the release. The second one is not
/// paid out, HR cannot raise the first one, both are on HR's list, and the running one is deducted as before.
#[tokio::test]
async fn what_already_runs_without_a_consent_is_listed_and_goes_on() {
    let w = world().await;
    let hr = caller(&w.hr);
    let first = march_loan(&w).await;
    assert!(
        loans::consent::missing(&w.loans, &hr)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    let second = approved(&w, &w.staff, &input(None, 60_000, 1, "2027-04")).await;
    needs_consent(&pay(&w, second.id).await.unwrap_err());
    let unpaid = loans::loans::get(&w.loans, &hr, second.id).await.unwrap();
    assert_eq!(unpaid.stage, LoanStage::AwaitingPayout);

    let listed = loans::consent::missing(&w.loans, &hr).await.unwrap().items;
    let stages: Vec<_> = listed.iter().map(|one| (one.loan_id, one.stage)).collect();
    assert_eq!(
        stages,
        [
            (first.id, LoanStage::Repaying),
            (second.id, LoanStage::AwaitingPayout)
        ]
    );
    assert_eq!(listed[0].employee.id, w.senior);
    assert_eq!(listed[0].open_amount.halalas(), 300_000);
    assert_eq!(listed[0].check.month, "2027-04");
    assert_eq!(listed[0].check.together.unwrap().halalas(), 160_000);
    let refused = loans::consent::missing(&w.loans, &caller(&w.staff))
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);

    let at_once = RescheduleInput {
        from_month: "2027-03".to_owned(),
        installment_count: Some(1),
        monthly_amount: None,
        reason: "Synthetic reschedule reason".to_owned(),
        schedule_version: first.schedule_version,
    };
    let raised = loans::lifecycle::reschedule(&w.loans, &hr, &meta(), first.id, &at_once).await;
    needs_consent(&raised.unwrap_err());
    let march = calculated_run(&w, "2027-03").await;
    assert_eq!(
        payslip_line(&w, march, w.senior, "LOAN_INSTALLMENT").await,
        Some(100_000)
    );

    // The paper on the later loan was asked for with the first one counted in.
    let paper = add_paper(&w, second.id).await;
    paper_is(&w, paper, "CLEAN").await;
    assert!(
        loans::consent::missing(&w.loans, &hr)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    pay(&w, second.id).await.unwrap();
    w.db.drop_database().await;
}

/// Two requests of the senior, each inside the limit (7.7 %), both over it in the month they share.
async fn two_loans(w: &World) -> [Loan; 2] {
    let mut made = Vec::new();
    for _ in 0..2 {
        let wanted = input(None, 100_000, 1, "2027-03");
        let loan = loans::loans::request(&w.loans, &caller(&w.staff), &meta(), &wanted).await;
        made.push(loan.unwrap());
    }
    made.try_into().unwrap()
}

/// q534-2: two last approvals at the same moment, in two sessions, before the job has run for either: exactly
/// one passes. The same for two payouts of loans that were approved before the rule.
#[tokio::test]
async fn two_decisions_at_once_never_both_pass_the_limit() {
    let w = world().await;
    let engine = w
        .loans
        .approvals
        .clone()
        .with_decide_guard(loans::decide_guard(w.loans.approvals.clock.clone()));
    let decide = async |loan: &Loan| {
        let request = loan.approval_request_id.unwrap();
        loop {
            let detail = approvals::requests::get(&engine, &caller(&w.owner), request).await?;
            if detail.request.status != RequestStatus::InApproval {
                return Ok::<_, kernel::AppError>(());
            }
            let input = DecisionInput {
                decision: Decision::Approve,
                activation: detail.request.activation,
                comment: None,
            };
            // HR decides his step, then the owner the next one.
            let mut result = Ok(());
            for who in [&w.hr, &w.owner] {
                result =
                    approvals::requests::decide(&engine, &caller(who), &meta(), request, &input)
                        .await
                        .map(|_| ());
                if !matches!(&result, Err(error) if error.code == ErrorCode::Forbidden) {
                    break;
                }
            }
            result?;
        }
    };
    let [a, b] = two_loans(&w).await;
    let (one, two) = tokio::join!(decide(&a), decide(&b));
    assert!(one.is_ok() != two.is_ok(), "{one:?} {two:?}");
    needs_consent(&one.err().or(two.err()).unwrap());
    drain(&w).await;

    // The refused one is decided without the guard, as by the release before: now neither is paid out.
    for loan in [&a, &b] {
        let request = loan.approval_request_id.unwrap();
        decide_all(&w.loans.approvals, &w, request, &[&w.hr, &w.owner]).await;
    }
    drain(&w).await;
    let (one, two) = tokio::join!(pay(&w, a.id), pay(&w, b.id));
    needs_consent(&one.unwrap_err());
    needs_consent(&two.unwrap_err());
    w.db.drop_database().await;
}

/// q534-1: postponing puts no second loan into a month above the limit, neither by HR nor by a request of the
/// employee. Inside the limit he postpones freely.
#[tokio::test]
async fn postponing_never_stacks_two_loans_above_the_limit() {
    let w = world().await;
    let hr = caller(&w.hr);
    // March to May, and June: 1,000.00 each of 13,000.00.
    let first = march_loan(&w).await;
    let june = approved(&w, &w.staff, &input(None, 100_000, 1, "2027-06")).await;
    pay(&w, june.id).await.unwrap();
    let postpone = |loan: &Loan| PostponeInput {
        installment_seqs: vec![1],
        reason: "Synthetic postpone reason".to_owned(),
        schedule_version: loan.schedule_version,
    };
    let m = meta();
    let wanted = postpone(&first);
    let refused = loans::lifecycle::postpone(&w.loans, &hr, &m, first.id, &wanted).await;
    needs_consent(&refused.unwrap_err());
    let same = loan_of(&w, first.id).await;
    assert_eq!(same.installments, first.installments);
    assert_eq!(same.schedule_version, first.schedule_version);

    let ask_for = |seqs| LoanChangeInput {
        kind: LoanChangeKind::Postpone,
        installment_seqs: Some(seqs),
        installment_count: None,
        monthly_amount: None,
        from_month: None,
        amount: None,
        effect: None,
        intended_on: None,
        reason: None,
    };
    // His own request for the same is approved and not carried out; the one of June moves to July.
    for (loan, status, outcome) in [
        (
            first.id,
            LoanChangeStatus::NotApplied,
            Some("CONSENT_REQUIRED"),
        ),
        (june.id, LoanChangeStatus::Applied, None),
    ] {
        let asked = loans::changes::create(
            &w.loans,
            &caller(&w.staff),
            &meta(),
            loan,
            &ask_for(vec![1]),
        )
        .await
        .unwrap();
        say_yes(&w, &asked).await;
        drain(&w).await;
        let done = change_by_id(&w, loan, asked.id).await;
        assert_eq!(
            (done.status, done.outcome_code.as_deref()),
            (status, outcome)
        );
    }
    // June is free now.
    let first = loan_of(&w, first.id).await;
    let wanted = postpone(&first);
    let moved = loans::lifecycle::postpone(&w.loans, &hr, &m, first.id, &wanted)
        .await
        .unwrap();
    assert!(
        moved
            .installments
            .iter()
            .any(|one| one.due_month == "2027-06")
    );
    w.db.drop_database().await;
}

fn reply(question: &LoanConsentQuestion, answer: LoanConsentAnswerKind) -> LoanConsentInput {
    let figures = question.figures.as_ref().unwrap();
    LoanConsentInput {
        answer,
        installment: figures.installment,
        together: figures.together.unwrap(),
        share_bp: figures.share_bp.unwrap(),
    }
}

/// T-0228 (0061): a loan HR requested is answered by the employee himself, once, with the figures he saw.
#[tokio::test]
async fn the_employee_answers_for_himself_about_a_loan_hr_requested() {
    use LoanConsentAnswerKind::{Agreed, Refused};
    let w = world().await;
    let m = meta();
    let (hr, staff) = (caller(&w.hr), caller(&w.staff));
    let engine = w
        .loans
        .approvals
        .clone()
        .with_decide_guard(loans::decide_guard(w.loans.approvals.clock.clone()));
    let wanted = input(Some(w.senior), 300_000, 2, "2027-03");
    let loan = loans::loans::request(&w.loans, &hr, &m, &wanted)
        .await
        .unwrap();
    assert_eq!(notices(&w, &w.staff, "LOAN_CONSENT_ASKED").await, 1);
    let seen = consent_answer::question(&w.loans, &staff, loan.id)
        .await
        .unwrap();
    assert!(seen.can_answer && seen.answers.is_empty());
    let figures = seen.figures.clone().unwrap();
    assert_eq!(figures.principal.halalas(), 300_000);
    assert_eq!(figures.installment.halalas(), 150_000);
    assert_eq!(figures.monthly_wage.unwrap().halalas(), 1_300_000);
    assert_eq!((figures.share_bp, figures.loans.len()), (Some(1_154), 1));

    // Nobody else, whatever his role; HR sees the question.
    let shown = consent_answer::question(&w.loans, &hr, loan.id)
        .await
        .unwrap();
    assert!(!shown.can_answer);
    for who in [&w.hr, &w.owner, &w.officer] {
        let error =
            consent_answer::answer(&w.loans, &caller(who), &m, loan.id, &reply(&seen, Agreed))
                .await
                .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    let error = consent_answer::ask(&w.loans, &staff, &m, loan.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // Asked again on the same day: one notice.
    consent_answer::ask(&w.loans, &hr, &m, loan.id)
        .await
        .unwrap();
    assert_eq!(notices(&w, &w.staff, "LOAN_CONSENT_ASKED").await, 1);

    let mut old = reply(&seen, Agreed);
    old.together = Money::from_halalas(140_000);
    let error = consent_answer::answer(&w.loans, &staff, &m, loan.id, &old)
        .await
        .unwrap_err();
    assert_eq!(code(&error), "STALE");
    let yes = reply(&seen, Agreed);
    let (one, two) = tokio::join!(
        consent_answer::answer(&w.loans, &staff, &m, loan.id, &yes),
        consent_answer::answer(&w.loans, &staff, &m, loan.id, &yes),
    );
    assert_eq!(one.unwrap().answers.len(), 1);
    let after = two.unwrap();
    assert_eq!(after.answers.len(), 1);
    assert_eq!(after.answers[0].figures, figures);
    assert_eq!(after.check.unwrap().state, LoanConsentState::Given);
    assert_eq!(notices(&w, &w.hr, "LOAN_CONSENT_ANSWERED").await, 1);
    let error = consent_answer::answer(&w.loans, &staff, &m, loan.id, &reply(&seen, Refused))
        .await
        .unwrap_err();
    assert_eq!(code(&error), "ALREADY_ANSWERED");
    for sql in [
        "UPDATE loan_consents SET answer = 'REFUSED' WHERE loan_id = $1",
        "DELETE FROM loan_consents WHERE loan_id = $1",
    ] {
        refused_by_the_database(&w, sql, loan.id).await;
    }
    owner_approves(&engine, &w, loan.approval_request_id.unwrap())
        .await
        .unwrap();
    drain(&w).await;
    let paid = pay(&w, loan.id).await.unwrap();

    // HR doubles the installment: not what he agreed to.
    let raise = RescheduleInput {
        from_month: "2027-03".to_owned(),
        installment_count: Some(1),
        monthly_amount: None,
        reason: "Synthetic reschedule reason".to_owned(),
        schedule_version: paid.schedule_version,
    };
    let raised = loans::lifecycle::reschedule(&w.loans, &hr, &m, loan.id, &raise).await;
    needs_consent(&raised.unwrap_err());

    // His no to another loan stands, also against a paper HR adds afterwards.
    let second = input(Some(w.senior), 200_000, 1, "2027-09");
    let second = loans::loans::request(&w.loans, &hr, &m, &second)
        .await
        .unwrap();
    let asked = consent_answer::question(&w.loans, &staff, second.id)
        .await
        .unwrap();
    consent_answer::answer(&w.loans, &staff, &m, second.id, &reply(&asked, Refused))
        .await
        .unwrap();
    let paper = add_paper(&w, second.id).await;
    paper_is(&w, paper, "CLEAN").await;
    let refused = owner_approves(&engine, &w, second.approval_request_id.unwrap())
        .await
        .unwrap_err();
    assert_eq!(code(&refused), "CONSENT_REFUSED");
    w.db.drop_database().await;
}

/// T-0228 (0061): what HR and the employee are told when there is nothing to ask, nobody to ask, or the question
/// was sent today already.
#[tokio::test]
async fn a_question_is_sent_once_a_day_and_only_when_it_can_be_answered() {
    let w = world().await;
    let m = meta();
    let (hr, owner, staff) = (caller(&w.hr), caller(&w.owner), caller(&w.staff));
    // 7.7 % of his wage: no consent is missing, for neither of them.
    let small = loans::loans::request(&w.loans, &staff, &m, &input(None, 100_000, 1, "2027-03"))
        .await
        .unwrap();
    let error = consent_answer::ask(&w.loans, &hr, &m, small.id)
        .await
        .unwrap_err();
    assert_eq!(
        (error.code, code(&error)),
        (ErrorCode::Conflict, "NOT_ASKED")
    );
    let seen = consent_answer::question(&w.loans, &staff, small.id)
        .await
        .unwrap();
    assert!(!seen.can_answer);
    let yes = reply(&seen, LoanConsentAnswerKind::Agreed);
    let error = consent_answer::answer(&w.loans, &staff, &m, small.id, &yes)
        .await
        .unwrap_err();
    assert_eq!(
        (error.code, code(&error)),
        (ErrorCode::Conflict, "NOT_ASKED")
    );
    assert_eq!(notices(&w, &w.staff, "LOAN_CONSENT_ASKED").await, 0);

    // Somebody without an account can be asked by nobody: he signs a paper.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let without: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'LN09', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $2) \
         RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
         VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 40, 1000000)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(without)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let wanted = input(Some(without), 200_000, 1, "2027-06");
    let loan = loans::loans::request(&w.loans, &hr, &m, &wanted)
        .await
        .unwrap();
    let error = consent_answer::ask(&w.loans, &hr, &m, loan.id)
        .await
        .unwrap_err();
    assert_eq!(
        (error.code, code(&error)),
        (ErrorCode::Conflict, "NO_ACCOUNT")
    );

    // Once a day, whoever asks; the next day it can be asked again.
    let wanted = input(Some(w.senior), 300_000, 2, "2027-08");
    let loan = loans::loans::request(&w.loans, &hr, &m, &wanted)
        .await
        .unwrap();
    let tomorrow = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 12, 9, 0, 0).unwrap(),
    ));
    let next_day = Loans::new(w.db.app_user().clone(), tomorrow);
    for (module, told) in [(&w.loans, 1), (&next_day, 2)] {
        for who in [&hr, &owner, &hr] {
            consent_answer::ask(module, who, &m, loan.id).await.unwrap();
            assert_eq!(notices(&w, &w.staff, "LOAN_CONSENT_ASKED").await, told);
        }
    }

    // After a hundred answers (each to other figures) the next one is refused, not an error of the server.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO loan_consents (tenant_id, loan_id, seq, answer, principal, installment, month, together, \
         monthly_wage, share_bp, limit_bp, loans, answered_by_membership_id) \
         SELECT $1, $2, n, 'AGREED', 300000, 1, DATE '2027-08-01', 1, 1300000, 1, 1000, '[]', $3 \
         FROM generate_series(1, 100) n",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(loan.id)
    .bind(w.staff.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let seen = consent_answer::question(&w.loans, &staff, loan.id)
        .await
        .unwrap();
    assert!(seen.can_answer);
    let yes = reply(&seen, LoanConsentAnswerKind::Agreed);
    let error = consent_answer::answer(&w.loans, &staff, &m, loan.id, &yes)
        .await
        .unwrap_err();
    assert_eq!(
        (error.code, code(&error)),
        (ErrorCode::Conflict, "TOO_MANY")
    );

    // Nobody asks about his own loan.
    let own = loans::loans::request(&w.loans, &hr, &m, &input(None, 200_000, 1, "2027-06"))
        .await
        .unwrap();
    let error = consent_answer::ask(&w.loans, &hr, &m, own.id)
        .await
        .unwrap_err();
    assert_eq!(code(&error), "OWN_LOAN");
    w.db.drop_database().await;
}

/// T-0228 with T-0229: the installment HR postponed falls into a month of unpaid sick days. Half of the small
/// wage due leaves no room for it, so it waits, nothing stops the run, and the next month takes it.
#[tokio::test]
async fn a_postponed_installment_waits_behind_unpaid_sick_days() {
    let w = world().await;
    let hr = caller(&w.hr);
    let loan = approved(&w, &w.staff, &input(None, 100_000, 1, "2027-05")).await;
    let loan = pay(&w, loan.id).await.unwrap();
    let postpone = PostponeInput {
        installment_seqs: vec![1],
        reason: "Synthetic postpone reason".to_owned(),
        schedule_version: loan.schedule_version,
    };
    let moved = loans::lifecycle::postpone(&w.loans, &hr, &meta(), loan.id, &postpone)
        .await
        .unwrap();
    assert_eq!(moved.next_installment.unwrap().due_month, "2027-06");
    // 120 days from 1 March 2027: the days 93 to 120 are 1 to 28 June, without pay.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    let stored = sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, id, code, DATE '2027-03-01', DATE '2027-06-28', 120, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = 'sick' LIMIT 1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.senior)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(stored.rows_affected(), 1);
    tx.commit().await.unwrap();

    let june = calculated_run(&w, "2027-06").await;
    // 13,000.00 / 30 × 28.
    assert_eq!(
        payslip_line(&w, june, w.senior, "SICK_LEAVE_REDUCED").await,
        Some(1_213_333)
    );
    assert_eq!(
        payslip_line(&w, june, w.senior, "LOAN_INSTALLMENT").await,
        None
    );
    let slip = payroll::payslips::get(&w.payroll, &hr, june, w.senior)
        .await
        .unwrap();
    let carried: Vec<_> = slip
        .facts
        .carried_forward
        .iter()
        .map(|line| (line.code.as_str(), line.amount))
        .collect();
    assert_eq!(carried, [("LOAN_INSTALLMENT", 100_000)]);
    let stops = payroll::sending::of_run(&w.payroll, &hr, june)
        .await
        .unwrap();
    assert!(stops.items.iter().all(|stop| stop.employee.id != w.senior));
    // No day of the loan is lost: July takes it.
    let july = calculated_run(&w, "2027-07").await;
    assert_eq!(
        payslip_line(&w, july, w.senior, "LOAN_INSTALLMENT").await,
        Some(100_000)
    );
    w.db.drop_database().await;
}
