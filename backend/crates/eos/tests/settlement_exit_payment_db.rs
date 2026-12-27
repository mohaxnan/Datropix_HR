//! T-0152 slice S2 against a real database (migration 0118): the notice pay, the notice owed and
//! the Art. 77 compensation on the settlement of an exit case, and the one recorded payment of a
//! CONFIRMED settlement. The amounts of the test cases (TC-NT-*, TC-A77-*) are proven as pure
//! arithmetic in `eos::exit_lines`; here the same figures go through the case, the settlement row
//! and its guards. Synthetic people only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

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
use eos::settlement_payments::{self, SettlementPaymentInput};
use eos::settlements::{
    self, Settlement, SettlementExitLinesInput, SettlementInput, SettlementStatus,
};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, TenantContext};
use loans::loans::PayoutMethod;
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    loans::PERMISSIONS,
    custody::PERMISSIONS,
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
    }
}

/// The net of the row equals its parts (the CHECK of migration 0118, read back).
async fn net_adds_up(w: &World, id: Uuid) -> bool {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_scalar(
        "SELECT net_amount = award_amount + leave_encashment + notice_pay + compensation \
                             - loan_deduction - custody_deduction - notice_owed \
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
        day(2026, 12, 10),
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
    assert_eq!(draft.due_by, Some(day(2026, 12, 24)));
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
            last_working_day: Some(day(2026, 12, 15)),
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
    assert_eq!(moved.due_by, Some(day(2026, 12, 29)));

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
/// day: the notice pay (59 of 60 days by the case's count) and the Art. 77 compensation both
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
        (60, 59)
    );
    // 9,000.00 / 30 × 59 days.
    assert_eq!(draft.notice_pay.halalas(), 1_770_000);
    assert_eq!(exit.notice_owed_calculated.halalas(), 0);
    let pay = line(&draft, "NOTICE_PAY").expect("the notice pay line");
    assert_eq!(pay.kind, EosLineKind::Earning);
    assert_eq!(
        (pay.amount, pay.quantity, pay.wage_base),
        (1_770_000, Some(59), Some(WAGE))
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
        draft.award_amount.halalas() + draft.leave_encashment.halalas() + 1_770_000 + by_law.amount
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
    let page = settlements::list(
        &w.eos,
        &hr,
        settlements::SettlementFilter {
            employee_id: Some(worker),
            status: None,
        },
        &kernel::PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].payment, Some(payment.clone()));

    // R12: a paid settlement and its case are not cancelled.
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
    refused(
        &error,
        ErrorCode::Conflict,
        "settlement",
        "SETTLEMENT_CONFIRMED",
    );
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
    let payment = paid.payment.unwrap();
    assert_eq!(payment.method, PayoutMethod::Cash);
    assert_eq!(payment.reference, None);
    assert_eq!(payment.recorded_by_membership_id, w.owner.membership_id);
    // He reads his own settlement's payment state like any reader with the right.
    assert_eq!(payments_of(&w, his.id).await, 1);
}
