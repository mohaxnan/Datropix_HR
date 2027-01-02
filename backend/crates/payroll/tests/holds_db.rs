//! T-0244 slice 7 against a real PostgreSQL: who a calculated run leaves out is stored with a typed reason and counted
//! in the summary; a court hold keeps back only what the document orders (a share or an amount), within the half of
//! the wage due, pays the rest, and gives the kept part back as a correction the next run pays when it is released
//! (never lost, never twice); another company's employee or hold is never found. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, TenantContext};
use loans::loans::PayoutMethod;
use payroll::Payroll;
use payroll::deduction_limit::CourtDecisionInput;
use payroll::exclusions::{self, PayrollExclusionReason};
use payroll::holds::{
    self, SalaryHoldDebtKind, SalaryHoldInput, SalaryHoldReasonCode, SalaryHoldReleaseInput,
    SalaryHoldReleaseMode,
};
use payroll::payments::{self, SalaryPaymentInput, SalaryPaymentTarget};
use payroll::runs::{PayrollRunInput, RunStatus};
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
    hr: Principal,
    owner: Principal,
    entity: Uuid,
    /// PAID (a contract); with `strays` also NO_CONTRACT (none ever) and ENDED (his contract ended in 2025: that one
    /// stops the sending, T-0229).
    paid: Uuid,
    no_contract: Uuid,
    ended: Uuid,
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

async fn employee(
    tx: &mut db::TenantTx,
    tenant: Uuid,
    entity: Uuid,
    code: &str,
    contract: Option<(&str, Option<&str>)>,
) -> Uuid {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $3) RETURNING id",
    )
    .bind(tenant)
    .bind(code)
    .bind(entity)
    .fetch_one(&mut **tx)
    .await
    .unwrap();
    if let Some((start, end)) = contract {
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, weekly_hours, \
             basic_salary) VALUES ($1, $2, $3, $4::date, $5::date, 48, 600000)",
        )
        .bind(tenant)
        .bind(id)
        .bind(if end.is_some() { "FIXED" } else { "INDEFINITE" })
        .bind(start)
        .bind(end)
        .execute(&mut **tx)
        .await
        .unwrap();
    }
    id
}

/// 11 February 2027: October 2026 to January 2027 are over, and nobody has a punch.
async fn world(strays: bool) -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let role = async |role| member_with_role(db.migrator(), db.app_user(), tenant, role).await;
    let owner = role(DefaultRole::Owner).await;
    let hr = role(DefaultRole::HrAdmin).await;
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
    let paid = employee(&mut tx, t, entity, "E1", Some(("2020-01-01", None))).await;
    let (mut no_contract, mut ended) = (Uuid::nil(), Uuid::nil());
    if strays {
        no_contract = employee(&mut tx, t, entity, "E2", None).await;
        let last = Some(("2020-01-01", Some("2025-12-31")));
        ended = employee(&mut tx, t, entity, "E3", last).await;
    }
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2027, 2, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    World {
        db,
        tenant,
        module,
        hr,
        owner,
        entity,
        paid,
        no_contract,
        ended,
    }
}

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

async fn draft(w: &World, month: &str) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.into(),
    };
    create_run(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
        .id
}

