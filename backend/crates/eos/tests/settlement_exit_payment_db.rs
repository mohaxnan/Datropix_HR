//! T-0152 slice S2 against a real database (migration 0118): the notice pay, the notice owed and
//! the Art. 77 compensation on the settlement of an exit case, and the one recorded payment of a
//! CONFIRMED settlement. The amounts of the test cases (TC-NT-*, TC-A77-*) are proven as pure
//! arithmetic in `eos::exit_lines`; here the same figures go through the case, the settlement row
//! and its guards. Synthetic people only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod exit_close;
mod last_wage;
mod owed_months;
mod settlement_attendance;
mod settlement_by_hand;
mod settlement_sheet;
mod settlement_sheet_list;

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use eos::Eos;
use eos::exit_cases::{
    ExitCancelInput, ExitCancelReason, ExitCaseInput, ExitCasePatch, ExitConfirmInput,
};
use eos::exit_lines::{self, CompensationTerm};
use eos::exit_rules::{ExitInitiatedBy, ExitLegalReason, ExitNoticeSide};
use eos::rules::{EosLine, EosLineKind, TerminationType};
use eos::settlement_list::{self, SettlementFilter, SettlementOrder, SettlementSort};
use eos::settlement_payments::{self, SettlementPaymentInput, SettlementPaymentReversalInput};
use eos::settlements::{
    self, RecalculateInput, Settlement, SettlementExitLinesInput, SettlementInput, SettlementStatus,
};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, TenantContext};
use loans::loans::PayoutMethod;
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    attendance::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    loans::PERMISSIONS,
    custody::PERMISSIONS,
    payroll::PERMISSIONS,
    eos::PERMISSIONS,
]);

/// The actual monthly wage of every synthetic worker here: 6,000 basic + 2,000 housing + 1,000
/// other = 9,000.00 (the wage of TC-NT-01 / TC-NT-02), in halalas.
const WAGE: i64 = 900_000;

struct World {
    db: TestDb,
    tenant: TenantContext,
    eos: Eos,
    owner: Principal,
    hr: Principal,
    officer: Principal,
    /// HR admin of another company.
    stranger: Principal,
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

fn day(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_naive(NaiveDate::from_ymd_opt(y, m, d).unwrap())
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let other = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let officer =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrOfficer).await;
    let stranger =
        member_with_role(db.migrator(), db.app_user(), other, DefaultRole::HrAdmin).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة تجريبية', 'Synthetic Co') \
         RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    World {
        eos: Eos::new(db.app_user().clone(), clock),
        db,
        tenant,
        owner,
        hr,
        officer,
        stranger,
        entity,
    }
}

/// An employee hired 2020-01-01 on the 9,000.00 wage, contract `INDEFINITE` or `FIXED` (to
/// 2027-12-31).
async fn employee(w: &World, code: &str, contract: &str) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) RETURNING id",
    )
    .bind(t)
    .bind(code)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, weekly_hours, \
         basic_salary, housing_allowance, other_allowances) VALUES ($1, $2, $3, DATE '2020-01-01', \
         CASE WHEN $3 = 'FIXED' THEN DATE '2027-12-31' END, 40, 600000, 200000, 100000)",
    )
    .bind(t)
    .bind(id)
    .bind(contract)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

fn case_input(
    employee_id: Uuid,
    legal_reason: ExitLegalReason,
    initiated_by: ExitInitiatedBy,
    notice_date: CivilDate,
    last_working_day: CivilDate,
) -> ExitCaseInput {
    ExitCaseInput {
        employee_id,
        initiated_by,
        legal_reason,
        notice_date,
        last_working_day,
        internal_reason: None,
        rehire_eligible: None,
        resignation_submitted_on: None,
        deferred_until: None,
        deferral_reason: None,
        objection_heard_on: None,
        consent_on: None,
        art87_case: None,
        art87_date: None,
        notice_days: None,
        takeover_employee_id: None,
        access_ends: None,
    }
}

/// Starts and confirms a case as HR: `(case id, its settlement DRAFT)`.
async fn confirmed_case(w: &World, input: &ExitCaseInput) -> (Uuid, Settlement) {
    let hr = caller(&w.hr);
    let case = eos::exit_cases::create(&w.eos, &hr, &meta(), input)
        .await
        .unwrap();
    let confirmed = eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        case.id,
        &ExitConfirmInput { version: 1 },
    )
    .await
    .unwrap();
    let settlement = settlements::get(&w.eos, &hr, confirmed.settlement_id.unwrap())
        .await
        .unwrap();
    (case.id, settlement)
}

fn codes(error: &AppError) -> Vec<(String, String)> {
    error
        .details
        .iter()
        .map(|d| (d.field.clone(), d.code.clone()))
        .collect()
}

fn one(field: &str, code: &str) -> Vec<(String, String)> {
    vec![(field.to_owned(), code.to_owned())]
}

fn refused(error: &AppError, kind: ErrorCode, field: &str, code: &str) {
    assert_eq!(error.code, kind, "{error:?}");
    assert_eq!(codes(error), one(field, code));
}

fn line<'a>(settlement: &'a Settlement, code: &str) -> Option<&'a EosLine> {
    settlement.lines.iter().find(|l| l.code == code)
}

fn warned(settlement: &Settlement, code: &str) -> bool {
    settlement.warnings.iter().any(|w| w == code)
}

fn said(deduct: bool, both: bool, contract: Option<i64>) -> SettlementExitLinesInput {
    SettlementExitLinesInput {
        deduct_notice_owed: deduct,
        confirm_notice_and_compensation: both,
        contract_compensation: contract.map(Money::from_halalas),
        ..SettlementExitLinesInput::default()
    }
}

fn reversal(payment_id: Uuid, key: Uuid, reason: &str) -> SettlementPaymentReversalInput {
    SettlementPaymentReversalInput {
        payment_id,
        reason: reason.to_owned(),
        idempotency_key: key,
    }
}

/// A CONFIRMED settlement with something to pay, last working day 2026-12-20.
async fn confirmed_settlement(w: &World, code: &str) -> (Uuid, Settlement) {
    let worker = employee(w, code, "INDEFINITE").await;
    let (case_id, draft) = confirmed_case(
        w,
        &case_input(
            worker,
            ExitLegalReason::EmployerWithNotice,
            ExitInitiatedBy::Employer,
            day(2026, 10, 1),
            day(2026, 12, 20),
        ),
    )
    .await;
    assert!(draft.net_amount.halalas() > 0);
    confirm_row(w, draft.id).await;
    (case_id, draft)
}

/// The net of the row equals its parts (the CHECK of migration 0118, read back).
async fn net_adds_up(w: &World, id: Uuid) -> bool {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_scalar(
        "SELECT net_amount = award_amount + leave_encashment + notice_pay + compensation + additions_total + attendance_to_pay \
                             - loan_deduction - custody_deduction - notice_owed - deductions_total - attendance_to_take \
         FROM eos_settlements WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

/// DRAFT → PENDING_APPROVAL → CONFIRMED, as the approvals decision leaves the row (the approval
/// path itself is tested in `eos_loans_db` / `eos_custody_db`).
async fn confirm_row(w: &World, id: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for status in ["PENDING_APPROVAL", "CONFIRMED"] {
        sqlx::query("UPDATE eos_settlements SET status = $2, confirmed_at = CASE WHEN $2 = 'CONFIRMED' THEN now() END \
             WHERE id = $1",
        )
            .bind(id)
            .bind(status)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}

async fn sqlstate_of(w: &World, sql: &'static str, id: Uuid) -> Option<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    match sqlx::query(sql)
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(id)
        .bind(w.hr.membership_id)
        .execute(&mut *tx)
        .await
    {
        Ok(_) => None,
        Err(sqlx::Error::Database(error)) => error.code().map(|c| c.into_owned()),
        Err(other) => panic!("unexpected error {other}"),
    }
}

async fn payments_of(w: &World, settlement: Uuid) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_scalar("SELECT count(*) FROM eos_settlement_payments WHERE settlement_id = $1")
        .bind(settlement)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

fn transfer(key: Uuid, reference: &str) -> SettlementPaymentInput {
    SettlementPaymentInput {
        idempotency_key: key,
        paid_on: day(2026, 12, 11),
        method: PayoutMethod::BankTransfer,
        reference: Some(reference.to_owned()),
        method_reason: None,
        payee_note: Some("synthetic payee note".to_owned()),
    }
}

/// TC-NT-01 through the case: a worker on 9,000.00 resigns and keeps 10 of his 30 notice days. He
/// owes 20 days = 6,000.00, and nothing is deducted until HR confirms it. A moved last day changes
/// the debt and takes the confirmation back. R6: the worker ended it, so the dues are due in 14 days.
#[tokio::test]
async fn the_workers_notice_debt_is_deducted_only_after_hr_confirms_it() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S201", "INDEFINITE").await;
    let mut resign = case_input(
        worker,
        ExitLegalReason::Resignation,
        ExitInitiatedBy::Employee,
        day(2026, 12, 1),
        day(2026, 12, 11),
    );
    resign.resignation_submitted_on = Some(day(2026, 12, 1));
    let (case_id, draft) = confirmed_case(&w, &resign).await;

    let exit = draft.exit.expect("the settlement read its case");
    assert_eq!(exit.exit_case_id, case_id);
    assert_eq!(exit.notice_owed_by, Some(ExitNoticeSide::Employee));
    assert_eq!(
        (
            exit.notice_required_days,
            exit.notice_given_days,
            exit.notice_shortfall_days
        ),
        (30, 10, 20)
    );
    assert_eq!(exit.wage_base.halalas(), WAGE);
    assert_eq!(exit.notice_owed_calculated.halalas(), 600_000);
    // Calculated, shown, NOT deducted.
    assert_eq!(draft.notice_owed.halalas(), 0);
    assert!(!draft.notice_owed_confirmed);
    assert_eq!(draft.notice_pay.halalas(), 0);
    assert_eq!(draft.compensation.halalas(), 0);
    assert!(warned(&draft, "NOTICE_OWED_NOT_DEDUCTED"));
    assert!(line(&draft, "NOTICE_OWED").is_none());
    assert_eq!(draft.due_by, Some(day(2026, 12, 25)));
    assert!(net_adds_up(&w, draft.id).await);

    // Nothing else can be said on this settlement.
    let error =
        settlements::resolve_exit_lines_of(&w.eos, &hr, &meta(), draft.id, &said(true, true, None))
            .await
            .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "confirm_notice_and_compensation",
        "NOT_BOTH_LINES",
    );
    let error = settlements::resolve_exit_lines_of(
        &w.eos,
        &hr,
        &meta(),
        draft.id,
        &said(true, false, Some(500_000)),
    )
    .await
    .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "contract_compensation",
        "NOT_FOR_TYPE",
    );
    // A refusal stores nothing.
    let unchanged = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(unchanged.notice_owed.halalas(), 0);

    // HR confirms the set-off: 6,000.00 off the net, one self-describing line.
    let deducted = settlements::resolve_exit_lines_of(
        &w.eos,
        &hr,
        &meta(),
        draft.id,
        &said(true, false, None),
    )
    .await
    .unwrap();
    assert_eq!(deducted.notice_owed.halalas(), 600_000);
    assert!(deducted.notice_owed_confirmed);
    assert!(!warned(&deducted, "NOTICE_OWED_NOT_DEDUCTED"));
    assert_eq!(
        deducted.net_amount.halalas(),
        draft.net_amount.halalas() - 600_000
    );
    let owed = line(&deducted, "NOTICE_OWED").expect("the deduction line");
    assert_eq!(owed.kind, EosLineKind::Deduction);
    assert_eq!(
        (
            owed.amount,
            owed.quantity,
            owed.rate.as_deref(),
            owed.wage_base
        ),
        (600_000, Some(20), Some("1/30"), Some(WAGE))
    );
    assert!(net_adds_up(&w, draft.id).await);
    // A plain recalculation with the same figures keeps the confirmation.
    let again = settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &Default::default())
        .await
        .unwrap();
    assert_eq!(again.notice_owed.halalas(), 600_000);

    // The last day moves: 15 days kept, 15 owed = 4,500.00; the confirmation was for 6,000.00.
    eos::exit_cases::update(
        &w.eos,
        &hr,
        &meta(),
        case_id,
        &ExitCasePatch {
            version: 2,
            last_working_day: Some(day(2026, 12, 16)),
            ..ExitCasePatch::default()
        },
    )
    .await
    .unwrap();
    let moved = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(
        moved.exit.unwrap().notice_owed_calculated.halalas(),
        450_000
    );
    assert_eq!(moved.notice_owed.halalas(), 0);
    assert!(!moved.notice_owed_confirmed);
    assert!(warned(&moved, "NOTICE_OWED_NOT_DEDUCTED"));
    // A change of the case took the confirmation back, and the settlement says so (q917-6).
    assert!(!warned(&draft, "NOTICE_CONFIRMATION_TAKEN_BACK"));
    assert!(!warned(&again, "NOTICE_CONFIRMATION_TAKEN_BACK"));
    assert!(warned(&moved, "NOTICE_CONFIRMATION_TAKEN_BACK"));
    assert_eq!(moved.due_by, Some(day(2026, 12, 30)));

    // The database refuses a deduction nobody confirmed, and both notice sides at once.
    assert_eq!(
        sqlstate_of(
            &w,
            "UPDATE eos_settlements SET notice_owed = 450000, net_amount = net_amount - 450000 \
             WHERE tenant_id = $1 AND id = $2 AND $3::uuid IS NOT NULL",
            draft.id
        )
        .await
        .as_deref(),
        Some("23514")
    );
    // The net cannot leave its parts.
    assert_eq!(
        sqlstate_of(
            &w,
            "UPDATE eos_settlements SET notice_pay = 100 WHERE tenant_id = $1 AND id = $2 AND $3::uuid IS NOT NULL",
            draft.id
        )
        .await
        .as_deref(),
        Some("23514")
    );
}