async fn calculate(w: &World, run: Uuid) {
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

async fn send(w: &World, run: Uuid) {
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

/// Approved as the decision job does it, then locked.
async fn approve_and_lock(w: &World, run: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let locked = payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
}

/// A quarter of the wage due a month.
fn court_order(month: &str) -> SalaryHoldInput {
    SalaryHoldInput {
        from_month: month.into(),
        reason_code: SalaryHoldReasonCode::CourtOrder,
        document_reference: "SYN-COURT-1".into(),
        debt_kind: SalaryHoldDebtKind::Nafaqa,
        share_bp: Some(2_500),
        month_amount: None,
        reason: "Synthetic court order reason".into(),
    }
}

/// His payslip in `run`: net, what the hold kept back, the CORRECTION_ADDED amount, the warnings.
struct Slip {
    net: i64,
    held: i64,
    corrected: i64,
    warnings: Vec<String>,
}

async fn slip(w: &World, run: Uuid) -> Slip {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (net, lines, warnings): (i64, serde_json::Value, Vec<String>) = sqlx::query_as(
        "SELECT net_amount, lines, warnings FROM payroll_payslips WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(run)
    .bind(w.paid)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    let sum = |code: &str| -> i64 {
        lines
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["code"] == code)
            .map(|l| l["amount"].as_i64().unwrap())
            .sum()
    };
    Slip {
        net,
        held: sum("SALARY_HELD"),
        corrected: sum("CORRECTION_ADDED"),
        warnings,
    }
}

async fn hold_of(w: &World, input: &SalaryHoldInput) -> holds::SalaryHold {
    holds::hold(&w.module, &caller(&w.hr), &meta(), w.paid, input)
        .await
        .unwrap()
}

/// A plain release: the hold stops, what it kept stays kept.
fn release_input() -> SalaryHoldReleaseInput {
    SalaryHoldReleaseInput {
        reason: "Synthetic release reason".into(),
        give_back: false,
        cancel_reference: None,
    }
}

/// The court order was cancelled: what the locked months kept is given back.
fn cancelled() -> SalaryHoldReleaseInput {
    SalaryHoldReleaseInput {
        give_back: true,
        cancel_reference: Some("SYN-COURT-CANCEL-1".into()),
        ..release_input()
    }
}

/// (reason, employees) of every group, and the total.
async fn left_out(w: &World, run: Uuid) -> (Vec<(PayrollExclusionReason, Vec<Uuid>)>, i64) {
    let read = exclusions::of_run(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    let groups = read
        .groups
        .iter()
        .map(|group| {
            assert_eq!(group.count, i64::try_from(group.people.len()).unwrap());
            let people = group
                .people
                .iter()
                .map(|p| p.employee.employee_id)
                .collect();
            (group.reason, people)
        })
        .collect();
    (groups, read.total)
}

async fn summary_left_out(w: &World, run: Uuid) -> i64 {
    payroll::summary::summary(&w.module, &caller(&w.hr), run, &Default::default())
        .await
        .unwrap()
        .counts
        .left_out
}

fn error_code<T: std::fmt::Debug>(result: Result<T, AppError>) -> ErrorCode {
    result.unwrap_err().code
}

fn code_of<T: std::fmt::Debug>(result: Result<T, AppError>) -> (ErrorCode, String) {
    let error = result.unwrap_err();
    let details: Vec<String> = error
        .details
        .iter()
        .map(|d| format!("{} {}", d.field, d.code))
        .collect();
    (error.code, details.join(", "))
}

#[tokio::test]
async fn the_calculation_stores_who_is_left_out_with_a_typed_reason_and_the_summary_counts_them() {
    let w = world(true).await;
    let run = draft(&w, "2026-10").await;
    // Not calculated yet: nothing to read.
    let result = exclusions::of_run(&w.module, &caller(&w.hr), run).await;
    assert_eq!(
        code_of(result),
        (ErrorCode::Conflict, "status NOT_CALCULATED".into())
    );
    calculate(&w, run).await;
    let (groups, total) = left_out(&w, run).await;
    assert_eq!(
        groups,
        [
            (PayrollExclusionReason::NoContract, vec![w.no_contract]),
            (PayrollExclusionReason::ContractEnded, vec![w.ended]),
        ]
    );
    assert_eq!(total, 2);
    assert_eq!(summary_left_out(&w, run).await, 2);
    // A new calculation writes them again, once.
    calculate(&w, run).await;
    assert_eq!(left_out(&w, run).await.1, 2);
    assert_eq!(summary_left_out(&w, run).await, 2);
}

#[tokio::test]
async fn a_hold_keeps_back_only_its_share_pays_the_rest_and_gives_it_back_when_the_order_is_cancelled()
 {
    let w = world(false).await;
    // Without a hold first: what he is paid.
    let october = draft(&w, "2026-10").await;
    calculate(&w, october).await;
    let free = slip(&w, october).await;
    assert_eq!(free.held, 0);
    let payslip = payroll::payslips::get(&w.module, &caller(&w.hr), october, w.paid)
        .await
        .unwrap();
    assert_eq!(payslip.held_amount, None);
    assert!(free.net > 150_000);

    let hold = hold_of(&w, &court_order("2026-10")).await;
    assert_eq!(hold.from_month, "2026-10");
    assert_eq!((hold.share_bp, hold.month_amount), (Some(2_500), None));
    assert!(hold.released_at.is_none());
    // One open hold per employee; another ground than a court order cannot even be sent (enum).
    let again = holds::hold(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        &court_order("2026-11"),
    )
    .await;
    assert_eq!(
        code_of(again),
        (ErrorCode::Conflict, "employee_id ALREADY_HELD".into())
    );

    // A quarter of the wage due (6 000.00) is kept back; the rest is paid and he is not left out.
    let run = payroll::runs::get(&w.module, &caller(&w.hr), october)
        .await
        .unwrap();
    assert!(run.needs_recalculation);
    calculate(&w, october).await;
    let held = slip(&w, october).await;
    assert_eq!(held.held, 150_000);
    assert_eq!(held.net, free.net - 150_000);
    assert!(!held.warnings.iter().any(|code| code == holds::LIMITED));
    assert_eq!(left_out(&w, october).await.1, 0);
    assert_eq!(summary_left_out(&w, october).await, 0);
    send(&w, october).await;
    // Sent and not locked: the release waits for the lock.
    let early = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &cancelled(),
    )
    .await;
    assert_eq!(
        code_of(early),
        (ErrorCode::Conflict, "status HELD_RUN_SENT".into())
    );
    approve_and_lock(&w, october).await;

    // Locked: the rest is due and paid as any salary.
    let page = payments::list(&w.module, &caller(&w.hr), october)
        .await
        .unwrap();
    let row = page
        .items
        .iter()
        .find(|item| item.employee.employee_id == w.paid)
        .unwrap();
    assert_eq!(row.amount, Money::from_halalas(held.net));
    let pay = SalaryPaymentInput {
        payslips: vec![SalaryPaymentTarget {
            payslip_id: row.payslip_id,
            expected_version: row.version,
        }],
        paid_on: CivilDate::from_ymd(2027, 2, 1).unwrap(),
        method: PayoutMethod::BankTransfer,
        reference: Some("TRX-001".into()),
        method_reason: None,
        note: None,
        idempotency_key: Uuid::now_v7(),
    };
    payments::record(&w.module, &caller(&w.hr), &meta(), october, &pay)
        .await
        .unwrap();

    // Released while November is open: October's kept part becomes a correction November pays.
    let november = draft(&w, "2026-11").await;
    calculate(&w, november).await;
    let november_held = slip(&w, november).await;
    assert_eq!(november_held.held, 150_000);
    let released = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &cancelled(),
    )
    .await
    .unwrap();
    assert!(released.hold.released_at.is_some());
    assert_eq!(
        released.hold.cancel_reference.as_deref(),
        Some("SYN-COURT-CANCEL-1")
    );
    let months = |list: &[holds::SalaryHoldMonth]| {
        list.iter()
            .map(|m| (m.month.clone(), m.amount.halalas()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        months(&released.given_back),
        [("2026-10".to_owned(), 150_000)]
    );
    assert_eq!(
        months(&released.recalculate),
        [("2026-11".to_owned(), 150_000)]
    );
    calculate(&w, november).await;
    let after = slip(&w, november).await;
    assert_eq!(after.held, 0);
    assert_eq!(after.corrected, 150_000);
    assert_eq!(after.net, november_held.net + 150_000 + 150_000);
    // Paid once: calculated again, November still pays it once.
    calculate(&w, november).await;
    assert_eq!(slip(&w, november).await.corrected, 150_000);
    // Released once.
    let twice = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &release_input(),
    )
    .await;
    assert_eq!(
        code_of(twice),
        (ErrorCode::Conflict, "status ALREADY_RELEASED".into())
    );
    // The audit rows name no reason text and no reference.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT concat(before_data, after_data) FROM audit_events \
         WHERE action IN ('payroll.salary.hold', 'payroll.salary.release')",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|row| !row.contains("Synthetic") && !row.contains("SYN-COURT"))
    );
}

#[tokio::test]
async fn a_plain_release_only_stops_the_hold_and_what_it_kept_stays_kept() {
    let w = world(false).await;
    let hold = hold_of(&w, &court_order("2026-10")).await;
    let october = draft(&w, "2026-10").await;
    calculate(&w, october).await;
    assert_eq!(slip(&w, october).await.held, 150_000);
    send(&w, october).await;
    // A reference without give_back, or give_back without one, is refused.
    let mut stray = release_input();
    stray.cancel_reference = Some("SYN-COURT-CANCEL-1".into());
    let result = holds::release(&w.module, &caller(&w.hr), &meta(), w.paid, hold.id, &stray).await;
    assert_eq!(
        code_of(result),
        (
            ErrorCode::ValidationFailed,
            "cancel_reference NOT_ALLOWED".into()
        )
    );
    let mut bare = cancelled();
    bare.cancel_reference = None;
    let result = holds::release(&w.module, &caller(&w.hr), &meta(), w.paid, hold.id, &bare).await;
    assert_eq!(
        code_of(result),
        (
            ErrorCode::ValidationFailed,
            "cancel_reference REQUIRED".into()
        )
    );
    // October was sent and approved: a plain release does not wait for its lock, and October keeps its hold (q779-B1:
    // the lock calculates it again and must find the same pay).
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(october)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let released = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &release_input(),
    )
    .await
    .unwrap();
    assert!(released.given_back.is_empty());
    assert!(released.recalculate.is_empty());
    assert!(released.hold.cancel_reference.is_none());
    assert_eq!(released.hold.to_month.as_deref(), Some("2026-10"));
    approve_and_lock(&w, october).await;
    assert_eq!(slip(&w, october).await.held, 150_000);
    // November holds nothing, and nothing of October comes back.
    let november = draft(&w, "2026-11").await;
    calculate(&w, november).await;
    let after = slip(&w, november).await;
    assert_eq!((after.held, after.corrected), (0, 0));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let corrections: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM payroll_payslip_corrections WHERE employee_id = $1",
    )
    .bind(w.paid)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(corrections, 0);
}