/// The employer ends an indefinite contract without a valid reason and tells the worker on his last
/// day: the notice pay (all 60 days: the day of the notice is not a day of notice) and the Art. 77 compensation both
/// appear, with the warning; the settlement cannot be sent until HR confirms that both are due. The
/// amount the contract fixes replaces the law's. R6: the employer ended it — one week.
#[tokio::test]
async fn notice_pay_and_compensation_need_hr_confirmation_together() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S202", "INDEFINITE").await;
    let (_, draft) = confirmed_case(
        &w,
        &case_input(
            worker,
            ExitLegalReason::EmployerNoValidReason,
            ExitInitiatedBy::Employer,
            day(2026, 12, 10),
            day(2026, 12, 10),
        ),
    )
    .await;
    assert_eq!(draft.termination_type, TerminationType::Art77Unlawful);
    let exit = draft.exit.unwrap();
    assert_eq!(exit.notice_owed_by, Some(ExitNoticeSide::Employer));
    assert_eq!(
        (exit.notice_required_days, exit.notice_shortfall_days),
        (60, 60)
    );
    // 9,000.00 / 30 × 60 days (TC-NT-02).
    assert_eq!(draft.notice_pay.halalas(), 1_800_000);
    assert_eq!(exit.notice_owed_calculated.halalas(), 0);
    let pay = line(&draft, "NOTICE_PAY").expect("the notice pay line");
    assert_eq!(pay.kind, EosLineKind::Earning);
    assert_eq!(
        (pay.amount, pay.quantity, pay.wage_base),
        (1_800_000, Some(60), Some(WAGE))
    );
    // 15 days' wage per year of service, the same arithmetic as TC-A77-01.
    let service_days = (NaiveDate::from_ymd_opt(2026, 12, 10).unwrap()
        - NaiveDate::from_ymd_opt(2020, 1, 1).unwrap())
    .num_days()
        + 1;
    let by_law = exit_lines::compensation(
        WAGE,
        CompensationTerm::Indefinite {
            service_days,
            days_per_year: eos::rules::default_rules().days_per_year,
        },
        None,
    );
    assert!(by_law.amount > 2 * WAGE);
    assert_eq!(draft.compensation.halalas(), by_law.amount);
    let compensation = line(&draft, "ART_77_COMPENSATION").expect("the compensation line");
    assert_eq!(compensation.kind, EosLineKind::Earning);
    assert_eq!(compensation.rate.as_deref(), Some("15_DAYS_PER_YEAR"));
    assert_eq!(compensation.wage_base, Some(WAGE));
    assert_eq!(draft.due_by, Some(day(2026, 12, 17)));
    assert!(warned(&draft, "NOTICE_AND_COMPENSATION_BOTH"));
    assert!(!draft.notice_and_compensation_confirmed);
    assert!(net_adds_up(&w, draft.id).await);
    assert_eq!(
        draft.net_amount.halalas(),
        draft.award_amount.halalas() + draft.leave_encashment.halalas() + 1_800_000 + by_law.amount
    );

    // Not sent while nobody confirmed that both are due.
    let error = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::Conflict,
        "exit_lines",
        "NOTICE_AND_COMPENSATION_BOTH",
    );
    // The worker owes nothing here.
    let error =
        settlements::resolve_exit_lines_of(&w.eos, &hr, &meta(), draft.id, &said(true, true, None))
            .await
            .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "deduct_notice_owed",
        "NOTHING_OWED",
    );
    for wrong in [0, exit_lines::MAX_CONTRACT_COMPENSATION + 1] {
        let error = settlements::resolve_exit_lines_of(
            &w.eos,
            &hr,
            &meta(),
            draft.id,
            &said(false, true, Some(wrong)),
        )
        .await
        .unwrap_err();
        refused(
            &error,
            ErrorCode::ValidationFailed,
            "contract_compensation",
            "OUT_OF_RANGE",
        );
    }

    let confirmed = settlements::resolve_exit_lines_of(
        &w.eos,
        &hr,
        &meta(),
        draft.id,
        &said(false, true, None),
    )
    .await
    .unwrap();
    assert!(confirmed.notice_and_compensation_confirmed);
    // The warning stays: it says what the settlement carries.
    assert!(warned(&confirmed, "NOTICE_AND_COMPENSATION_BOTH"));
    assert_eq!(confirmed.net_amount, draft.net_amount);

    // The contract fixes 50,000.00: it stands as typed, and the confirmation is given for it.
    let typed = settlements::resolve_exit_lines_of(
        &w.eos,
        &hr,
        &meta(),
        draft.id,
        &said(false, true, Some(5_000_000)),
    )
    .await
    .unwrap();
    assert_eq!(typed.compensation.halalas(), 5_000_000);
    assert_eq!(
        typed.contract_compensation.map(Money::halalas),
        Some(5_000_000)
    );
    assert!(typed.notice_and_compensation_confirmed);
    let compensation = line(&typed, "ART_77_COMPENSATION").unwrap();
    assert_eq!(compensation.rate.as_deref(), Some("CONTRACT_AMOUNT"));
    assert_eq!(compensation.wage_base, None);
    assert!(net_adds_up(&w, draft.id).await);
    // The typed amount survives a recalculation, with its confirmation.
    let again = settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &Default::default())
        .await
        .unwrap();
    assert_eq!(again.compensation.halalas(), 5_000_000);
    assert!(again.notice_and_compensation_confirmed);

    // The officer reads, he does not decide; another company finds nothing.
    let error = settlements::resolve_exit_lines_of(
        &w.eos,
        &caller(&w.officer),
        &meta(),
        draft.id,
        &said(false, false, None),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = settlements::resolve_exit_lines_of(
        &w.eos,
        &caller(&w.stranger),
        &meta(),
        draft.id,
        &said(false, false, None),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // What was said is audited as amounts and flags.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'eos.settlement.exit_lines_resolve' AND entity_id = $1",
    )
    .bind(draft.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited, 2);
}

/// Art. 77(2) through the case: a fixed term ended early without a valid reason pays the wage of
/// the rest of the term (the arithmetic of TC-A77-03) and no notice — a fixed term has none.
#[tokio::test]
async fn a_fixed_term_ended_early_pays_the_rest_of_the_term() {
    let w = world().await;
    let worker = employee(&w, "S203", "FIXED").await;
    let (_, draft) = confirmed_case(
        &w,
        &case_input(
            worker,
            ExitLegalReason::EmployerNoValidReason,
            ExitInitiatedBy::Employer,
            day(2026, 12, 10),
            day(2026, 12, 10),
        ),
    )
    .await;
    let exit = draft.exit.unwrap();
    assert_eq!((exit.notice_owed_by, exit.notice_required_days), (None, 0));
    assert_eq!(draft.notice_pay.halalas(), 0);
    assert!(line(&draft, "NOTICE_PAY").is_none());
    // 2026-12-11 … 2027-12-31: 12 months and 21 days = 381 days of 1/30 of the wage.
    let days = exit_lines::remaining_term_days(
        NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
        NaiveDate::from_ymd_opt(2027, 12, 31).unwrap(),
    );
    assert_eq!(days, 381);
    assert_eq!(draft.compensation.halalas(), 11_430_000);
    let compensation = line(&draft, "ART_77_COMPENSATION").unwrap();
    assert_eq!(
        (compensation.quantity, compensation.rate.as_deref()),
        (Some(381), Some("REMAINING_TERM"))
    );
    // One line of the two: nothing to confirm, no warning.
    assert!(!warned(&draft, "NOTICE_AND_COMPENSATION_BOTH"));
    assert!(net_adds_up(&w, draft.id).await);
}

/// A settlement without an exit case reads as before 0118: no notice line, no deadline, the same
/// net. Its JSON always carries the three amounts (0) and leaves the absent parts out.
#[tokio::test]
async fn a_settlement_without_a_case_keeps_its_net() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S204", "INDEFINITE").await;
    let plain = settlements::create(
        &w.eos,
        &hr,
        &meta(),
        &SettlementInput {
            employee_id: worker,
            termination_type: TerminationType::ContractEnd,
            last_working_day: day(2026, 12, 10),
            note: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (
            plain.notice_pay.halalas(),
            plain.notice_owed.halalas(),
            plain.compensation.halalas()
        ),
        (0, 0, 0)
    );
    assert!(plain.exit.is_none() && plain.due_by.is_none() && plain.payment.is_none());
    assert_eq!(
        plain.net_amount.halalas(),
        plain.award_amount.halalas() + plain.leave_encashment.halalas()
            - plain.loan_deduction.halalas()
            - plain.custody_deduction.halalas()
    );
    assert!(plain.net_amount.halalas() > 0);
    let json = serde_json::to_value(&plain).unwrap();
    assert_eq!(json["notice_pay"], 0);
    assert_eq!(json["notice_owed_confirmed"], false);
    for absent in ["exit", "due_by", "payment", "contract_compensation"] {
        assert!(json.get(absent).is_none(), "{absent} is left out");
    }
    assert!(plain.lines.iter().all(|l| {
        !["NOTICE_PAY", "NOTICE_OWED", "ART_77_COMPENSATION"].contains(&l.code.as_str())
    }));
    // The award lines say which wage they used.
    assert!(
        plain
            .lines
            .iter()
            .filter(|l| l.code.starts_with("EOS_"))
            .all(|l| l.wage_base == Some(plain.wage_base.halalas()))
    );
    // Nothing to say about lines it does not have.
    let error = settlements::resolve_exit_lines_of(
        &w.eos,
        &hr,
        &meta(),
        plain.id,
        &said(true, false, None),
    )
    .await
    .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "deduct_notice_owed",
        "NOTHING_OWED",
    );
}