#[tokio::test]
async fn an_amount_stays_within_the_half_and_only_a_court_decision_lets_a_hold_take_the_whole_net()
{
    let w = world(false).await;
    // 4 000.00 a month is more than the half of 6 000.00 leaves after social insurance: only what fits is kept.
    let mut order = court_order("2026-10");
    order.share_bp = None;
    order.month_amount = Some(Money::from_halalas(400_000));
    let hold = hold_of(&w, &order).await;
    assert_eq!(hold.month_amount, Some(Money::from_halalas(400_000)));
    let october = draft(&w, "2026-10").await;
    calculate(&w, october).await;
    let limited = slip(&w, october).await;
    assert!(limited.held > 0 && limited.held <= 300_000);
    assert!(limited.net > 0);
    assert!(limited.warnings.iter().any(|code| code == holds::LIMITED));
    assert_eq!(left_out(&w, october).await.1, 0);
    // The month check finds nothing over the half: the run can be sent.
    send(&w, october).await;
    approve_and_lock(&w, october).await;
    let released = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &cancelled(),
    )
    .await
    .unwrap();
    assert_eq!(released.given_back[0].amount.halalas(), limited.held);
}

#[tokio::test]
async fn the_debt_kind_caps_the_hold_at_half_for_maintenance_and_a_third_for_any_other_debt() {
    let w = world(false).await;
    // Half of the wage due for a debt that is not maintenance: only a third of 6 000.00 is kept.
    let mut order = court_order("2026-10");
    order.debt_kind = SalaryHoldDebtKind::Other;
    order.share_bp = Some(5_000);
    let hold = hold_of(&w, &order).await;
    assert_eq!(hold.debt_kind, SalaryHoldDebtKind::Other);
    let october = draft(&w, "2026-10").await;
    calculate(&w, october).await;
    let third = slip(&w, october).await;
    assert_eq!(third.held, 200_000);
    assert!(third.warnings.iter().any(|code| code == holds::LIMITED));
    holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &release_input(),
    )
    .await
    .unwrap();
    // The same order for maintenance takes more than the third: up to what Art. 93 leaves after social insurance.
    order.debt_kind = SalaryHoldDebtKind::Nafaqa;
    let hold = hold_of(&w, &order).await;
    assert_eq!(hold.debt_kind, SalaryHoldDebtKind::Nafaqa);
    calculate(&w, october).await;
    let half = slip(&w, october).await;
    assert!(half.held > 200_000 && half.held <= 300_000);
    assert_eq!(half.net, third.net + 200_000 - half.held);
}

#[tokio::test]
async fn only_a_court_decision_lets_a_hold_take_the_whole_net_and_then_he_is_left_out() {
    let w = world(false).await;
    // A court decision that allows all of the wage, a deduction typed in the run, and a maintenance hold of the whole
    // wage due: the hold takes what is left (within its half), nothing is left to pay, and the run lists him as held.
    let decision = CourtDecisionInput {
        reference: "SYN-JUDGMENT-1".into(),
        decided_on: CivilDate::from_ymd(2026, 9, 1).unwrap(),
        month_amount: None,
        share_bp: Some(10_000),
    };
    payroll::deduction_limit::create_court_decision(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        &decision,
    )
    .await
    .unwrap();
    let mut whole = court_order("2026-10");
    whole.share_bp = Some(10_000);
    let hold = hold_of(&w, &whole).await;
    let october = draft(&w, "2026-10").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, amount) \
         VALUES ($1, $2, $3, 'DEDUCTION', 'OTHER_DEDUCTION', 300000)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(october)
    .bind(w.paid)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    calculate(&w, october).await;
    let all = slip(&w, october).await;
    assert_eq!(all.net, 0);
    assert!(all.held > 0 && all.held <= 300_000);
    let (groups, total) = left_out(&w, october).await;
    assert_eq!(groups, [(PayrollExclusionReason::SalaryHeld, vec![w.paid])]);
    assert_eq!(total, 1);
    let read = exclusions::of_run(&w.module, &caller(&w.hr), october)
        .await
        .unwrap();
    assert_eq!(read.groups[0].people[0].hold_id, Some(hold.id));
    // u811-17: what the hold kept this run, on the exclusions row and on his payslip.
    let kept = Some(Money::from_halalas(all.held));
    assert_eq!(read.groups[0].people[0].held_amount, kept);
    let payslip = payroll::payslips::get(&w.module, &caller(&w.hr), october, w.paid)
        .await
        .unwrap();
    assert_eq!(payslip.held_amount, kept);
    // One of the two, and within range.
    let mut neither = court_order("2026-12");
    neither.share_bp = None;
    let other = holds::hold(&w.module, &caller(&w.hr), &meta(), w.paid, &neither).await;
    assert_eq!(
        code_of(other),
        (
            ErrorCode::ValidationFailed,
            "month_amount ONE_OF_TWO".into()
        )
    );
    let mut too_much = court_order("2026-12");
    too_much.share_bp = Some(10_001);
    let other = holds::hold(&w.module, &caller(&w.hr), &meta(), w.paid, &too_much).await;
    assert_eq!(
        code_of(other),
        (ErrorCode::ValidationFailed, "share_bp OUT_OF_RANGE".into())
    );
}