/// The payment record: refused before CONFIRMED (by the service and by the database), needs
/// `eos.settlement.manage`, another company finds nothing, the method rules of salaries, one row
/// however often it is pressed, the same key answers the first result, and a paid settlement and
/// its exit case cannot be cancelled.
#[tokio::test]
async fn a_confirmed_settlement_is_paid_once() {
    let w = world().await;
    let (hr, owner) = (caller(&w.hr), caller(&w.owner));
    let worker = employee(&w, "S205", "INDEFINITE").await;
    let (case_id, draft) = confirmed_case(
        &w,
        &case_input(
            worker,
            ExitLegalReason::EmployerWithNotice,
            ExitInitiatedBy::Employer,
            day(2026, 10, 1),
            day(2026, 12, 20),
        ),
    )
    .await;
    assert!(draft.net_amount.halalas() > 0);
    let key = Uuid::now_v7();
    const INSERT: &str = "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, \
         reference, recorded_by_membership_id) \
         SELECT $1, id, net_amount, DATE '2026-12-11', 'BANK_TRANSFER', 'SQL-1', $3 FROM eos_settlements WHERE id = $2";

    // Before CONFIRMED: refused by the service, and by the database for whoever goes around it.
    let error =
        settlement_payments::record(&w.eos, &hr, &meta(), draft.id, &transfer(key, "TRF-1"))
            .await
            .unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "NOT_CONFIRMED");
    assert_eq!(
        sqlstate_of(&w, INSERT, draft.id).await.as_deref(),
        Some("23514")
    );
    confirm_row(&w, draft.id).await;

    // Rights and isolation.
    let error = settlement_payments::record(
        &w.eos,
        &caller(&w.officer),
        &meta(),
        draft.id,
        &transfer(key, "TRF-1"),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = settlement_payments::record(
        &w.eos,
        &caller(&w.stranger),
        &meta(),
        draft.id,
        &transfer(key, "TRF-1"),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = settlement_payments::record(
        &w.eos,
        &hr,
        &meta(),
        Uuid::now_v7(),
        &transfer(key, "TRF-1"),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // The method rules of salaries: no cheque; cash only with the recorded exemption.
    let mut cash = transfer(key, "TRF-1");
    cash.method = PayoutMethod::Cash;
    cash.reference = None;
    cash.method_reason = Some("synthetic reason for cash".to_owned());
    let error = settlement_payments::record(&w.eos, &hr, &meta(), draft.id, &cash)
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "method",
        "CASH_NOT_EXEMPT",
    );
    let mut cheque = cash.clone();
    cheque.method = PayoutMethod::Cheque;
    cheque.reference = Some("CHQ-1".to_owned());
    let error = settlement_payments::record(&w.eos, &hr, &meta(), draft.id, &cheque)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "method", "NOT_OFFERED");
    let mut late = transfer(key, "TRF-1");
    late.paid_on = day(2026, 12, 12);
    let error = settlement_payments::record(&w.eos, &hr, &meta(), draft.id, &late)
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "paid_on",
        "FUTURE_DATE",
    );
    assert_eq!(payments_of(&w, draft.id).await, 0);
    // Only the whole net is a payment.
    assert_eq!(
        sqlstate_of(
            &w,
            "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, \
             recorded_by_membership_id) VALUES ($1, $2, 1, DATE '2026-12-11', 'BANK_TRANSFER', 'SQL-1', $3)",
            draft.id
        )
        .await
        .as_deref(),
        Some("23514")
    );

    // Recorded: the whole net, by whom, when.
    let paid =
        settlement_payments::record(&w.eos, &hr, &meta(), draft.id, &transfer(key, " TRF-1 "))
            .await
            .unwrap();
    let payment = paid.payment.clone().expect("the payment");
    assert_eq!(payment.amount, paid.net_amount);
    assert_eq!(payment.paid_on, day(2026, 12, 11));
    assert_eq!(payment.method, PayoutMethod::BankTransfer);
    assert_eq!(payment.reference.as_deref(), Some("TRF-1"));
    assert_eq!(payment.recorded_by_membership_id, w.hr.membership_id);
    assert_eq!(paid.status, SettlementStatus::Confirmed);
    // Paid on 11 December, nine days before the last working day: accepted, and said (q917-2).
    assert!(warned(&paid, "PAID_BEFORE_LAST_DAY"));

    // The same key with the same content: the first result, nothing stored again.
    let repeat =
        settlement_payments::record(&w.eos, &hr, &meta(), draft.id, &transfer(key, "TRF-1"))
            .await
            .unwrap();
    assert_eq!(repeat.payment, Some(payment.clone()));
    // The same key with other content.
    let error =
        settlement_payments::record(&w.eos, &hr, &meta(), draft.id, &transfer(key, "TRF-2"))
            .await
            .unwrap_err();
    refused(&error, ErrorCode::Conflict, "idempotency_key", "KEY_REUSED");
    // A second press with a new key, by anybody.
    for who in [&hr, &owner] {
        let error = settlement_payments::record(
            &w.eos,
            who,
            &meta(),
            draft.id,
            &transfer(Uuid::now_v7(), "TRF-1"),
        )
        .await
        .unwrap_err();
        refused(&error, ErrorCode::Conflict, "payment", "ALREADY_PAID");
    }
    assert_eq!(payments_of(&w, draft.id).await, 1);
    // The database holds the same line: one payment per settlement, never changed, never removed.
    assert_eq!(
        sqlstate_of(&w, INSERT, draft.id).await.as_deref(),
        Some("23505")
    );
    assert_eq!(
        sqlstate_of(
            &w,
            "UPDATE eos_settlement_payments SET amount = amount + 1 \
             WHERE tenant_id = $1 AND settlement_id = $2 AND $3::uuid IS NOT NULL",
            draft.id
        )
        .await
        .as_deref(),
        Some("42501")
    );
    assert_eq!(
        sqlstate_of(
            &w,
            "DELETE FROM eos_settlement_payments WHERE tenant_id = $1 AND settlement_id = $2 AND $3::uuid IS NOT NULL",
            draft.id
        )
        .await
        .as_deref(),
        Some("42501")
    );

    // The readers see it; the list too.
    let read = settlements::get(&w.eos, &caller(&w.officer), draft.id)
        .await
        .unwrap();
    assert_eq!(read.payment, Some(payment.clone()));
    let page = settlement_list::list(
        &w.eos,
        &hr,
        &SettlementFilter {
            employee_id: Some(worker),
            ..SettlementFilter::default()
        },
        &kernel::PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].payment, Some(payment.clone()));

    // R12: a paid settlement and its case are not cancelled. The case closed with the payment (T-0290 S-H).
    let error = settlements::cancel(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "NOT_DRAFT");
    let case = eos::exit_cases::get(&w.eos, &hr, case_id).await.unwrap();
    let error = eos::exit_cases::cancel(
        &w.eos,
        &hr,
        &meta(),
        case_id,
        &ExitCancelInput {
            version: case.version,
            reason: ExitCancelReason::DecidedOtherwise,
            note: None,
        },
    )
    .await
    .unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "NOT_OPEN");
    assert_eq!(payments_of(&w, draft.id).await, 1);

    // One audit row, without the reference and the note.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE action = 'eos.settlement.payment_record' AND entity_id = $1",
    )
    .bind(draft.id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited.len(), 1);
    assert_eq!(audited[0]["amount"], paid.net_amount.halalas());
    assert_eq!(audited[0]["method"], "BANK_TRANSFER");
    let text = audited[0].to_string();
    assert!(!text.contains("TRF-1") && !text.contains("synthetic payee note"));
}

/// Nobody records the payment of his own settlement (as for his own salary); somebody else does.
/// With the company's cash exemption recorded, cash is a way to pay, with its reason.
#[tokio::test]
async fn nobody_records_his_own_payment() {
    let w = world().await;
    let (hr, owner) = (caller(&w.hr), caller(&w.owner));
    let himself = employee(&w, "S206", "INDEFINITE").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
        .bind(himself)
        .bind(w.hr.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let his = settlements::create(
        &w.eos,
        &owner,
        &meta(),
        &SettlementInput {
            employee_id: himself,
            termination_type: TerminationType::ContractEnd,
            last_working_day: day(2026, 12, 10),
            note: None,
        },
    )
    .await
    .unwrap();
    confirm_row(&w, his.id).await;
    let error = settlement_payments::record(
        &w.eos,
        &hr,
        &meta(),
        his.id,
        &transfer(Uuid::now_v7(), "TRF-7"),
    )
    .await
    .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "settlement_id",
        "OWN_SETTLEMENT",
    );
    assert_eq!(payments_of(&w, his.id).await, 0);

    // The company records its exemption: cash is offered, with a reason and without a reference.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES \
         ($1, 'payroll.cash_exemption_reference', 'string', '\"SYN-1\"'::jsonb), \
         ($1, 'payroll.cash_exemption_date', 'string', '\"2026-01-01\"'::jsonb)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let cash = SettlementPaymentInput {
        paid_on: day(2026, 12, 11),
        method: PayoutMethod::Cash,
        reference: None,
        method_reason: Some("synthetic reason for cash".to_owned()),
        payee_note: None,
        idempotency_key: Uuid::now_v7(),
    };
    let paid = settlement_payments::record(&w.eos, &owner, &meta(), his.id, &cash)
        .await
        .unwrap();
    assert!(!warned(&paid, "PAID_BEFORE_LAST_DAY"), "paid after it");
    let payment = paid.payment.unwrap();
    assert_eq!(payment.method, PayoutMethod::Cash);
    assert_eq!(payment.reference, None);
    assert_eq!(payment.recorded_by_membership_id, w.owner.membership_id);
    // He reads his own settlement's payment state like any reader with the right.
    assert_eq!(payments_of(&w, his.id).await, 1);
}