#[tokio::test]
async fn a_hold_released_before_the_calculation_brings_him_back_and_refusals_hold() {
    let w = world(false).await;
    // The court document is required; the month must be a month.
    let mut input = court_order("2026-10");
    input.document_reference = "  ".into();
    let result = holds::hold(&w.module, &caller(&w.hr), &meta(), w.paid, &input).await;
    assert_eq!(
        code_of(result),
        (
            ErrorCode::ValidationFailed,
            "document_reference REQUIRED".into()
        )
    );
    let result = holds::hold(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        &court_order("2026-13"),
    )
    .await;
    assert_eq!(
        code_of(result),
        (
            ErrorCode::ValidationFailed,
            "from_month INVALID_FORMAT".into()
        )
    );

    let october = draft(&w, "2026-10").await;
    calculate(&w, october).await;
    let hold = holds::hold(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        &court_order("2026-10"),
    )
    .await
    .unwrap();
    // The calculated run is marked for a new calculation; calculated again, it keeps a quarter back.
    let run = payroll::runs::get(&w.module, &caller(&w.hr), october)
        .await
        .unwrap();
    assert!(run.needs_recalculation);
    calculate(&w, october).await;
    assert_eq!(slip(&w, october).await.held, 150_000);
    let released = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &release_input(),
    )
    .await
    .unwrap();
    assert!(released.given_back.is_empty());
    assert_eq!(released.recalculate.len(), 1);
    calculate(&w, october).await;
    assert_eq!(slip(&w, october).await.held, 0);
    let (groups, total) = left_out(&w, october).await;
    assert!(groups.is_empty());
    assert_eq!(total, 0);

    // A month whose run was sent cannot be held any more.
    send(&w, october).await;
    let result = holds::hold(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        &court_order("2026-10"),
    )
    .await;
    assert_eq!(
        code_of(result),
        (ErrorCode::Conflict, "from_month MONTH_SENT".into())
    );
    let list = holds::list(&w.module, &caller(&w.hr), w.paid)
        .await
        .unwrap();
    assert_eq!(list.items.len(), 1);
}

#[tokio::test]
async fn another_company_never_finds_the_employee_the_hold_or_the_run() {
    let w = world(false).await;
    let hold = holds::hold(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        &court_order("2026-10"),
    )
    .await
    .unwrap();
    let october = draft(&w, "2026-10").await;
    calculate(&w, october).await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let result = holds::hold(
        &w.module,
        &caller(&stranger),
        &meta(),
        w.paid,
        &court_order("2026-10"),
    )
    .await;
    assert_eq!(error_code(result), ErrorCode::NotFound);
    let result = holds::release(
        &w.module,
        &caller(&stranger),
        &meta(),
        w.paid,
        hold.id,
        &release_input(),
    )
    .await;
    assert_eq!(error_code(result), ErrorCode::NotFound);
    let result = holds::list(&w.module, &caller(&stranger), w.paid).await;
    assert_eq!(error_code(result), ErrorCode::NotFound);
    for mode in [SalaryHoldReleaseMode::Stop, SalaryHoldReleaseMode::GiveBack] {
        let result =
            holds::release_preview(&w.module, &caller(&stranger), w.paid, hold.id, mode).await;
        assert_eq!(error_code(result), ErrorCode::NotFound);
    }
    let result = exclusions::of_run(&w.module, &caller(&stranger), october).await;
    assert_eq!(error_code(result), ErrorCode::NotFound);
    // Nothing changed at home.
    let list = holds::list(&w.module, &caller(&w.hr), w.paid)
        .await
        .unwrap();
    assert!(list.items[0].released_at.is_none());
}

#[tokio::test]
async fn a_locked_month_that_a_court_hold_kept_part_of_is_not_reopened() {
    let w = world(false).await;
    hold_of(&w, &court_order("2026-10")).await;
    let october = draft(&w, "2026-10").await;
    calculate(&w, october).await;
    assert_eq!(slip(&w, october).await.held, 150_000);
    send(&w, october).await;
    approve_and_lock(&w, october).await;
    let input = payroll::reopen::PayrollRunReopenInput {
        reason: "Synthetic reopen reason".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    let result =
        payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), october, &input).await;
    assert_eq!(
        code_of(result),
        (ErrorCode::Conflict, "run RUN_SETTLED_DEDUCTIONS".into())
    );
    let run = payroll::runs::get(&w.module, &caller(&w.hr), october)
        .await
        .unwrap();
    assert_eq!(run.status, RunStatus::Locked);
}

fn months(list: &[holds::SalaryHoldMonth]) -> Vec<(String, i64)> {
    list.iter()
        .map(|m| (m.month.clone(), m.amount.halalas()))
        .collect()
}

async fn needs_recalculation(w: &World, run: Uuid) -> bool {
    payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap()
        .needs_recalculation
}

async fn corrections_of_paid(w: &World) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM payroll_payslip_corrections WHERE employee_id = $1",
    )
    .bind(w.paid)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    count
}

/// u811-16: October locked with a quarter kept back, November calculated and open.
async fn locked_october_open_november(w: &World) -> (holds::SalaryHold, Uuid, Uuid) {
    let hold = hold_of(w, &court_order("2026-10")).await;
    let october = draft(w, "2026-10").await;
    calculate(w, october).await;
    send(w, october).await;
    approve_and_lock(w, october).await;
    let november = draft(w, "2026-11").await;
    calculate(w, november).await;
    assert_eq!(slip(w, november).await.held, 150_000);
    assert!(!needs_recalculation(w, november).await);
    (hold, october, november)
}

#[tokio::test]
async fn the_stop_preview_names_the_months_that_keep_the_hold_and_the_release_does_the_same() {
    let w = world(false).await;
    let (hold, _, november) = locked_october_open_november(&w).await;
    let preview = holds::release_preview(
        &w.module,
        &caller(&w.hr),
        w.paid,
        hold.id,
        SalaryHoldReleaseMode::Stop,
    )
    .await
    .unwrap();
    assert_eq!(preview.hold_id, hold.id);
    assert_eq!(preview.mode, SalaryHoldReleaseMode::Stop);
    // The last sent month of his legal entity keeps the hold; from the next one nothing is kept.
    assert_eq!(preview.to_month.as_deref(), Some("2026-10"));
    assert_eq!(preview.stops_from, "2026-11");
    assert_eq!(months(&preview.kept), [("2026-10".to_owned(), 150_000)]);
    assert_eq!(
        months(&preview.recalculate),
        [("2026-11".to_owned(), 150_000)]
    );
    assert!(preview.given_back.is_empty());
    assert_eq!(preview.given_back_total, Money::from_halalas(0));
    assert!(preview.paid_in.is_none());
    assert!(preview.blocked_by.is_none());
    // Read only: November is not marked, the hold is still open.
    assert!(!needs_recalculation(&w, november).await);
    let list = holds::list(&w.module, &caller(&w.hr), w.paid)
        .await
        .unwrap();
    assert!(list.items[0].released_at.is_none());

    let released = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &release_input(),
    )
    .await
    .unwrap();
    assert_eq!(released.hold.to_month, preview.to_month);
    assert_eq!(released.recalculate, preview.recalculate);
    assert_eq!(released.given_back, preview.given_back);
    // An ended hold has nothing to preview.
    let result = holds::release_preview(
        &w.module,
        &caller(&w.hr),
        w.paid,
        hold.id,
        SalaryHoldReleaseMode::Stop,
    )
    .await;
    assert_eq!(
        code_of(result),
        (ErrorCode::Conflict, "status ALREADY_RELEASED".into())
    );
}