/// q917-1: a wrong payment record is reversed with a reason and the right one recorded after it. Both
/// rows stay, one payment is live, the settlement stays CONFIRMED with the same net, its case is closed
/// with the same dates, and an old retry never passes for a payment.
#[tokio::test]
async fn a_wrong_payment_is_reversed_and_the_right_one_recorded() {
    let w = world().await;
    let (hr, owner) = (caller(&w.hr), caller(&w.owner));
    let (case_id, draft) = confirmed_settlement(&w, "S401").await;
    let case_before = eos::exit_cases::get(&w.eos, &hr, case_id).await.unwrap();
    let (first_key, reversal_key) = (Uuid::now_v7(), Uuid::now_v7());
    let first = transfer(first_key, "TRF-WRONG");
    let paid = settlement_payments::record(&w.eos, &hr, &meta(), draft.id, &first)
        .await
        .unwrap();
    let wrong = paid.payment.clone().unwrap();
    let take_back = reversal(wrong.id, reversal_key, "  synthetic wrong date ");

    // Rights, isolation, the reason, and the payment that is meant.
    let refusal = async |who: &Principal, input: &SettlementPaymentReversalInput| {
        settlement_payments::reverse(&w.eos, &caller(who), &meta(), draft.id, input)
            .await
            .unwrap_err()
    };
    assert_eq!(
        refusal(&w.officer, &take_back).await.code,
        ErrorCode::Forbidden
    );
    assert_eq!(
        refusal(&w.stranger, &take_back).await.code,
        ErrorCode::NotFound
    );
    for (reason, code) in [("  ", "REQUIRED"), ("too short", "LENGTH")] {
        let error = refusal(&w.hr, &reversal(wrong.id, reversal_key, reason)).await;
        refused(&error, ErrorCode::ValidationFailed, "reason", code);
    }
    let error = refusal(
        &w.hr,
        &reversal(Uuid::now_v7(), reversal_key, "synthetic wrong date"),
    )
    .await;
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "payment_id",
        "NOT_FOUND",
    );
    let still = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(still, paid, "a refusal changes nothing");

    let unpaid = settlement_payments::reverse(&w.eos, &hr, &meta(), draft.id, &take_back)
        .await
        .unwrap();
    assert_eq!(unpaid.payment, None);
    assert!(!warned(&unpaid, "PAID_BEFORE_LAST_DAY"));
    assert_eq!(unpaid.status, SettlementStatus::Confirmed);
    assert_eq!(unpaid.net_amount, paid.net_amount);
    assert_eq!(unpaid.payment_reversals.len(), 1);
    let kept = unpaid.payment_reversals[0].clone();
    assert_eq!(kept.payment, wrong, "the wrong record stays as it was");
    assert_eq!(kept.reason, "synthetic wrong date");
    assert_eq!(kept.reversed_by_membership_id, w.hr.membership_id);

    // The same save again changes nothing; other content under its key, or a second reversal, is refused.
    let repeat = settlement_payments::reverse(&w.eos, &hr, &meta(), draft.id, &take_back)
        .await
        .unwrap();
    assert_eq!(repeat, unpaid);
    let error = refusal(
        &w.hr,
        &reversal(wrong.id, reversal_key, "another synthetic reason"),
    )
    .await;
    refused(&error, ErrorCode::Conflict, "idempotency_key", "KEY_REUSED");
    let again = reversal(wrong.id, Uuid::now_v7(), "synthetic wrong date");
    let error = refusal(&w.owner, &again).await;
    refused(
        &error,
        ErrorCode::Conflict,
        "payment_id",
        "ALREADY_REVERSED",
    );
    // A late retry of the reversed payment is not answered as paid.
    let error = settlement_payments::record(&w.eos, &hr, &meta(), draft.id, &first)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "idempotency_key", "KEY_REUSED");
    // The database: no payment beside the reversal that does not name it.
    let unnamed = "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, \
         recorded_by_membership_id) \
         SELECT $1, id, net_amount, DATE '2026-12-11', 'BANK_TRANSFER', 'SQL-1', $3 FROM eos_settlements WHERE id = $2";
    assert_eq!(
        sqlstate_of(&w, unnamed, draft.id).await.as_deref(),
        Some("23505")
    );

    // The right payment, by somebody else; a second one is refused by the service and the database.
    let right = settlement_payments::record(
        &w.eos,
        &owner,
        &meta(),
        draft.id,
        &transfer(Uuid::now_v7(), "TRF-RIGHT"),
    )
    .await
    .unwrap();
    let live = right.payment.clone().unwrap();
    assert_ne!(live.id, wrong.id);
    assert_eq!(live.reference.as_deref(), Some("TRF-RIGHT"));
    assert_eq!(live.amount, paid.net_amount);
    assert_eq!(right.payment_reversals, vec![kept.clone()]);
    let error = settlement_payments::record(
        &w.eos,
        &hr,
        &meta(),
        draft.id,
        &transfer(Uuid::now_v7(), "TRF-3"),
    )
    .await
    .unwrap_err();
    refused(&error, ErrorCode::Conflict, "payment", "ALREADY_PAID");
    let named = "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, \
         recorded_by_membership_id, replaces_reversal_id) \
         SELECT $1, s.id, s.net_amount, DATE '2026-12-11', 'BANK_TRANSFER', 'SQL-1', $3, r.id \
         FROM eos_settlements s JOIN eos_settlement_payment_reversals r ON r.settlement_id = s.id WHERE s.id = $2";
    for sql in [unnamed, named] {
        assert_eq!(
            sqlstate_of(&w, sql, draft.id).await.as_deref(),
            Some("23505")
        );
    }
    // The repeat of the old reversal leaves the new payment alone.
    let repeat = settlement_payments::reverse(&w.eos, &hr, &meta(), draft.id, &take_back)
        .await
        .unwrap();
    assert_eq!(repeat.payment, Some(live.clone()));

    // The new one can be wrong too: history in order, still nothing live twice.
    let second = reversal(live.id, Uuid::now_v7(), "synthetic second mistake");
    let twice = settlement_payments::reverse(&w.eos, &hr, &meta(), draft.id, &second)
        .await
        .unwrap();
    assert_eq!(twice.payment, None);
    let order: Vec<Uuid> = twice
        .payment_reversals
        .iter()
        .map(|r| r.payment.id)
        .collect();
    assert_eq!(order, vec![wrong.id, live.id]);
    let last = settlement_payments::record(
        &w.eos,
        &hr,
        &meta(),
        draft.id,
        &transfer(Uuid::now_v7(), "TRF-LAST"),
    )
    .await
    .unwrap();
    assert_eq!(payments_of(&w, draft.id).await, 3);

    // Every reader agrees: the list and the document.
    let page = settlement_list::list(
        &w.eos,
        &hr,
        &SettlementFilter {
            employee_id: Some(draft.employee_id),
            ..SettlementFilter::default()
        },
        &kernel::PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(page.items, vec![last.clone()]);
    let document = settlements::document(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(document.settlement, last);
    // The exit case closed with each payment and opened with each reversal (T-0290 S-H); nothing else of it moved.
    use eos::exit_cases::ExitCaseEventKind::{Completed, Reopened};
    let case_after = eos::exit_cases::get(&w.eos, &hr, case_id).await.unwrap();
    let moves: Vec<_> = case_after
        .events
        .iter()
        .skip(case_before.events.len())
        .map(|event| event.kind)
        .collect();
    assert_eq!(moves, [Completed, Reopened, Completed, Reopened, Completed]);
    assert_eq!(
        eos::exit_cases::ExitCase {
            status: case_before.status,
            version: case_before.version,
            completed_at: None,
            updated_at: case_before.updated_at,
            events: case_before.events.clone(),
            ..case_after
        },
        case_before
    );

    // Neither row is ever changed or removed.
    for sql in [
        "UPDATE eos_settlement_payment_reversals SET reason = 'another synthetic reason' \
         WHERE tenant_id = $1 AND settlement_id = $2 AND $3::uuid IS NOT NULL",
        "DELETE FROM eos_settlement_payment_reversals \
         WHERE tenant_id = $1 AND settlement_id = $2 AND $3::uuid IS NOT NULL",
        "UPDATE eos_settlement_payments SET replaces_reversal_id = NULL \
         WHERE tenant_id = $1 AND settlement_id = $2 AND $3::uuid IS NOT NULL",
    ] {
        assert_eq!(
            sqlstate_of(&w, sql, draft.id).await.as_deref(),
            Some("42501")
        );
    }

    // Two reversals, two audit rows, no free text and no reference in them.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Vec<(serde_json::Value, serde_json::Value)> = sqlx::query_as(
        "SELECT before_data, after_data FROM audit_events \
         WHERE action = 'eos.settlement.payment_reverse' AND entity_id = $1",
    )
    .bind(draft.id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited.len(), 2);
    for (before, after) in &audited {
        assert_eq!(before["amount"], paid.net_amount.halalas());
        assert_eq!(before["method"], "BANK_TRANSFER");
        let text = format!("{before}{after}");
        assert!(!text.contains("TRF-") && !text.contains("synthetic"));
    }
}

/// Nobody reverses the payment record of his own settlement.
#[tokio::test]
async fn nobody_reverses_his_own_payment() {
    let w = world().await;
    let (_, settlement) = confirmed_settlement(&w, "S402").await;
    let paid = settlement_payments::record(
        &w.eos,
        &caller(&w.owner),
        &meta(),
        settlement.id,
        &transfer(Uuid::now_v7(), "TRF-1"),
    )
    .await
    .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
        .bind(settlement.employee_id)
        .bind(w.hr.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let input = reversal(
        paid.payment.unwrap().id,
        Uuid::now_v7(),
        "synthetic wrong date",
    );
    let error =
        settlement_payments::reverse(&w.eos, &caller(&w.hr), &meta(), settlement.id, &input)
            .await
            .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "settlement_id",
        "OWN_SETTLEMENT",
    );
    settlement_payments::reverse(&w.eos, &caller(&w.owner), &meta(), settlement.id, &input)
        .await
        .unwrap();
}

/// Two people at the same moment: one reversal and one new payment win, also when both go around the
/// service and its row lock.
#[tokio::test]
async fn two_requests_at_once_leave_one_live_payment() {
    let w = world().await;
    let (hr, owner) = (caller(&w.hr), caller(&w.owner));
    let (_, settlement) = confirmed_settlement(&w, "S403").await;
    let id = settlement.id;
    let paid =
        settlement_payments::record(&w.eos, &hr, &meta(), id, &transfer(Uuid::now_v7(), "TRF-1"))
            .await
            .unwrap();
    let wrong = paid.payment.unwrap().id;
    let (one_input, other_input) = (
        reversal(wrong, Uuid::now_v7(), "synthetic wrong date"),
        reversal(wrong, Uuid::now_v7(), "synthetic wrong date"),
    );
    let (none, ours) = (meta(), meta());
    let (a, b) = tokio::join!(
        settlement_payments::reverse(&w.eos, &hr, &none, id, &one_input),
        settlement_payments::reverse(&w.eos, &owner, &ours, id, &other_input),
    );
    let lost = match (a, b) {
        (Ok(_), Err(error)) | (Err(error), Ok(_)) => error,
        other => panic!("one of two reversals wins: {other:?}"),
    };
    refused(&lost, ErrorCode::Conflict, "payment_id", "ALREADY_REVERSED");

    // Straight into the database: the second insert waits for the first and then meets the key.
    const NAMED: &str = "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, \
         reference, recorded_by_membership_id, replaces_reversal_id) \
         SELECT $1, s.id, s.net_amount, DATE '2026-12-11', 'BANK_TRANSFER', 'SQL-1', $3, r.id \
         FROM eos_settlements s JOIN eos_settlement_payment_reversals r ON r.settlement_id = s.id WHERE s.id = $2";
    let mut first = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(NAMED)
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(id)
        .bind(w.hr.membership_id)
        .execute(&mut *first)
        .await
        .unwrap();
    let (second, ()) = tokio::join!(sqlstate_of(&w, NAMED, id), async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        first.rollback().await.unwrap();
    });
    assert_eq!(second, None, "the first one gave up: the second is let in");
    let mut first = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(NAMED)
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(id)
        .bind(w.hr.membership_id)
        .execute(&mut *first)
        .await
        .unwrap();
    let (second, ()) = tokio::join!(sqlstate_of(&w, NAMED, id), async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        first.commit().await.unwrap();
    });
    assert_eq!(second.as_deref(), Some("23505"));

    // The same through the service, after that one is reversed.
    let live = settlements::get(&w.eos, &hr, id).await.unwrap().payment;
    settlement_payments::reverse(
        &w.eos,
        &hr,
        &meta(),
        id,
        &reversal(live.unwrap().id, Uuid::now_v7(), "synthetic wrong date"),
    )
    .await
    .unwrap();
    let (pay_a, pay_b) = (
        transfer(Uuid::now_v7(), "TRF-A"),
        transfer(Uuid::now_v7(), "TRF-B"),
    );
    let (a, b) = tokio::join!(
        settlement_payments::record(&w.eos, &hr, &none, id, &pay_a),
        settlement_payments::record(&w.eos, &owner, &ours, id, &pay_b),
    );
    let lost = match (a, b) {
        (Ok(_), Err(error)) | (Err(error), Ok(_)) => error,
        other => panic!("one of two payments wins: {other:?}"),
    };
    refused(&lost, ErrorCode::Conflict, "payment", "ALREADY_PAID");
    assert_eq!(payments_of(&w, id).await, 3);
}