#[tokio::test]
async fn the_give_back_preview_names_the_total_and_its_months_and_the_release_does_the_same() {
    let w = world(false).await;
    let hold = hold_of(&w, &court_order("2026-10")).await;
    let october = draft(&w, "2026-10").await;
    calculate(&w, october).await;
    send(&w, october).await;
    // Sent and not locked: the release would be refused, and the preview says which month blocks it.
    let preview = holds::release_preview(
        &w.module,
        &caller(&w.hr),
        w.paid,
        hold.id,
        SalaryHoldReleaseMode::GiveBack,
    )
    .await
    .unwrap();
    let blocked = preview.blocked_by.unwrap();
    assert_eq!(
        (blocked.run_id, blocked.month.as_str()),
        (october, "2026-10")
    );
    assert!(preview.given_back.is_empty());
    approve_and_lock(&w, october).await;
    let november = draft(&w, "2026-11").await;
    calculate(&w, november).await;

    let preview = holds::release_preview(
        &w.module,
        &caller(&w.hr),
        w.paid,
        hold.id,
        SalaryHoldReleaseMode::GiveBack,
    )
    .await
    .unwrap();
    assert_eq!(preview.mode, SalaryHoldReleaseMode::GiveBack);
    assert!(preview.to_month.is_none());
    assert_eq!(preview.stops_from, "2026-10");
    assert!(preview.blocked_by.is_none());
    assert!(preview.kept.is_empty());
    assert_eq!(
        months(&preview.given_back),
        [("2026-10".to_owned(), 150_000)]
    );
    assert_eq!(preview.given_back_total, Money::from_halalas(150_000));
    let paid_in = preview.paid_in.clone().unwrap();
    assert_eq!(
        (paid_in.run_id, paid_in.month.as_str()),
        (november, "2026-11")
    );
    assert_eq!(
        months(&preview.recalculate),
        [("2026-11".to_owned(), 150_000)]
    );
    // Read only: no correction, November not marked.
    assert_eq!(corrections_of_paid(&w).await, 0);
    assert!(!needs_recalculation(&w, november).await);

    let released = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &cancelled(),
    )
    .await
    .unwrap();
    assert_eq!(released.given_back, preview.given_back);
    assert_eq!(released.recalculate, preview.recalculate);
    calculate(&w, november).await;
    assert_eq!(
        slip(&w, november).await.corrected,
        preview.given_back_total.halalas()
    );
}

async fn audit_rows(w: &World) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    count
}

/// q827-6: STOP keeps a month that was sent and is not locked yet (it is up to `to_month`); neither preview writes an
/// audit row.
#[tokio::test]
async fn a_stop_keeps_a_sent_month_that_is_not_locked_and_the_preview_writes_no_audit_row() {
    let w = world(false).await;
    let hold = hold_of(&w, &court_order("2026-10")).await;
    let october = draft(&w, "2026-10").await;
    calculate(&w, october).await;
    send(&w, october).await;
    let audited = audit_rows(&w).await;
    let hr = caller(&w.hr);
    let stop = holds::release_preview(&w.module, &hr, w.paid, hold.id, SalaryHoldReleaseMode::Stop)
        .await
        .unwrap();
    assert_eq!(stop.to_month.as_deref(), Some("2026-10"));
    assert_eq!(stop.stops_from, "2026-11");
    assert_eq!(months(&stop.kept), [("2026-10".to_owned(), 150_000)]);
    assert!(stop.recalculate.is_empty());
    assert!(stop.given_back.is_empty());
    assert!(stop.blocked_by.is_none());
    let give_back = holds::release_preview(
        &w.module,
        &hr,
        w.paid,
        hold.id,
        SalaryHoldReleaseMode::GiveBack,
    )
    .await
    .unwrap();
    let blocked = give_back.blocked_by.unwrap();
    assert_eq!(
        (blocked.run_id, blocked.month.as_str(), blocked.code),
        (
            october,
            "2026-10",
            holds::SalaryHoldReleaseBlockCode::HeldRunSent
        )
    );
    assert_eq!(audit_rows(&w).await, audited);

    let released = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &release_input(),
    )
    .await
    .unwrap();
    assert_eq!(released.hold.to_month, stop.to_month);
    assert!(released.recalculate.is_empty());
    assert!(!needs_recalculation(&w, october).await);
    // The release is audited once.
    assert_eq!(audit_rows(&w).await, audited + 1);
}

/// q827-2: a locked month whose payslip has the most corrections a payslip may have blocks the give-back; the preview
/// says so with the release's own code instead of a clean give-back.
#[tokio::test]
async fn the_give_back_preview_reports_a_payslip_with_too_many_corrections() {
    let w = world(false).await;
    let (hold, october, _) = locked_october_open_november(&w).await;
    // Correction number 100 of his October payslip, closed as a mistake: the standing lines are the payslip's.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_payslip_corrections (tenant_id, run_id, employee_id, seq, wrong_lines, right_lines, \
         by_hand, monthly_wage, net_difference, employer_difference, reason, created_by_membership_id) \
         SELECT tenant_id, run_id, employee_id, 100, lines, lines, '{}', NULL, 0, 0, 'Synthetic mistake correction', $3 \
         FROM payroll_payslips WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(october)
    .bind(w.paid)
    .bind(w.hr.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE payroll_payslip_corrections SET cancelled_at = now(), cancel_reason = 'MISTAKE' \
         WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(october)
    .bind(w.paid)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let preview = holds::release_preview(
        &w.module,
        &caller(&w.hr),
        w.paid,
        hold.id,
        SalaryHoldReleaseMode::GiveBack,
    )
    .await
    .unwrap();
    let blocked = preview.blocked_by.unwrap();
    assert_eq!(
        (
            blocked.run_id,
            blocked.month.as_str(),
            blocked.amount.halalas(),
            blocked.code
        ),
        (
            october,
            "2026-10",
            150_000,
            holds::SalaryHoldReleaseBlockCode::TooManyCorrections
        )
    );
    assert!(preview.given_back.is_empty());
    assert_eq!(preview.given_back_total, Money::from_halalas(0));
    assert!(preview.paid_in.is_none());
    let refused = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &cancelled(),
    )
    .await;
    assert_eq!(
        code_of(refused),
        (ErrorCode::Conflict, "status TOO_MANY_CORRECTIONS".into())
    );
    // STOP is not blocked by it.
    let stop = holds::release_preview(
        &w.module,
        &caller(&w.hr),
        w.paid,
        hold.id,
        SalaryHoldReleaseMode::Stop,
    )
    .await
    .unwrap();
    assert!(stop.blocked_by.is_none());
}

/// q827-5: `held_amount` stays what the run kept; `given_back` says when a give-back returned it.
#[tokio::test]
async fn the_exclusions_row_keeps_what_the_run_kept_and_says_when_it_was_given_back() {
    let w = world(false).await;
    let (hold, october, _) = locked_october_open_november(&w).await;
    // A SALARY_HELD row for the locked month (the calculation writes one only when the hold kept the whole net).
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_run_exclusions (tenant_id, run_id, employee_id, reason_code, hold_id) \
         VALUES ($1, $2, $3, 'SALARY_HELD', $4)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(october)
    .bind(w.paid)
    .bind(hold.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let person = |read: exclusions::PayrollRunExclusions| read.groups[0].people[0].clone();
    let before = person(
        exclusions::of_run(&w.module, &caller(&w.hr), october)
            .await
            .unwrap(),
    );
    assert_eq!(before.held_amount, Some(Money::from_halalas(150_000)));
    assert!(!before.given_back);

    holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &cancelled(),
    )
    .await
    .unwrap();
    let after = person(
        exclusions::of_run(&w.module, &caller(&w.hr), october)
            .await
            .unwrap(),
    );
    assert_eq!(after.held_amount, Some(Money::from_halalas(150_000)));
    assert!(after.given_back);
}

/// d779-10 (migration 0108): a plain release without `to_month` is refused by the database.
#[tokio::test]
async fn the_database_refuses_a_plain_release_without_its_last_month() {
    let w = world(false).await;
    let hold = hold_of(&w, &court_order("2026-10")).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let refused = sqlx::query(
        "UPDATE payroll_salary_holds SET released_at = now(), released_by_membership_id = $2, \
         release_reason = 'Synthetic release reason' WHERE id = $1",
    )
    .bind(hold.id)
    .bind(w.hr.membership_id)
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