/// q917-6: once a confirmed deduction was taken back, the settlement keeps saying so through further
/// recalculations and is not sent, until HR answers: deduct, or do not deduct.
#[tokio::test]
async fn a_deduction_taken_back_is_said_until_hr_answers() {
    let w = world().await;
    let hr = caller(&w.hr);
    const TAKEN_BACK: &str = "NOTICE_CONFIRMATION_TAKEN_BACK";
    for (code, deduct) in [("S404", true), ("S405", false)] {
        let worker = employee(&w, code, "INDEFINITE").await;
        let mut resign = case_input(
            worker,
            ExitLegalReason::Resignation,
            ExitInitiatedBy::Employee,
            day(2026, 12, 1),
            day(2026, 12, 11),
        );
        resign.resignation_submitted_on = Some(day(2026, 12, 1));
        let (_, draft) = confirmed_case(&w, &resign).await;
        let answer = async |deduct: bool| {
            settlements::resolve_exit_lines_of(
                &w.eos,
                &hr,
                &meta(),
                draft.id,
                &said(deduct, false, None),
            )
            .await
            .unwrap()
        };
        let recalculate = async || {
            settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &Default::default())
                .await
                .unwrap()
        };
        // Never confirmed: the general warning only.
        let never = recalculate().await;
        assert!(warned(&never, "NOTICE_OWED_NOT_DEDUCTED") && !warned(&never, TAKEN_BACK));
        assert!(!warned(&answer(true).await, TAKEN_BACK));

        raise_other_allowance(&w, worker, 30_000).await;
        for _ in 0..2 {
            let taken = recalculate().await;
            assert_eq!(taken.notice_owed.halalas(), 0);
            assert!(warned(&taken, "NOTICE_OWED_NOT_DEDUCTED") && warned(&taken, TAKEN_BACK));
            let error = settlements::submit(&w.eos, &hr, &meta(), draft.id)
                .await
                .unwrap_err();
            refused(
                &error,
                ErrorCode::Conflict,
                "exit_lines",
                "CONFIRMATION_OUTDATED",
            );
        }
        let answered = answer(deduct).await;
        assert!(!warned(&answered, TAKEN_BACK));
        assert_eq!(warned(&answered, "NOTICE_OWED_NOT_DEDUCTED"), !deduct);
        let sent = settlements::submit(&w.eos, &hr, &meta(), draft.id)
            .await
            .unwrap();
        assert_eq!(sent.status, SettlementStatus::PendingApproval);
        assert_eq!(sent.notice_owed.halalas(), if deduct { 620_000 } else { 0 });
        assert!(!warned(&sent, TAKEN_BACK));
    }
}

/// q917-10: with the amounts HR saw, the exit lines are saved only while they are the current ones.
#[tokio::test]
async fn the_exit_lines_are_held_to_the_amounts_hr_saw() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S406", "INDEFINITE").await;
    let (_, draft) = confirmed_case(
        &w,
        &case_input(
            worker,
            ExitLegalReason::EmployerNoValidReason,
            ExitInitiatedBy::Employer,
            day(2026, 12, 10),
            day(2026, 12, 10),
        ),
    )
    .await;
    let seen = |s: &Settlement, contract: Option<i64>| SettlementExitLinesInput {
        seen_notice_owed: Some(Money::from_halalas(0)),
        seen_notice_pay: Some(s.notice_pay),
        seen_compensation: Some(s.compensation),
        ..said(false, true, contract)
    };
    let save = async |input: SettlementExitLinesInput| {
        settlements::resolve_exit_lines_of(&w.eos, &hr, &meta(), draft.id, &input).await
    };
    let changed = |error: AppError, fields: &[&str]| {
        assert_eq!(error.code, ErrorCode::Conflict);
        let expected: Vec<_> = fields
            .iter()
            .map(|f| ((*f).to_owned(), "AMOUNTS_CHANGED".to_owned()))
            .collect();
        assert_eq!(codes(&error), expected);
    };
    // What HR saw is current: saved, also when this very save replaces the compensation.
    save(seen(&draft, None)).await.unwrap();
    let typed = save(seen(&draft, Some(5_000_000))).await.unwrap();
    assert_eq!(typed.compensation.halalas(), 5_000_000);
    // Somebody still on the old page: his save does not replace the one above.
    changed(
        save(seen(&draft, None)).await.unwrap_err(),
        &["seen_compensation"],
    );
    let mut owed = seen(&typed, Some(5_000_000));
    owed.seen_notice_owed = Some(Money::from_halalas(1));
    changed(save(owed).await.unwrap_err(), &["seen_notice_owed"]);

    // The wage moves while HR reads the page: refused, nothing stored; without the seen amounts as before.
    raise_other_allowance(&w, worker, 30_000).await;
    changed(
        save(seen(&typed, Some(5_000_000))).await.unwrap_err(),
        &["seen_notice_pay"],
    );
    // Only the warnings of the read say that the wage is another one now (T-0280 S4a), and that nobody reviewed his last days.
    let mut stored = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(
        stored.warnings.pop().as_deref(),
        Some("ATTENDANCE_SHEET_MISSING")
    );
    assert_eq!(stored.warnings.pop().as_deref(), Some("WAGE_CHANGED"));
    assert_eq!(stored, typed);
    let blind = save(said(false, true, Some(5_000_000))).await.unwrap();
    assert_eq!(blind.notice_pay.halalas(), 1_860_000);
    save(seen(&blind, Some(5_000_000))).await.unwrap();
}

/// Migration 0123 over a payment recorded before it: the row is untouched and live, the code of the
/// release before (it never names the new column) still cannot add a second one, and it can be reversed.
#[tokio::test]
async fn a_payment_recorded_before_the_migration_stays_live() {
    let db = TestDb::create_empty().await;
    db::migrations::MIGRATOR
        .run_to(122, db.migrator())
        .await
        .unwrap();
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let settlement: Uuid = sqlx::query_scalar(
        "WITH l AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
           VALUES ($1, 'منشأة تجريبية', 'Synthetic Co') RETURNING id), \
         e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
           family_name_en, nationality, gender, hire_date, legal_entity_id) \
           SELECT $1, 'M9', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', id FROM l \
           RETURNING id) \
         INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
           wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
         SELECT $1, id, 'CONTRACT_END', DATE '2026-12-10', 365, 100, 100, 0, 0, 100, '{}' FROM e RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for status in ["PENDING_APPROVAL", "CONFIRMED"] {
        sqlx::query(
            "UPDATE eos_settlements SET status = $2, \
             confirmed_at = CASE WHEN $2 = 'CONFIRMED' THEN now() END WHERE id = $1",
        )
        .bind(settlement)
        .bind(status)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    const OLD_INSERT: &str = "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, \
         reference, recorded_by_membership_id) VALUES ($1, $2, 100, DATE '2026-12-11', 'BANK_TRANSFER', 'SQL-1', $3) \
         ON CONFLICT DO NOTHING RETURNING id";
    let old_insert = async |tx: &mut db::TenantTx| -> Option<Uuid> {
        sqlx::query_scalar(OLD_INSERT)
            .bind(t)
            .bind(settlement)
            .bind(hr.membership_id)
            .fetch_optional(&mut **tx)
            .await
            .unwrap()
    };
    let payment = old_insert(&mut tx)
        .await
        .expect("paid before the migration");
    tx.commit().await.unwrap();

    db::migrations::MIGRATOR.run(db.migrator()).await.unwrap();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    assert_eq!(old_insert(&mut tx).await, None);
    let live: Vec<Uuid> = sqlx::query_scalar(
        "SELECT p.id FROM eos_settlement_payments p WHERE p.replaces_reversal_id IS NULL AND NOT EXISTS \
         (SELECT 1 FROM eos_settlement_payment_reversals r WHERE r.payment_id = p.id)",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(live, vec![payment]);
    sqlx::query(
        "INSERT INTO eos_settlement_payment_reversals (tenant_id, settlement_id, payment_id, reason, idempotency_key, \
         reversed_by_membership_id) VALUES ($1, $2, $3, 'Synthetic reason', gen_random_uuid(), $4)",
    )
    .bind(t)
    .bind(settlement)
    .bind(payment)
    .bind(hr.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
}

/// Migration 0118 (3): the day a notice is given stops counting. An open case stored with the old
/// count (`last − notice + 1`) gets the new one, its version raised and one history row by the
/// system; a closed case, and a count that was never the old one, stay as they are. Forced RLS is
/// back on both tables, and a notice on the last working day (0 days) is storable.
#[tokio::test]
async fn the_migration_stops_counting_the_day_of_the_notice_on_open_cases() {
    let db = TestDb::create_empty().await;
    // Everything before 0118.
    db::migrations::MIGRATOR
        .run_to(117, db.migrator())
        .await
        .unwrap();
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة تجريبية', 'Synthetic Co') \
         RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // (code, notice date, last day, stored count, how the case ends up before the migration)
    let rows = [
        ("M1", "2026-12-01", "2026-12-10", 10, "DRAFT"),
        ("M2", "2026-12-10", "2026-12-10", 1, "IN_PROGRESS"),
        ("M3", "2026-12-01", "2026-12-10", 10, "CANCELLED"),
        ("M4", "2026-12-01", "2026-12-10", 10, "COMPLETED"),
        // Never the old count (a hand-made row): not guessed at.
        ("M5", "2026-12-01", "2026-12-10", 5, "DRAFT"),
    ];
    let mut cases = Vec::new();
    for (code, notice, last, given, end) in rows {
        let employee: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let case: Uuid = sqlx::query_scalar(
            "INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, notice_date, last_working_day, \
             notice_required_days, notice_given_days) \
             VALUES ($1, $2, 'EMPLOYER', 'EMPLOYER_WITH_NOTICE', $3::date, $4::date, 60, $5) RETURNING id",
        )
        .bind(t)
        .bind(employee)
        .bind(notice)
        .bind(last)
        .bind(given)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let steps: &[&str] = match end {
            "IN_PROGRESS" => &["IN_PROGRESS"],
            "COMPLETED" => &["IN_PROGRESS", "COMPLETED"],
            "CANCELLED" => &["CANCELLED"],
            _ => &[],
        };
        for status in steps {
            sqlx::query(
                "UPDATE exit_cases SET status = $2, version = version + 1, \
                 confirmed_at = CASE WHEN $2 = 'IN_PROGRESS' THEN now() ELSE confirmed_at END, \
                 cancelled_at = CASE WHEN $2 = 'CANCELLED' THEN now() END, \
                 cancel_reason = CASE WHEN $2 = 'CANCELLED' THEN 'DECIDED_OTHERWISE' END WHERE id = $1",
            )
            .bind(case)
            .bind(status)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        cases.push(case);
    }
    tx.commit().await.unwrap();
    // Told on the last day could not be stored as 0 before.
    let zero = "UPDATE exit_cases SET notice_given_days = 0, version = version + 1 WHERE id = $1";
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    assert!(
        sqlx::query(zero)
            .bind(cases[4])
            .execute(&mut *tx)
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();

    db::migrations::MIGRATOR.run(db.migrator()).await.unwrap();

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let mut seen = Vec::new();
    for case in &cases {
        let (given, version, events): (i32, i32, i64) = sqlx::query_as(
            "SELECT c.notice_given_days, c.version, (SELECT count(*) FROM exit_case_events e WHERE e.case_id = c.id \
               AND e.kind = 'CHANGED' AND e.actor_membership_id IS NULL) FROM exit_cases c WHERE c.id = $1",
        )
        .bind(case)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        seen.push((given, version, events));
    }
    assert_eq!(
        seen,
        vec![
            (9, 2, 1),  // DRAFT: corrected
            (0, 3, 1),  // IN_PROGRESS, told on the last day: corrected to 0
            (10, 2, 0), // CANCELLED: as it was closed
            (10, 3, 0), // COMPLETED: as it was closed
            (5, 1, 0),  // not the old count: untouched
        ]
    );
    let change: serde_json::Value = sqlx::query_scalar(
        "SELECT changes FROM exit_case_events WHERE case_id = $1 AND kind = 'CHANGED'",
    )
    .bind(cases[0])
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        change,
        serde_json::json!({"notice_given_days": {"from": 10, "to": 9}})
    );
    // 0 days is storable now; a negative count never is.
    sqlx::query(zero)
        .bind(cases[4])
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(
        sqlx::query(
            "UPDATE exit_cases SET notice_given_days = -1, version = version + 1 WHERE id = $1"
        )
        .bind(cases[4])
        .execute(&mut *tx)
        .await
        .is_err()
    );
    tx.rollback().await.unwrap();
    // The two tables are under forced RLS again.
    let forced: Vec<bool> = sqlx::query_scalar(
        "SELECT relrowsecurity AND relforcerowsecurity FROM pg_class \
         WHERE oid IN ('public.exit_cases'::regclass, 'public.exit_case_events'::regclass)",
    )
    .fetch_all(db.migrator())
    .await
    .unwrap();
    assert_eq!(forced, vec![true, true]);
    db.drop_database().await;
}

/// An employee with his own hire date and one contract (`contract_type` from `contract_from`, a
/// FIXED one to 2027-12-31) paying `basic` + `housing` + `other` halalas.
async fn employee_with(
    w: &World,
    code: &str,
    hire: NaiveDate,
    (contract_type, contract_from): (&str, NaiveDate),
    (basic, housing, other): (i64, i64, i64),
) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', $3, $4) RETURNING id",
    )
    .bind(t)
    .bind(code)
    .bind(hire)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, weekly_hours, \
         basic_salary, housing_allowance, other_allowances) VALUES ($1, $2, $3, $4, \
         CASE WHEN $3 = 'FIXED' THEN DATE '2027-12-31' END, 40, $5, $6, $7)",
    )
    .bind(t)
    .bind(id)
    .bind(contract_type)
    .bind(contract_from)
    .bind(basic)
    .bind(housing)
    .bind(other)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

/// Review of #917, B1: the contract that covers the last working day decides, for the case and for
/// the settlement. A fixed term to 2027-12-31 with an indefinite renewal from 2028-01-01 already
/// recorded, ended without a valid reason on 2026-12-10, is still a fixed term on that day: no
/// notice, and Art. 77(2) pays the rest of the term. 2026-12-11 … 2027-12-31 = 12 months and 21
/// days = 381 days × 9,000.00 / 30 = 114,300.00.
#[tokio::test]
async fn a_renewal_that_starts_later_does_not_decide_the_exit() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S301", "FIXED").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance, other_allowances) \
         VALUES ($1, $2, 'INDEFINITE', DATE '2028-01-01', 40, 600000, 200000, 100000)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(worker)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (case_id, draft) = confirmed_case(
        &w,
        &case_input(
            worker,
            ExitLegalReason::EmployerNoValidReason,
            ExitInitiatedBy::Employer,
            day(2026, 12, 10),
            day(2026, 12, 10),
        ),
    )
    .await;
    // The case: a fixed term has no notice.
    let case = eos::exit_cases::get(&w.eos, &hr, case_id).await.unwrap();
    assert_eq!(case.notice_required_days, 0);
    // The settlement: the same contract.
    let exit = draft.exit.unwrap();
    assert_eq!((exit.notice_owed_by, exit.notice_required_days), (None, 0));
    assert_eq!(exit.wage_base.halalas(), WAGE);
    assert_eq!(draft.notice_pay.halalas(), 0);
    assert!(line(&draft, "NOTICE_PAY").is_none());
    assert_eq!(draft.compensation.halalas(), 11_430_000);
    let compensation = line(&draft, "ART_77_COMPENSATION").unwrap();
    assert_eq!(
        (compensation.quantity, compensation.rate.as_deref()),
        (Some(381), Some("REMAINING_TERM"))
    );
    assert!(net_adds_up(&w, draft.id).await);
}

/// B1, the other side: no contract covers the last working day (the only one starts later). The
/// wage of that day is 0 with the NO_CONTRACT warning, as before; the type follows the same rule:
/// nothing is read from the later contract, the exit is read as indefinite (60 days of notice owed
/// by the employer), and no exit money follows from a wage of 0.
#[tokio::test]
async fn no_contract_on_the_last_day_reads_as_indefinite_and_pays_no_exit_money() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee_with(
        &w,
        "S302",
        date(2020, 1, 1),
        ("FIXED", date(2027, 1, 1)),
        (600_000, 200_000, 100_000),
    )
    .await;
    let (case_id, draft) = confirmed_case(
        &w,
        &case_input(
            worker,
            ExitLegalReason::EmployerNoValidReason,
            ExitInitiatedBy::Employer,
            day(2026, 12, 10),
            day(2026, 12, 10),
        ),
    )
    .await;
    let case = eos::exit_cases::get(&w.eos, &hr, case_id).await.unwrap();
    assert_eq!(case.notice_required_days, 60);
    assert!(case.warnings.iter().any(|w| w == "NO_CONTRACT"));
    let exit = draft.exit.unwrap();
    assert_eq!(
        (
            exit.notice_owed_by,
            exit.notice_required_days,
            exit.notice_shortfall_days
        ),
        (Some(ExitNoticeSide::Employer), 60, 60)
    );
    assert_eq!(exit.wage_base.halalas(), 0);
    assert!(warned(&draft, "NO_CONTRACT"));
    assert_eq!(
        (draft.notice_pay.halalas(), draft.compensation.halalas()),
        (0, 0)
    );
    assert!(line(&draft, "ART_77_COMPENSATION").is_none());
    assert!(net_adds_up(&w, draft.id).await);
}

/// Review of #917, B2: the last working day and the reason of a settlement that belongs to an exit
/// case change on the case. The employer gives notice on 2026-12-10 for 2026-12-19: 9 days given
/// (the day of the notice is not counted), 51 of the 60 missing, 51 × 9,000.00 / 30 = 15,300.00.
/// Other terms on the settlement alone are refused (they would keep this notice pay on another
/// exit); a recalculation without terms, or with the same terms, stays; the case moves both.
#[tokio::test]
async fn the_terms_of_a_settlement_with_a_case_change_on_the_case() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S303", "INDEFINITE").await;
    let (case_id, draft) = confirmed_case(
        &w,
        &case_input(
            worker,
            ExitLegalReason::EmployerWithNotice,
            ExitInitiatedBy::Employer,
            day(2026, 12, 10),
            day(2026, 12, 19),
        ),
    )
    .await;
    let exit = draft.exit.unwrap();
    assert_eq!(
        (
            exit.notice_required_days,
            exit.notice_given_days,
            exit.notice_shortfall_days
        ),
        (60, 9, 51)
    );
    assert_eq!(draft.notice_pay.halalas(), 1_530_000);

    let error = settlements::recalculate(
        &w.eos,
        &hr,
        &meta(),
        draft.id,
        &RecalculateInput {
            termination_type: None,
            last_working_day: Some(day(2027, 2, 28)),
        },
    )
    .await
    .unwrap_err();
    refused(
        &error,
        ErrorCode::Conflict,
        "last_working_day",
        "TERMS_FROM_EXIT_CASE",
    );
    let error = settlements::recalculate(
        &w.eos,
        &hr,
        &meta(),
        draft.id,
        &RecalculateInput {
            termination_type: Some(TerminationType::Resignation),
            last_working_day: None,
        },
    )
    .await
    .unwrap_err();
    refused(
        &error,
        ErrorCode::Conflict,
        "termination_type",
        "TERMS_FROM_EXIT_CASE",
    );
    // Nothing moved.
    let stored = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(
        (
            stored.termination_type,
            stored.last_working_day,
            stored.notice_pay.halalas()
        ),
        (draft.termination_type, day(2026, 12, 19), 1_530_000)
    );
    // No terms, or the terms it has: a plain recalculation.
    for same in [
        RecalculateInput::default(),
        RecalculateInput {
            termination_type: Some(draft.termination_type),
            last_working_day: Some(day(2026, 12, 19)),
        },
    ] {
        let again = settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &same)
            .await
            .unwrap();
        assert_eq!(again.notice_pay.halalas(), 1_530_000);
        assert_eq!(again.net_amount, draft.net_amount);
    }
    // The case moves its settlement (R13): 2026-12-10 … 2027-02-28 is 80 days of notice, more than
    // the 60 required, so no notice pay is left.
    eos::exit_cases::update(
        &w.eos,
        &hr,
        &meta(),
        case_id,
        &ExitCasePatch {
            version: 2,
            last_working_day: Some(day(2027, 2, 28)),
            ..ExitCasePatch::default()
        },
    )
    .await
    .unwrap();
    let moved = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(moved.last_working_day, day(2027, 2, 28));
    let exit = moved.exit.unwrap();
    assert_eq!(
        (exit.notice_given_days, exit.notice_shortfall_days),
        (80, 0)
    );
    assert_eq!(moved.notice_pay.halalas(), 0);
    assert!(line(&moved, "NOTICE_PAY").is_none());
    assert!(net_adds_up(&w, draft.id).await);

    // A settlement without a case keeps its own terms.
    let other = employee(&w, "S304", "INDEFINITE").await;
    let plain = settlements::create(
        &w.eos,
        &hr,
        &meta(),
        &SettlementInput {
            employee_id: other,
            termination_type: TerminationType::ContractEnd,
            last_working_day: day(2026, 12, 10),
            note: None,
        },
    )
    .await
    .unwrap();
    let changed = settlements::recalculate(
        &w.eos,
        &hr,
        &meta(),
        plain.id,
        &RecalculateInput {
            termination_type: Some(TerminationType::Resignation),
            last_working_day: Some(day(2026, 12, 9)),
        },
    )
    .await
    .unwrap();
    assert_eq!(changed.termination_type, TerminationType::Resignation);
}

async fn raise_other_allowance(w: &World, employee: Uuid, by: i64) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows = sqlx::query(
        "UPDATE contracts SET other_allowances = other_allowances + $2 WHERE employee_id = $1",
    )
    .bind(employee)
    .bind(by)
    .execute(&mut *tx)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(rows, 1);
    tx.commit().await.unwrap();
}

/// Review of #917, B3: what HR confirmed holds for the amounts HR saw, also while sending. A worker
/// on 9,000.00 resigns on 2026-12-01 for 2026-12-11: 10 of 30 days kept, 20 owed = 20 × 9,000.00 /
/// 30 = 6,000.00, confirmed by HR. Then an allowance rises by 300.00: the wage is 9,300.00 and the
/// debt 20 × 9,300.00 / 30 = 6,200.00. Sending is refused and stores nothing; HR recalculates,
/// sees 6,200.00 not deducted, confirms it, and then it is sent with the deduction.
#[tokio::test]
async fn a_confirmation_that_no_longer_holds_stops_the_sending() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S305", "INDEFINITE").await;
    let mut resign = case_input(
        worker,
        ExitLegalReason::Resignation,
        ExitInitiatedBy::Employee,
        day(2026, 12, 1),
        day(2026, 12, 11),
    );
    resign.resignation_submitted_on = Some(day(2026, 12, 1));
    let (_, draft) = confirmed_case(&w, &resign).await;
    let confirmed = settlements::resolve_exit_lines_of(
        &w.eos,
        &hr,
        &meta(),
        draft.id,
        &said(true, false, None),
    )
    .await
    .unwrap();
    assert_eq!(confirmed.notice_owed.halalas(), 600_000);

    raise_other_allowance(&w, worker, 30_000).await;
    let error = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::Conflict,
        "exit_lines",
        "CONFIRMATION_OUTDATED",
    );
    // Not sent, and the row is as it was (a refusal stores nothing).
    let stored = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(stored.status, SettlementStatus::Draft);
    assert_eq!(stored.notice_owed.halalas(), 600_000);
    assert_eq!(stored.net_amount, confirmed.net_amount);
    // Asking again changes nothing.
    let error = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap_err();
    assert_eq!(codes(&error), one("exit_lines", "CONFIRMATION_OUTDATED"));

    // HR recalculates and sees the amounts of today: 6,200.00 owed, not deducted.
    let fresh = settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &Default::default())
        .await
        .unwrap();
    assert_eq!(
        fresh.exit.unwrap().notice_owed_calculated.halalas(),
        620_000
    );
    assert_eq!(fresh.notice_owed.halalas(), 0);
    assert!(!fresh.notice_owed_confirmed);
    assert!(warned(&fresh, "NOTICE_OWED_NOT_DEDUCTED"));
    // HR confirms the new amount; now it is sent, with the deduction.
    let again = settlements::resolve_exit_lines_of(
        &w.eos,
        &hr,
        &meta(),
        draft.id,
        &said(true, false, None),
    )
    .await
    .unwrap();
    assert_eq!(again.notice_owed.halalas(), 620_000);
    assert_eq!(
        again.net_amount.halalas(),
        fresh.net_amount.halalas() - 620_000
    );
    let sent = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert_eq!(sent.status, SettlementStatus::PendingApproval);
    assert_eq!(sent.notice_owed.halalas(), 620_000);
    assert_eq!(sent.net_amount, again.net_amount);
    assert!(net_adds_up(&w, draft.id).await);
}

/// B3 for the other confirmation: notice pay and compensation confirmed together, then the wage
/// moves. Told on the last day: 60 × 9,000.00 / 30 = 18,000.00, after the rise 60 × 9,300.00 / 30 =
/// 18,600.00. Sending is refused until HR confirms the new amounts.
#[tokio::test]
async fn a_confirmation_of_both_lines_does_not_outlive_its_amounts() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S306", "INDEFINITE").await;
    let (_, draft) = confirmed_case(
        &w,
        &case_input(
            worker,
            ExitLegalReason::EmployerNoValidReason,
            ExitInitiatedBy::Employer,
            day(2026, 12, 10),
            day(2026, 12, 10),
        ),
    )
    .await;
    assert_eq!(draft.notice_pay.halalas(), 1_800_000);
    let both = said(false, true, None);
    let confirmed = settlements::resolve_exit_lines_of(&w.eos, &hr, &meta(), draft.id, &both)
        .await
        .unwrap();
    assert!(confirmed.notice_and_compensation_confirmed);
    raise_other_allowance(&w, worker, 30_000).await;
    let error = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::Conflict,
        "exit_lines",
        "CONFIRMATION_OUTDATED",
    );
    let again = settlements::resolve_exit_lines_of(&w.eos, &hr, &meta(), draft.id, &both)
        .await
        .unwrap();
    assert_eq!(again.notice_pay.halalas(), 1_860_000);
    assert!(again.notice_and_compensation_confirmed);
    let sent = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert_eq!(sent.status, SettlementStatus::PendingApproval);
    assert_eq!(sent.notice_pay.halalas(), 1_860_000);
}

async fn settle(w: &World, employee_id: Uuid, termination_type: TerminationType) -> Settlement {
    settlements::create(
        &w.eos,
        &caller(&w.hr),
        &meta(),
        &SettlementInput {
            employee_id,
            termination_type,
            last_working_day: day(2026, 12, 10),
            note: None,
        },
    )
    .await
    .unwrap()
}

async fn annual_balance(w: &World, employee: Uuid, adjustment_x100: i64, used_x100: i64) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    sqlx::query(
        "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, adjustment_x100, used_x100) \
         VALUES ($1, $2, 'annual', $3, $4)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(adjustment_x100)
    .bind(used_x100)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// The leave encashment is paid on the exact days and rounded once, on the money (T-0152 S2), from
/// the real balances of four synthetic people on 2026-12-10, and the liability report pays the
/// same halalas. One unit below is 1/36500 of a day (a day of service at 21 days a year earns 2,100).
///
/// - TC-PR-03, hired 2026-09-26, wage 6,000.00, ended in probation after 75 days: 75 × 21 / 365 =
///   4.31507 days (157,500 units); shown 4.31; 6,000.00 / 30 × 4.31507 = 863.01 (4.31 would pay
///   862.00).
/// - Adjustment and taken days, hired 2026-03-01, wage 9,000.00: 284 days × 2,100 = 596,400 units;
///   + 2.50 days adjusted − 7.00 days taken = − 4.50 × 36,500 = − 164,250; 432,150 units = 11.8397
///   days, shown 11.83 (16.33 − 4.50); 900,000 × 432,150 / (36,500 × 30) = 355,191.78 → 3,551.92
///   (11.83 would pay 3,549.00).
/// - A carry-over cap, hired 2020-01-01, wage 9,000.00: the service year that ended on 2026-01-01
///   left the cap of 30 days; since then 343 days at 30 a year = 343 × 3,000 = 1,029,000 units;
///   30 × 36,500 + 1,029,000 = 2,124,000 units = 58.1918 days, shown 58.19;
///   900,000 × 2,124,000 / 1,095,000 = 1,745,753.42 → 17,457.53 (58.19 would pay 17,457.00).
/// - A negative balance, hired 2026-03-01 with 35.00 days taken: 16.33 − 35.00 is below 0 and pays 0.
#[tokio::test]
async fn leave_is_paid_on_the_exact_days_and_the_liability_report_agrees() {
    let w = world().await;
    let probation = employee_with(
        &w,
        "S401",
        date(2026, 9, 26),
        ("INDEFINITE", date(2026, 9, 26)),
        (600_000, 0, 0),
    )
    .await;
    let nine = (600_000, 200_000, 100_000);
    let adjusted = employee_with(
        &w,
        "S402",
        date(2026, 3, 1),
        ("INDEFINITE", date(2026, 3, 1)),
        nine,
    )
    .await;
    annual_balance(&w, adjusted, 250, 700).await;
    let capped = employee(&w, "S403", "INDEFINITE").await;
    let negative = employee_with(
        &w,
        "S404",
        date(2026, 3, 1),
        ("INDEFINITE", date(2026, 3, 1)),
        nine,
    )
    .await;
    annual_balance(&w, negative, 0, 3_500).await;

    // The liability report first (it reads employed people; a settlement changes nothing of that).
    let as_of = date(2026, 12, 10);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let roster = people::reporting::roster(
        &mut tx,
        &people::insights::EmployeeScope::All,
        &people::reporting::RosterFilter {
            from: as_of,
            to: as_of,
            legal_entity_id: None,
            org_unit_id: None,
        },
    )
    .await
    .unwrap();
    let report = eos::reporting::liabilities(&mut tx, &roster, as_of)
        .await
        .unwrap();
    let mut days = Vec::new();
    for id in [probation, adjusted, capped, negative] {
        days.push(
            leave::payroll::annual_days(&mut tx, id, as_of)
                .await
                .unwrap()
                .unwrap(),
        );
    }
    tx.commit().await.unwrap();
    let exact: Vec<i64> = days.iter().map(|d| d.exact).collect();
    assert_eq!(exact, [157_500, 432_150, 2_124_000, 596_400 - 3_500 * 365]);
    let shown: Vec<i64> = days.iter().map(|d| d.x100).collect();
    assert_eq!(shown, [431, 1_183, 5_819, 1_633 - 3_500]);

    let expected = [
        (probation, TerminationType::Probation, 431, 86_301),
        (adjusted, TerminationType::ContractEnd, 1_183, 355_192),
        (capped, TerminationType::ContractEnd, 5_819, 1_745_753),
        (negative, TerminationType::ContractEnd, 0, 0),
    ];
    for (employee_id, termination, days_x100, encashment) in expected {
        let settlement = settle(&w, employee_id, termination).await;
        assert_eq!(settlement.leave_days_x100, days_x100);
        assert_eq!(settlement.leave_encashment.halalas(), encashment);
        let leave = line(&settlement, "LEAVE_ENCASHMENT");
        assert_eq!(
            leave.map(|l| (l.amount, l.quantity)),
            (encashment > 0).then_some((encashment, Some(days_x100)))
        );
        let liability = report
            .items
            .iter()
            .find(|item| item.employee_id == employee_id)
            .unwrap();
        assert_eq!(liability.leave_days_x100, days_x100);
        assert_eq!(liability.leave_encashment, encashment);
        // A recalculation pays the same.
        let again = settlements::recalculate(
            &w.eos,
            &caller(&w.hr),
            &meta(),
            settlement.id,
            &Default::default(),
        )
        .await
        .unwrap();
        assert_eq!(again.leave_encashment.halalas(), encashment);
        if termination == TerminationType::Probation {
            // TC-PR-03 as a whole: no award in probation, 863.01.
            assert_eq!(again.award_amount.halalas(), 0);
            assert_eq!(again.net_amount.halalas(), 86_301);
        }
    }
}

/// Migration 0118, part (4): the resignation requests of 0115 follow the same rule. Only a request
/// still PENDING that holds exactly the old count moves, with the shortfall that follows from it,
/// and the two facts of its open approval request move with it; a decided request and its approval
/// request keep what was decided on. Leaving today (0 days given) is storable afterwards.
#[tokio::test]
async fn the_migration_moves_open_resignation_requests_and_their_approval_facts() {
    let db = TestDb::create_empty().await;
    db::migrations::MIGRATOR
        .run_to(117, db.migrator())
        .await
        .unwrap();
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة تجريبية', 'Synthetic Co') \
         RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let request_type: Uuid = sqlx::query_scalar(
        "INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
         VALUES ($1, 'synthetic_resignation', 'نوع', 'type') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // (code, requested on, last day, required, given, shortfall as stored before, decided?)
    let rows = [
        // 2026-12-11 … 2026-12-31 was 21 days and 9 short: now 20 and 10.
        ("N1", "2026-12-11", "2026-12-31", 30, 21, 9, false),
        // Exactly on time before (30 of 30): now 29 and one day short.
        ("N2", "2026-12-02", "2026-12-31", 30, 30, 0, false),
        // Leaving the same day was 1 day and 29 short: now 0 and 30.
        ("N3", "2026-12-11", "2026-12-11", 30, 1, 29, false),
        // A fixed term owes no notice: the days move, the shortfall stays 0.
        ("N4", "2026-12-11", "2026-12-31", 0, 21, 0, false),
        // Decided: as it was decided.
        ("N5", "2026-12-11", "2026-12-31", 30, 21, 9, true),
        // Not the old count (a hand-made row): not guessed at.
        ("N6", "2026-12-11", "2026-12-31", 30, 5, 25, false),
    ];
    let mut ids = Vec::new();
    for (code, requested, last, required, given, shortfall, decided) in rows {
        let employee: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let approval: Uuid = sqlx::query_scalar(
            "INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, facts, \
             chain_id, chain_version, steps, current_step, assignee_role_code) \
             VALUES ($1, $2, $3, $4, jsonb_build_object('last_working_day', $5::text, 'notice_required_days', $6::int, \
               'notice_given_days', $7::int, 'notice_shortfall_days', $8::int), gen_random_uuid(), 1, \
               '[{\"synthetic\": true}]', 1, 'owner') RETURNING id",
        )
        .bind(t)
        .bind(request_type)
        .bind(owner.membership_id)
        .bind(employee)
        .bind(last)
        .bind(required)
        .bind(given)
        .bind(shortfall)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let request: Uuid = sqlx::query_scalar(
            "INSERT INTO resignation_requests (tenant_id, employee_id, requested_on, last_working_day, reason_code, \
             notice_required_days, notice_given_days, notice_shortfall_days) \
             VALUES ($1, $2, $3::date, $4::date, 'PERSONAL', $5, $6, $7) RETURNING id",
        )
        .bind(t)
        .bind(employee)
        .bind(requested)
        .bind(last)
        .bind(required)
        .bind(given)
        .bind(shortfall)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query("UPDATE resignation_requests SET approval_request_id = $2 WHERE id = $1")
            .bind(request)
            .bind(approval)
            .execute(&mut *tx)
            .await
            .unwrap();
        if decided {
            sqlx::query(
                "UPDATE approval_requests SET status = 'REJECTED', current_step = NULL, assignee_role_code = NULL, \
                 decided_at = now() WHERE id = $1",
            )
            .bind(approval)
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::query(
                "UPDATE resignation_requests SET status = 'REJECTED', decided_at = now() WHERE id = $1",
            )
            .bind(request)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        ids.push((employee, request));
    }
    tx.commit().await.unwrap();
    // Leaving today could not be stored as 0 days before (N5's employee has no waiting request).
    let today = "INSERT INTO resignation_requests (tenant_id, employee_id, requested_on, last_working_day, \
         reason_code, notice_required_days, notice_given_days, notice_shortfall_days) \
         VALUES ($1, $2, DATE '2026-12-11', DATE '2026-12-11', 'PERSONAL', 30, $3, 30)";
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    assert!(
        sqlx::query(today)
            .bind(t)
            .bind(ids[4].0)
            .bind(0)
            .execute(&mut *tx)
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();

    db::migrations::MIGRATOR.run(db.migrator()).await.unwrap();

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let mut seen = Vec::new();
    for (_, request) in &ids {
        let row: (i32, i32, i32, i64, i64, serde_json::Value) = sqlx::query_as(
            "SELECT r.notice_required_days, r.notice_given_days, r.notice_shortfall_days, \
               (a.facts ->> 'notice_given_days')::bigint, (a.facts ->> 'notice_shortfall_days')::bigint, a.steps \
             FROM resignation_requests r JOIN approval_requests a ON a.id = r.approval_request_id WHERE r.id = $1",
        )
        .bind(request)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        // The chain already chosen is not touched.
        assert_eq!(row.5, serde_json::json!([{"synthetic": true}]));
        seen.push((row.0, row.1, row.2, row.3, row.4));
    }
    assert_eq!(
        seen,
        vec![
            (30, 20, 10, 20, 10), // PENDING: moved, facts with it
            (30, 29, 1, 29, 1),   // PENDING, was exactly on time: one day short now
            (30, 0, 30, 0, 30),   // PENDING, leaving the same day: 0 given
            (0, 20, 0, 20, 0),    // PENDING, fixed term: no shortfall either way
            (30, 21, 9, 21, 9),   // REJECTED: as it was decided, its facts too
            (30, 5, 25, 5, 25),   // not the old count: untouched
        ]
    );
    // The other facts of a moved approval request are still there.
    let facts: serde_json::Value = sqlx::query_scalar(
        "SELECT a.facts FROM resignation_requests r JOIN approval_requests a ON a.id = r.approval_request_id \
         WHERE r.id = $1",
    )
    .bind(ids[0].1)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        facts,
        serde_json::json!({"last_working_day": "2026-12-31", "notice_required_days": 30,
            "notice_given_days": 20, "notice_shortfall_days": 10})
    );
    // 0 days is storable now; a negative count never is.
    sqlx::query(today)
        .bind(t)
        .bind(ids[4].0)
        .bind(0)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    assert!(
        sqlx::query(today)
            .bind(t)
            .bind(ids[4].0)
            .bind(-1)
            .execute(&mut *tx)
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();
    // Both tables are under forced RLS again.
    let forced: Vec<bool> = sqlx::query_scalar(
        "SELECT relrowsecurity AND relforcerowsecurity FROM pg_class \
         WHERE oid IN ('public.resignation_requests'::regclass, 'public.approval_requests'::regclass)",
    )
    .fetch_all(db.migrator())
    .await
    .unwrap();
    assert_eq!(forced, vec![true, true]);
    db.drop_database().await;
}

async fn listed(w: &World, filter: &SettlementFilter) -> (Vec<Uuid>, i64) {
    let all = kernel::PageRequest::new(None, None).unwrap();
    let page = settlement_list::list(&w.eos, &caller(&w.hr), filter, &all)
        .await
        .unwrap();
    (page.items.iter().map(|s| s.id).collect(), page.total)
}

/// T-0290 S-D: search, filters, order and paging of the list, and the rights of its file. Today is 2026-12-11.
#[tokio::test]
async fn the_list_is_searched_filtered_ordered_and_taken_out_with_its_own_right() {
    let w = world().await;
    let hr = caller(&w.hr);
    let mut made = Vec::new();
    // The due days are 7 days later (Art. 88): the 8th has passed, the 12th and the 27th have not.
    for (code, last, confirm) in [
        ("L1", day(2026, 12, 1), true),
        ("L2", day(2026, 12, 20), true),
        ("L3", day(2026, 12, 5), false),
    ] {
        let worker = employee(&w, code, "INDEFINITE").await;
        let (_, draft) = confirmed_case(
            &w,
            &case_input(
                worker,
                ExitLegalReason::EmployerWithNotice,
                ExitInitiatedBy::Employer,
                day(2026, 10, 1),
                last,
            ),
        )
        .await;
        if confirm {
            confirm_row(&w, draft.id).await;
        }
        made.push(draft);
    }
    let [late, paid, draft] = [&made[0], &made[1], &made[2]];
    settlement_payments::record(
        &w.eos,
        &hr,
        &meta(),
        paid.id,
        &transfer(Uuid::now_v7(), "TRF-LIST"),
    )
    .await
    .unwrap();
    // L1 works in a unit below another one; L3 has another nationality.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let mut units: Vec<Uuid> = Vec::new();
    for _ in 0..2 {
        let id = sqlx::query_scalar(
            "INSERT INTO org_units (tenant_id, name_ar, name_en, parent_id) VALUES ($1, 'وحدة', 'Synthetic unit', $2) \
             RETURNING id",
        )
        .bind(t)
        .bind(units.last().copied())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        units.push(id);
    }
    sqlx::query("UPDATE employees SET org_unit_id = $2 WHERE id = $1")
        .bind(late.employee_id)
        .bind(units[1])
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET nationality = 'EGY', first_name_en = 'Zed_x' WHERE id = $1")
        .bind(draft.employee_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let none = SettlementFilter::default();
    assert_eq!(
        listed(&w, &none).await,
        (vec![draft.id, paid.id, late.id], 3),
        "newest first"
    );
    let text = |q: &str| SettlementFilter {
        q: Some(q.to_owned()),
        ..none.clone()
    };
    for (filter, expected) in [
        (text("l2"), vec![paid.id]),
        // Its own wildcards are letters: `_` finds only the name that has one.
        (text("_"), vec![draft.id]),
        (text("nobody"), vec![]),
        (
            SettlementFilter {
                status: vec![SettlementStatus::Draft, SettlementStatus::Cancelled],
                ..none.clone()
            },
            vec![draft.id],
        ),
        (
            SettlementFilter {
                paid: Some(true),
                ..none.clone()
            },
            vec![paid.id],
        ),
        (
            SettlementFilter {
                paid: Some(false),
                ..none.clone()
            },
            vec![draft.id, late.id],
        ),
        (
            SettlementFilter {
                overdue: Some(true),
                ..none.clone()
            },
            vec![late.id],
        ),
        (
            SettlementFilter {
                overdue: Some(false),
                ..none.clone()
            },
            vec![draft.id, paid.id],
        ),
        (
            SettlementFilter {
                org_unit_id: Some(units[0]),
                ..none.clone()
            },
            vec![late.id],
        ),
        (
            SettlementFilter {
                legal_entity_id: Some(w.entity),
                nationality: Some("EGY".to_owned()),
                ..none.clone()
            },
            vec![draft.id],
        ),
        (
            SettlementFilter {
                last_day_from: Some(day(2026, 12, 5)),
                last_day_to: Some(day(2026, 12, 19)),
                ..none.clone()
            },
            vec![draft.id],
        ),
    ] {
        let count = i64::try_from(expected.len()).unwrap();
        assert_eq!(listed(&w, &filter).await, (expected, count), "{filter:?}");
    }

    // Every order, one settlement a page; the total stays.
    // Equal nets stand by id, up and down.
    let by_net = |sign: i64| -> Vec<Uuid> {
        let mut all: Vec<&Settlement> = made.iter().collect();
        all.sort_by_key(|s| (sign * s.net_amount.halalas(), s.id));
        all.into_iter().map(|s| s.id).collect()
    };
    for (sort, up) in [
        (SettlementSort::Created, vec![late.id, paid.id, draft.id]),
        (
            SettlementSort::LastWorkingDay,
            vec![late.id, draft.id, paid.id],
        ),
        (SettlementSort::NetAmount, by_net(1)),
        (SettlementSort::Employee, vec![late.id, paid.id, draft.id]),
    ] {
        let down: Vec<Uuid> = match sort {
            SettlementSort::NetAmount => by_net(-1),
            _ => up.iter().rev().copied().collect(),
        };
        for (order, expected) in [(SettlementOrder::Asc, up), (SettlementOrder::Desc, down)] {
            let filter = SettlementFilter {
                sort,
                order,
                ..none.clone()
            };
            let (mut seen, mut cursor) = (Vec::new(), None);
            loop {
                let one = kernel::PageRequest::new(Some(1), cursor).unwrap();
                let page = settlement_list::list(&w.eos, &hr, &filter, &one)
                    .await
                    .unwrap();
                assert_eq!(page.total, 3);
                seen.extend(page.items.iter().map(|s| s.id));
                cursor = page.page.next_cursor().map(str::to_owned);
                if cursor.is_none() {
                    break;
                }
            }
            assert_eq!(seen, expected, "{sort:?} {order:?}");
        }
    }

    let bad = SettlementFilter {
        last_day_from: Some(day(2026, 12, 2)),
        last_day_to: Some(day(2026, 12, 1)),
        ..none.clone()
    };
    let error = settlement_list::export_rows(&w.eos, &hr, &bad)
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "last_day_to",
        "BEFORE_FROM",
    );
    let error = settlement_list::parse_statuses(Some("DRAFT,NEVER")).unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "status",
        "INVALID_VALUE",
    );

    // The file has the rows of the list. An officer reads the list and may not take it out; another company has nothing.
    let rows = settlement_list::export_rows(&w.eos, &hr, &none)
        .await
        .unwrap();
    assert_eq!(
        rows.iter().map(|s| s.id).collect::<Vec<_>>(),
        [draft.id, paid.id, late.id]
    );
    let overdue: Vec<bool> = rows
        .iter()
        .map(|s| settlement_list::is_overdue(s, NaiveDate::from_ymd_opt(2026, 12, 11).unwrap()))
        .collect();
    assert_eq!(overdue, [false, false, true]);
    let denied = settlement_list::export_rows(&w.eos, &caller(&w.officer), &none)
        .await
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
    let theirs = settlement_list::export_rows(&w.eos, &caller(&w.stranger), &none)
        .await
        .unwrap();
    assert!(theirs.is_empty());
    w.db.drop_database().await;
}

/// T-0290: the settlement says who it is for, who recorded and took back its payment, and how it may be paid.
#[tokio::test]
async fn a_settlement_names_its_people_and_the_ways_it_may_be_paid() {
    let w = world().await;
    let hr = caller(&w.hr);
    let clerk = employee(&w, "HR1", "INDEFINITE").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
        .bind(clerk)
        .bind(w.hr.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (_, draft) = confirmed_settlement(&w, "N1").await;
    assert_eq!(draft.employee.as_ref().unwrap().employee_code, "N1");
    assert_eq!(draft.payment_methods, [PayoutMethod::BankTransfer]);

    let pay = transfer(Uuid::now_v7(), "TRF-NAMES");
    let paid = settlement_payments::record(&w.eos, &hr, &meta(), draft.id, &pay)
        .await
        .unwrap();
    let payment = paid.payment.unwrap();
    assert_eq!(payment.recorded_by.as_ref().unwrap().id, clerk);
    // The owner has no employee record: no name, only his membership.
    let back = reversal(payment.id, Uuid::now_v7(), "synthetic wrong date");
    let undone = settlement_payments::reverse(&w.eos, &caller(&w.owner), &meta(), draft.id, &back)
        .await
        .unwrap();
    let kept = &undone.payment_reversals[0];
    assert_eq!(kept.reversed_by, None);
    assert_eq!(kept.reversed_by_membership_id, w.owner.membership_id);
    assert_eq!(kept.payment.recorded_by.as_ref().unwrap().id, clerk);

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES \
         ($1, 'payroll.cash_exemption_reference', 'string', '\"SYN-1\"'::jsonb), \
         ($1, 'payroll.cash_exemption_date', 'string', '\"2026-01-01\"'::jsonb)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let now = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(
        now.payment_methods,
        [PayoutMethod::BankTransfer, PayoutMethod::Cash]
    );
    w.db.drop_database().await;
}
