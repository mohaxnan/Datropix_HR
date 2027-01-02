//! A loan after approval (card T-0154, spec 13 §4.2, §5, §6): record the payment made OUTSIDE
//! the system (no money moves here), postpone installments, reschedule the free balance, record an
//! early payment (full or partial), cancel an approved loan before its payment.
//!
//! Every write runs in one tenant transaction with the loan row locked FOR UPDATE and its free
//! installments locked as well, so a concurrent payroll calculation, a second click or a retry
//! never double-pays, double-settles or moves a held installment. Postpone, reschedule and partial
//! settlement carry the `schedule_version` the caller saw (409 STALE otherwise). The non-cancelled
//! installments always sum to the principal. Reasons and notes stay under RLS (never logged, never
//! in a notification); the audit rows hold amounts, months and codes only.

use access::Caller;
use alerts::{NotificationKind, NotificationParams};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::consent;
use crate::loans::{
    CompletedVia, EarlySettlement, InstallmentStatus, LOAN_SETTLED, Loan, LoanInstallment,
    LoanStage, LoanStatus, PayoutMethod, complete_if_done, format_month, load, lock, parse_month,
    require_manage, require_repaying, settle_free_installments,
};
use crate::month_changes::{NewSkip, fill_for_reader, given_back, shift_with_payout, store_skip};
use crate::month_plan::{
    first_open_month, left_by_a_sent_run, month_closed, round_closed_months, takes_installments,
};
use crate::policy::{
    CheckOutcome, EligibilityCheck, EligibilityCode, PlannedInstallment, share_bp, with_balances,
};
use crate::repeat;
use crate::schedule::{Planned, add_months, month_start, months_between, plan, plan_by_amount};
use crate::types::LoanPayoutWay;
use crate::{
    LOAN_DISBURSE, LOAN_DISBURSED_EVENT, Loans, PayRun, PayrollMonths, conflict, field_error,
    invalid, notices, query_failed, require_on_employee,
};

pub const LOAN_DISBURSED: Action = Action::new("loans.loan.disburse");
pub const LOAN_DISBURSEMENT_CORRECTED: Action = Action::new("loans.loan.correct_disbursement");
pub const LOAN_POSTPONED: Action = Action::new("loans.loan.postpone");
pub const LOAN_RESCHEDULED: Action = Action::new("loans.loan.reschedule");
pub const LOAN_CANCELLED: Action = Action::new("loans.loan.cancel");

const MAX_REFERENCE: usize = 60;
const MAX_NOTE: usize = 300;
const REASON: std::ops::RangeInclusive<usize> = 10..=300;
/// Most installments one postpone moves.
pub(crate) const MAX_POSTPONE: usize = 12;
/// Rows a loan may ever have (migration 0036 CHECK on `seq`).
const MAX_SEQ: i32 = 2000;
/// Corrections one payout record may ever have (migration 0047 CHECK on `seq`).
const MAX_CORRECTIONS: usize = 100;

// --- inputs -------------------------------------------------------------------------------------

/// The payment made to the employee outside the system.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct DisburseInput {
    /// Not in the future, not before the approval date.
    pub paid_on: CivilDate,
    pub method: PayoutMethod,
    /// Up to 60 characters; required for a bank transfer.
    pub reference: Option<String>,
    /// Up to 300 characters.
    pub note: Option<String>,
}

/// The payout record as it should have been (the amount is the loan's and cannot be corrected).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CorrectDisbursementInput {
    /// Not in the future, not before the approval date.
    pub paid_on: CivilDate,
    pub method: PayoutMethod,
    /// Up to 60 characters; required for a bank transfer.
    pub reference: Option<String>,
    /// 10–300 characters; the employee sees it on his loan. Never logged.
    pub reason: String,
    /// How many `corrections` the caller saw, 0 when there were none (409 STALE otherwise).
    pub corrections_seen: i32,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PostponeInput {
    /// 1–12 free SCHEDULED installments.
    pub installment_seqs: Vec<i32>,
    /// 10–300 characters; stays under RLS, never logged.
    pub reason: String,
    /// The loan's `schedule_version` the caller saw (409 STALE otherwise; makes a retry safe).
    pub schedule_version: i32,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ReschedulePlanInput {
    pub from_month: String,
    pub installment_count: Option<i32>,
    pub monthly_amount: Option<Money>,
}

/// A new plan for the free balance: `installment_count` OR `monthly_amount`, from `from_month`.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RescheduleInput {
    /// `YYYY-MM`, not before the current month or a locked payroll month.
    pub from_month: String,
    pub installment_count: Option<i32>,
    pub monthly_amount: Option<Money>,
    /// 10–300 characters; stays under RLS, never logged.
    pub reason: String,
    pub schedule_version: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReschedulePreview {
    pub free_balance: Money,
    pub before: Vec<LoanInstallment>,
    pub after: Vec<PlannedInstallment>,
    pub checks: Vec<EligibilityCheck>,
    pub ok: bool,
    /// HR cannot save this plan: it takes more than before, above the limit, and the employee's consent is
    /// missing (409 `consent` CONSENT_REQUIRED, T-0228). He can ask for the plan himself. Null for a reader who is
    /// neither the employee nor holds `payroll.run.read` on him (T-0233c): it flips at a fixed share of the wage.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub consent_missing: Option<bool>,
}

/// A partial payment settles the LAST installments first or lowers every remaining one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettleEffect {
    FewerInstallments,
    SmallerInstallments,
}

impl SettleEffect {
    pub const fn db_value(self) -> &'static str {
        match self {
            SettleEffect::FewerInstallments => "FEWER_INSTALLMENTS",
            SettleEffect::SmallerInstallments => "SMALLER_INSTALLMENTS",
        }
    }

    /// `None` for FULL: everything open was paid.
    pub(crate) fn from_db(value: &str) -> Option<Self> {
        match value {
            "FEWER_INSTALLMENTS" => Some(SettleEffect::FewerInstallments),
            "SMALLER_INSTALLMENTS" => Some(SettleEffect::SmallerInstallments),
            _ => None,
        }
    }
}

/// An early payment made outside the system. Omit the whole body for today's behaviour (the
/// whole free balance, no payment record).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettleInput {
    /// Omit for the whole free balance; at least one installment.
    pub amount: Option<Money>,
    pub effect: Option<SettleEffect>,
    pub paid_on: CivilDate,
    pub method: PayoutMethod,
    pub reference: Option<String>,
    pub note: Option<String>,
    pub schedule_version: i32,
    /// The approved SETTLE request this payment answers.
    pub change_request_id: Option<Uuid>,
    /// A UUID made once per opened form and sent again with every retry: the payment is stored once, and a repeat by the same person
    /// answers with its `payment_id` and amount and the loan as it is now, also when `schedule_version` is another one. With other
    /// content or for another loan: 409 `idempotency_key` KEY_REUSED. Without it every call is a new payment.
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
}

/// Cancel an approved loan that was not paid out.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CancelLoanInput {
    /// 10–300 characters; stays under RLS, never logged.
    pub reason: String,
}

// --- small helpers ------------------------------------------------------------------------------

fn trimmed(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

pub(crate) fn check_reason(reason: &str) -> Result<String, AppError> {
    let reason = reason.trim();
    if REASON.contains(&reason.chars().count()) {
        Ok(reason.to_owned())
    } else {
        Err(invalid("reason", "LENGTH"))
    }
}

/// Payment fields (date, reference, note) of a disbursement or an early payment.
fn check_payment(
    paid_on: NaiveDate,
    method: PayoutMethod,
    reference: Option<&str>,
    note: Option<&str>,
    today: NaiveDate,
    not_before: Option<NaiveDate>,
) -> Result<(Option<String>, Option<String>), AppError> {
    let mut problems = Vec::new();
    if paid_on > today {
        problems.push(field_error("paid_on", "IN_THE_FUTURE"));
    } else if not_before.is_some_and(|first| paid_on < first) {
        problems.push(field_error("paid_on", "BEFORE_APPROVAL"));
    }
    let reference = trimmed(reference);
    match &reference {
        Some(r) if r.chars().count() > MAX_REFERENCE => {
            problems.push(field_error("reference", "TOO_LONG"));
        }
        None if method == PayoutMethod::BankTransfer => {
            problems.push(field_error("reference", "REQUIRED"));
        }
        _ => {}
    }
    let note = trimmed(note);
    if note.as_ref().is_some_and(|n| n.chars().count() > MAX_NOTE) {
        problems.push(field_error("note", "TOO_LONG"));
    }
    if problems.is_empty() {
        Ok((reference, note))
    } else {
        Err(AppError::validation(problems))
    }
}

pub(crate) fn check_version(loan: &Loan, seen: i32) -> Result<(), AppError> {
    if loan.schedule_version == seen {
        Ok(())
    } else {
        Err(conflict(
            "The loan's schedule changed meanwhile; reload it.",
            "schedule_version",
            "STALE",
        ))
    }
}

/// One row of `loan_events` (the timeline).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Event<'a> {
    pub kind: &'a str,
    pub month: Option<NaiveDate>,
    pub to_month: Option<NaiveDate>,
    pub amount: Option<i64>,
    /// AMOUNT_CHANGED only (0124).
    pub amount_before: Option<i64>,
    pub count: Option<i32>,
    pub reason: Option<&'a str>,
    pub change_request_id: Option<Uuid>,
    pub actor: Option<Uuid>,
    /// RESCHEDULED and SETTLED_EARLY (0142): what a month took before ([`Loan::monthly`]). What it takes after is read from the
    /// schedule as it is when the event is recorded.
    pub monthly_before: Option<i64>,
    /// PAYOUT_DUE_CHANGED only (0142): (before, after); they differ.
    pub due: (Option<NaiveDate>, Option<NaiveDate>),
    /// FORGIVEN only (0145): the key it was sent with.
    pub key: Option<&'a repeat::Keyed>,
}

pub(crate) async fn record_event(
    tx: &mut TenantTx,
    loan_id: Uuid,
    event: Event<'_>,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO loan_events (tenant_id, loan_id, kind, month, to_month, amount, count, reason, \
         change_request_id, actor_membership_id, amount_before, installment_before, installment_after, \
         due_before, due_after, idempotency_key, request_hash) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, CASE WHEN $12::bigint IS NOT NULL THEN \
           (SELECT amount FROM loan_installments WHERE tenant_id = $1 AND loan_id = $2 AND status = 'SCHEDULED' \
            GROUP BY amount ORDER BY count(*) DESC, amount DESC LIMIT 1) END, $13, $14, $15, \
           sha256(convert_to($16, 'UTF8')))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan_id)
    .bind(event.kind)
    .bind(event.month)
    .bind(event.to_month)
    .bind(event.amount)
    .bind(event.count)
    .bind(event.reason)
    .bind(event.change_request_id)
    .bind(event.actor)
    .bind(event.amount_before)
    .bind(event.monthly_before)
    .bind(event.due.0)
    .bind(event.due.1)
    .bind(event.key.map(|keyed| keyed.key))
    .bind(event.key.map(|keyed| keyed.content.as_str()))
    .execute(&mut **tx)
    .await
    .map_err(repeat::insert_failed("record loan event"))?;
    Ok(())
}

pub(crate) async fn bump_version(tx: &mut TenantTx, loan_id: Uuid) -> Result<i32, AppError> {
    sqlx::query_scalar(
        "UPDATE loans SET schedule_version = schedule_version + 1 WHERE tenant_id = $1 AND id = $2 \
         RETURNING schedule_version",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("bump schedule version"))
}

/// Locks the loan's SCHEDULED installments (a concurrent payroll hold waits for this transaction).
async fn lock_open_installments(tx: &mut TenantTx, loan_id: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "SELECT id FROM loan_installments WHERE tenant_id = $1 AND loan_id = $2 AND status = 'SCHEDULED' FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock installments"))?;
    Ok(())
}

/// The loan locked with its open installments, re-read after the locks.
pub(crate) async fn lock_with_schedule(tx: &mut TenantTx, id: Uuid) -> Result<Loan, AppError> {
    lock(tx, id).await?;
    lock_open_installments(tx, id).await?;
    load(tx, id).await?.ok_or_else(AppError::not_found)
}

/// The loan as the caller gets it back.
pub(crate) async fn answer(
    module: &Loans,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<Loan, AppError> {
    let mut loan = load(tx, id).await?.ok_or_else(AppError::internal)?;
    fill_for_reader(module, tx, caller, std::slice::from_mut(&mut loan)).await?;
    Ok(loan)
}

/// The free installments a new plan may replace, by month: without those a sent run left for later
/// ([`left_by_a_sent_run`], T-0116 l951-1).
fn free_for_a_plan<'a>(
    loan: &'a Loan,
    runs: &[PayRun],
) -> Result<Vec<(&'a LoanInstallment, NaiveDate)>, AppError> {
    let mut free = Vec::new();
    for row in loan.free() {
        let month = month_of(row)?;
        if !left_by_a_sent_run(runs, month) {
            free.push((row, month));
        }
    }
    Ok(free)
}

/// The first month with a free installment, or `other` when that is earlier: from there on the runs matter.
pub(crate) fn runs_from(loan: &Loan, other: NaiveDate) -> Result<NaiveDate, AppError> {
    let first = loan.free().first().map(|row| month_of(row)).transpose()?;
    Ok(first.map_or(other, |first| first.min(other)))
}

pub(crate) fn month_of(installment: &LoanInstallment) -> Result<NaiveDate, AppError> {
    parse_month(&installment.due_month).ok_or_else(AppError::internal)
}

pub(crate) async fn audit_change(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    action: Action,
    loan_id: Uuid,
    before: serde_json::Value,
    after: serde_json::Value,
) -> Result<(), AppError> {
    audit::record(
        tx,
        actor,
        meta,
        AuditEvent {
            action,
            entity_type: "loan",
            entity_id: Some(loan_id),
            before: Some(before),
            after: Some(after),
        },
    )
    .await
    .map(|_| ())
}

// --- disburse -----------------------------------------------------------------------------------

/// Records the payment of an approved loan (spec 13 §4.2). Needs `loans.loan.disburse` on the
/// employee, never on one's own loan. 409 NOT_APPROVED / ALREADY_DISBURSED / NO_PAYOUT_NEEDED / PAID_IN_RUN
/// (its way is the payroll run, [`crate::run_payout`]), and
/// `consent` CONSENT_REQUIRED ([`crate::consent`], T-0228).
/// When the first installment's month passed (or its run was sent, approved, locked or skipped), the schedule shifts by whole months
/// to the first open month of the payment and the employee is told (LOAN_SHIFTED). Audited; event
/// `loan.disbursed`; notice LOAN_DISBURSED.
pub async fn disburse(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &DisburseInput,
) -> Result<Loan, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_DISBURSE).await?;
    let loan = lock_with_schedule(&mut tx, id).await?;
    require_on_employee(&mut tx, caller, LOAN_DISBURSE, loan.employee_id).await?;
    crate::forbid_own_loan(&mut tx, caller, loan.employee_id).await?;
    match loan.stage {
        LoanStage::AwaitingPayout => {}
        LoanStage::Repaying | LoanStage::Repaid | LoanStage::Forgiven
            if loan.disbursement.is_some() =>
        {
            return Err(conflict(
                "The payment of this loan is already recorded.",
                "status",
                "ALREADY_DISBURSED",
            ));
        }
        LoanStage::Repaying | LoanStage::Repaid | LoanStage::Forgiven => {
            return Err(conflict(
                "This loan needs no payment record.",
                "status",
                "NO_PAYOUT_NEEDED",
            ));
        }
        _ => {
            return Err(conflict(
                "Only an approved loan can be paid out.",
                "status",
                "NOT_APPROVED",
            ));
        }
    }
    if loan.payout_way == LoanPayoutWay::InRun {
        return Err(conflict(
            "This loan is paid with the payroll run. Change its way first to pay it by hand.",
            "status",
            crate::run_payout::PAID_IN_RUN,
        ));
    }
    let paid_on = input.paid_on.as_naive();
    let (reference, note) = check_payment(
        paid_on,
        input.method,
        input.reference.as_deref(),
        input.note.as_deref(),
        module.today(),
        approved_on(module, &loan),
    )?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query(
        "UPDATE loans SET disbursed_on = $3, disbursement_method = $4, disbursement_ref = $5, disbursement_note = $6, \
         disbursed_by_membership_id = $7, disbursement_recorded_at = now() WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(id)
    .bind(paid_on)
    .bind(input.method.db_value())
    .bind(reference.as_deref())
    .bind(note.as_deref())
    .bind(caller.principal.membership_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("record loan payment"))?;
    let actor = Some(caller.principal.membership_id);
    record_event(
        &mut tx,
        id,
        Event {
            kind: "DISBURSED",
            month: Some(month_start(paid_on)),
            amount: Some(loan.principal.halalas()),
            actor,
            ..Event::default()
        },
    )
    .await?;
    let shifted = shift_after_payment(&mut tx, module, &loan, paid_on, actor).await?;
    // With the months he will really pay in (T-0228).
    consent::require(&mut tx, loan.employee_id, id, module.today()).await?;
    audit_change(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        LOAN_DISBURSED,
        id,
        json!({ "stage": loan.stage }),
        json!({
            "paid_on": input.paid_on, "method": input.method, "has_reference": reference.is_some(),
            "shifted_months": shifted,
        }),
    )
    .await?;
    notices::to_employee(
        &mut tx,
        NotificationKind::LoanDisbursed,
        id,
        loan.employee_id,
        NotificationParams::default(),
        None,
    )
    .await?;
    notices::publish(&mut tx, LOAN_DISBURSED_EVENT, id, loan.employee_id, None).await?;
    let after = answer(module, &mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(after)
}

/// The day the loan was approved, the first day it can have been paid out. Never after today (the
/// module clock and the database clock can differ in tests).
fn approved_on(module: &Loans, loan: &Loan) -> Option<NaiveDate> {
    loan.decided_at
        .map(|at| approvals::saudi_date(at.as_datetime()).min(module.today()))
}

/// Corrects the date, method or reference of a recorded payout (T-0196). Needs
/// `loans.loan.disburse` on the employee, never on one's own loan. 409 NOT_DISBURSED / STALE / PAID_IN_RUN, 400
/// as for the payout or NOTHING_CHANGED. The row in `loans` stays as it was first written; the
/// correction is a row of its own and is what every screen shows from now on. Neither the amount
/// nor the schedule changes, also when the corrected date is in another month. Audited (never the
/// reference or the reason); the employee is not notified.
pub async fn correct_disbursement(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CorrectDisbursementInput,
) -> Result<Loan, AppError> {
    let reason = check_reason(&input.reason)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_DISBURSE).await?;
    let loan = lock(&mut tx, id).await?;
    require_on_employee(&mut tx, caller, LOAN_DISBURSE, loan.employee_id).await?;
    crate::forbid_own_loan(&mut tx, caller, loan.employee_id).await?;
    let Some(before) = &loan.disbursement else {
        return Err(conflict(
            "This loan has no recorded payment to correct.",
            "status",
            "NOT_DISBURSED",
        ));
    };
    if loan.payout_way == LoanPayoutWay::InRun {
        return Err(conflict(
            "This loan was paid with the salary: take the payment of the salary back and record it again.",
            "status",
            crate::run_payout::PAID_IN_RUN,
        ));
    }
    let seen = before.corrections.len();
    if usize::try_from(input.corrections_seen) != Ok(seen) {
        return Err(conflict(
            "The payment record was corrected meanwhile; reload the loan.",
            "corrections_seen",
            "STALE",
        ));
    }
    if seen >= MAX_CORRECTIONS {
        return Err(conflict(
            "This payment record cannot be corrected any more.",
            "corrections_seen",
            "TOO_MANY",
        ));
    }
    let (reference, _) = check_payment(
        input.paid_on.as_naive(),
        input.method,
        input.reference.as_deref(),
        None,
        module.today(),
        approved_on(module, &loan),
    )?;
    let reference_changed = reference != before.reference;
    if input.paid_on == before.paid_on && input.method == before.method && !reference_changed {
        return Err(invalid("paid_on", "NOTHING_CHANGED"));
    }
    let seq = i32::try_from(seen + 1).map_err(|_| AppError::internal())?;
    sqlx::query(
        "INSERT INTO loan_disbursement_corrections (tenant_id, loan_id, seq, paid_on, method, reference, reason, \
         corrected_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(seq)
    .bind(input.paid_on.as_naive())
    .bind(input.method.db_value())
    .bind(reference.as_deref())
    .bind(&reason)
    .bind(caller.principal.membership_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("correct loan payment"))?;
    record_event(
        &mut tx,
        id,
        Event {
            kind: "DISBURSEMENT_CORRECTED",
            reason: Some(&reason),
            actor: Some(caller.principal.membership_id),
            ..Event::default()
        },
    )
    .await?;
    audit_change(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        LOAN_DISBURSEMENT_CORRECTED,
        id,
        json!({
            "paid_on": before.paid_on, "method": before.method,
            "has_reference": before.reference.is_some(),
        }),
        json!({
            "paid_on": input.paid_on, "method": input.method, "has_reference": reference.is_some(),
            "reference_changed": reference_changed, "correction": seq,
        }),
    )
    .await?;
    let after = answer(module, &mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(after)
}

/// D5: when the first open installment's month is before the first open payroll month of the
/// payment, every open installment moves by the same whole number of months. Returns the months.
async fn shift_after_payment(
    tx: &mut TenantTx,
    module: &Loans,
    loan: &Loan,
    paid_on: NaiveDate,
    actor: Option<Uuid>,
) -> Result<i64, AppError> {
    let from = month_start(paid_on);
    let runs = module
        .payroll_months
        .hold_runs(tx, loan.employee_id, from, &[])
        .await?;
    shift_open(tx, loan, from, &runs, actor).await
}

/// [`shift_after_payment`] for a payment whose first month is `from`, with the `runs` held from there on.
pub(crate) async fn shift_open(
    tx: &mut TenantTx,
    loan: &Loan,
    from: NaiveDate,
    runs: &[PayRun],
    actor: Option<Uuid>,
) -> Result<i64, AppError> {
    let free = loan.free();
    let Some(first) = free.first() else {
        return Ok(0);
    };
    let first = month_of(first)?;
    let target = first_open_month(runs, from);
    let months = months_between(first, target);
    if months <= 0 {
        return Ok(0);
    }
    let months_i32 = i32::try_from(months).map_err(|_| AppError::internal())?;
    sqlx::query(
        "UPDATE loan_installments SET due_month = (due_month + make_interval(months => $3))::date \
         WHERE tenant_id = $1 AND loan_id = $2 AND status = 'SCHEDULED' AND payroll_run_id IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan.id)
    .bind(months_i32)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("shift installments"))?;
    shift_with_payout(tx, loan.id, first, months_i32).await?;
    bump_version(tx, loan.id).await?;
    record_event(
        tx,
        loan.id,
        Event {
            kind: "SHIFTED",
            month: Some(first),
            to_month: Some(target),
            count: Some(months_i32),
            actor,
            ..Event::default()
        },
    )
    .await?;
    notices::to_employee(
        tx,
        NotificationKind::LoanShifted,
        loan.id,
        loan.employee_id,
        NotificationParams {
            period: Some(notices::period(target)),
            ..NotificationParams::default()
        },
        None,
    )
    .await?;
    Ok(months)
}

// --- cancel -------------------------------------------------------------------------------------

/// Cancels an approved loan that was NOT paid out (stage AWAITING_PAYOUT). Needs
/// `loans.loan.manage`; never one's own loan. 409 `status` IN_PAYROLL when a run that was sent, approved or locked pays it
/// out; a run that is only calculated lets it go and asks for a new calculation (T-0279 S5). Audited (no reason text).
pub async fn cancel(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CancelLoanInput,
) -> Result<Loan, AppError> {
    let reason = check_reason(&input.reason)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, crate::LOAN_MANAGE).await?;
    let loan = lock_with_schedule(&mut tx, id).await?;
    require_manage(&mut tx, caller, &loan).await?;
    if loan.stage != LoanStage::AwaitingPayout {
        return Err(conflict(
            "Only an approved loan that was not paid out can be cancelled.",
            "status",
            "NOT_AWAITING_PAYOUT",
        ));
    }
    let left = crate::run_payout::let_go(&mut tx, module.payroll_months.as_ref(), &loan).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query(
        "UPDATE loans SET status = 'CANCELLED', cancel_reason = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(id)
    .bind(&reason)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("cancel loan"))?;
    sqlx::query(
        "UPDATE loan_installments SET status = 'CANCELLED', closed_at = now() \
         WHERE tenant_id = $1 AND loan_id = $2 AND status = 'SCHEDULED'",
    )
    .bind(tenant)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("cancel installments"))?;
    record_event(
        &mut tx,
        id,
        Event {
            kind: "CANCELLED",
            reason: Some(&reason),
            actor: Some(caller.principal.membership_id),
            ..Event::default()
        },
    )
    .await?;
    audit_change(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        LOAN_CANCELLED,
        id,
        json!({ "stage": loan.stage, "payroll_run_id": left }),
        json!({ "stage": LoanStage::Cancelled }),
    )
    .await?;
    let after = answer(module, &mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(after)
}

// --- postpone -----------------------------------------------------------------------------------

/// Who and why, for the shared cores (HR action or an approved change request).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ChangeBy<'a> {
    pub actor: Option<Uuid>,
    pub reason: Option<&'a str>,
    pub change_request_id: Option<Uuid>,
    pub today: NaiveDate,
}

/// Moves free SCHEDULED installments to the months after the last one (balance unchanged). Needs
/// `loans.loan.manage`; never one's own loan. 409 IN_PAYROLL / POSTPONE_LIMIT / AFTER_EXIT /
/// STALE, `month` MONTH_CLOSED (a sent run left the installment for later) / PAYROLL_BUSY, and `consent` CONSENT_REQUIRED when the new months take more than before and the employee's
/// consent is missing (T-0228). Audited.
pub async fn postpone(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &PostponeInput,
) -> Result<Loan, AppError> {
    let reason = check_reason(&input.reason)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, crate::LOAN_MANAGE).await?;
    let loan = lock_with_schedule(&mut tx, id).await?;
    let employee = require_manage(&mut tx, caller, &loan).await?;
    require_repaying(&loan)?;
    check_version(&loan, input.schedule_version)?;
    let by = ChangeBy {
        actor: Some(caller.principal.membership_id),
        reason: Some(&reason),
        change_request_id: None,
        today: module.today(),
    };
    let moved = apply_postpone(
        &mut tx,
        module.payroll_months.as_ref(),
        &loan,
        &employee,
        &input.installment_seqs,
        by,
    )
    .await?;
    audit_change(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        LOAN_POSTPONED,
        id,
        json!({ "schedule_version": loan.schedule_version }),
        json!({ "moved": moved.iter().map(|(seq, from, to)| json!({
            "seq": seq, "from": format_month(*from), "to": format_month(*to),
        })).collect::<Vec<_>>() }),
    )
    .await?;
    let after = answer(module, &mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(after)
}

/// The shared core of a postpone (the loan is locked and repaying). Returns (seq, from, to). Each month left empty
/// is kept as a skipped month that used the yearly limit, so it reads 0 and can be taken back (T-0279).
pub(crate) async fn apply_postpone(
    tx: &mut TenantTx,
    months: &dyn PayrollMonths,
    loan: &Loan,
    employee: &EmployeeFacts,
    seqs: &[i32],
    by: ChangeBy<'_>,
) -> Result<Vec<(i32, NaiveDate, NaiveDate)>, AppError> {
    let mut wanted: Vec<i32> = seqs.to_vec();
    wanted.sort_unstable();
    wanted.dedup();
    if wanted.is_empty() || wanted.len() != seqs.len() || wanted.len() > MAX_POSTPONE {
        return Err(invalid("installment_seqs", "INVALID_VALUE"));
    }
    let mut chosen = Vec::new();
    for seq in &wanted {
        let row = loan
            .installments
            .iter()
            .find(|i| i.seq == *seq)
            .ok_or_else(|| invalid("installment_seqs", "UNKNOWN"))?;
        if row.status != InstallmentStatus::Scheduled {
            return Err(invalid("installment_seqs", "NOT_OPEN"));
        }
        if row.payroll_run_id.is_some() {
            return Err(conflict(
                "This installment is in a payroll being calculated.",
                "installment_seqs",
                "IN_PAYROLL",
            ));
        }
        chosen.push((row, month_of(row)?));
    }
    let policy = tenancy::settings::loan_policy(tx).await?;
    let year_start = NaiveDate::from_ymd_opt(chrono::Datelike::year(&by.today), 1, 1)
        .ok_or_else(AppError::internal)?;
    let used: Option<i64> = sqlx::query_scalar(
        "SELECT SUM(count)::bigint FROM loan_events WHERE tenant_id = $1 AND loan_id = $2 AND kind = 'POSTPONED' \
         AND (at AT TIME ZONE 'Asia/Riyadh')::date >= $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan.id)
    .bind(year_start)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count postpones"))?;
    let used = used.unwrap_or(0) - given_back(tx, loan.id, year_start).await?;
    let wanted_count = i64::try_from(chosen.len()).unwrap_or(i64::MAX);
    if used + wanted_count > i64::from(policy.max_postpones_per_year) {
        return Err(conflict(
            "This loan reached this year's postponement limit.",
            "installment_seqs",
            "POSTPONE_LIMIT",
        ));
    }
    let from = runs_from(loan, month_start(by.today))?;
    let runs = months.hold_runs(tx, loan.employee_id, from, &[]).await?;
    if chosen.iter().any(|(_, m)| left_by_a_sent_run(&runs, *m)) {
        return Err(month_closed());
    }
    // After the current last month of the schedule (closed or open), round the closed months.
    let last = loan
        .installments
        .iter()
        .filter(|i| i.status != InstallmentStatus::Cancelled && !i.early_payment)
        .filter_map(|i| parse_month(&i.due_month))
        .max()
        .ok_or_else(AppError::internal)?;
    let mut next = add_months(last, 1);
    let together = consent::before_change(tx, loan, by.today).await?;
    let mut moved = Vec::new();
    for (row, from) in chosen {
        let seq = row.seq;
        let to = first_open_month(&runs, next);
        if employee.end_date.is_some_and(|end| to > month_start(end)) {
            return Err(conflict(
                "No installment may fall after the end-of-service date.",
                "installment_seqs",
                "AFTER_EXIT",
            ));
        }
        let skip = NewSkip {
            month: from,
            amount: row.amount.halalas(),
            counted: true,
            source: row.added_by_skip_id,
            change_request_id: by.change_request_id,
            actor: by.actor,
        };
        let skip = store_skip(tx, loan.id, &skip).await?;
        let updated = sqlx::query(
            "UPDATE loan_installments SET due_month = $4, added_by_skip_id = $5, \
               postponed_from_month = COALESCE(postponed_from_month, due_month) \
             WHERE tenant_id = $1 AND loan_id = $2 AND seq = $3 AND status = 'SCHEDULED' AND payroll_run_id IS NULL",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(loan.id)
        .bind(seq)
        .bind(to)
        .bind(skip)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("postpone installment"))?;
        if updated.rows_affected() != 1 {
            return Err(conflict(
                "This installment is in a payroll being calculated.",
                "installment_seqs",
                "IN_PAYROLL",
            ));
        }
        record_event(
            tx,
            loan.id,
            Event {
                kind: "POSTPONED",
                month: Some(from),
                to_month: Some(to),
                count: Some(1),
                reason: by.reason,
                change_request_id: by.change_request_id,
                actor: by.actor,
                ..Event::default()
            },
        )
        .await?;
        moved.push((seq, from, to));
        next = add_months(to, 1);
    }
    // With his other loans in the months they fall into (T-0228).
    consent::refuse_heavier(tx, loan, together, by.today).await?;
    bump_version(tx, loan.id).await?;
    Ok(moved)
}

// --- reschedule ---------------------------------------------------------------------------------

/// The free balance before and the new plan after, with the policy checks. Needs `loans.loan.read`
/// on the employee; nothing is written.
pub async fn preview_reschedule(
    module: &Loans,
    caller: &Caller<'_>,
    id: Uuid,
    input: &ReschedulePlanInput,
) -> Result<ReschedulePreview, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, crate::LOAN_READ).await?;
    let loan = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let employee = require_on_employee(&mut tx, caller, crate::LOAN_READ, loan.employee_id).await?;
    require_repaying(&loan)?;
    let from = runs_from(&loan, month_start(module.today()))?;
    let runs = module
        .payroll_months
        .read_runs(&mut tx, loan.employee_id, from, &[])
        .await?;
    let plan = plan_reschedule(&mut tx, &runs, &loan, &employee, input, module.today()).await?;
    let sees = consent::PayView::of(&mut tx, caller)
        .await?
        .sees(&mut tx, caller, loan.employee_id)
        .await?;
    tx.commit().await?;
    let mut preview = plan.preview(&loan);
    // T-0233c (s558-1): the plan is the caller's choice; nothing that turns on the wage for him.
    if !sees {
        EligibilityCheck::hide_wage_lines(&mut preview.checks);
        preview.consent_missing = None;
        preview.ok = preview
            .checks
            .iter()
            .all(|c| c.outcome != CheckOutcome::Fail);
    }
    Ok(preview)
}

/// A checked reschedule plan.
pub(crate) struct ReschedulePlan {
    pub free_balance: i64,
    /// The installments it replaces (seq), by month.
    replaced: Vec<i32>,
    pub planned: Vec<Planned>,
    pub checks: Vec<EligibilityCheck>,
    pub consent_missing: bool,
}

impl ReschedulePlan {
    fn preview(&self, loan: &Loan) -> ReschedulePreview {
        ReschedulePreview {
            free_balance: Money::from_halalas(self.free_balance),
            before: self
                .replaced
                .iter()
                .filter_map(|seq| loan.installments.iter().find(|i| i.seq == *seq).cloned())
                .collect(),
            after: with_balances(&self.planned),
            ok: self.checks.iter().all(|c| c.outcome != CheckOutcome::Fail),
            checks: self.checks.clone(),
            consent_missing: Some(self.consent_missing),
        }
    }

    fn refuse_failures(&self) -> Result<(), AppError> {
        if self
            .checks
            .iter()
            .any(|c| c.code == EligibilityCode::ExitDate && c.outcome == CheckOutcome::Fail)
        {
            return Err(conflict(
                "No installment may fall after the end-of-service date.",
                "from_month",
                "AFTER_EXIT",
            ));
        }
        Ok(())
    }
}

/// `runs` = the runs that pay the employee from [`runs_from`] today's month on. The plan does not start in a closed month
/// (400 LOCKED_MONTH) and goes round the closed ones after it.
pub(crate) async fn plan_reschedule(
    tx: &mut TenantTx,
    runs: &[PayRun],
    loan: &Loan,
    employee: &EmployeeFacts,
    input: &ReschedulePlanInput,
    today: NaiveDate,
) -> Result<ReschedulePlan, AppError> {
    let free = free_for_a_plan(loan, runs)?;
    let free_balance: i64 = free.iter().map(|(row, _)| row.amount.halalas()).sum();
    let replaced: Vec<i32> = free.iter().map(|(row, _)| row.seq).collect();
    if free_balance == 0 {
        return Err(conflict(
            "Every open installment is already in a payroll run.",
            "status",
            "NOTHING_TO_RESCHEDULE",
        ));
    }
    let from =
        parse_month(&input.from_month).ok_or_else(|| invalid("from_month", "INVALID_FORMAT"))?;
    if from < month_start(today) {
        return Err(invalid("from_month", "IN_THE_PAST"));
    }
    if !takes_installments(runs, from) {
        return Err(invalid("from_month", "LOCKED_MONTH"));
    }
    let policy = tenancy::settings::loan_policy(tx).await?;
    let planned = match (input.installment_count, input.monthly_amount) {
        (Some(count), None) => {
            if !(1..=policy.max_installments).contains(&count) {
                return Err(invalid("installment_count", "ABOVE_MAX"));
            }
            plan(free_balance, count, from)
        }
        (None, Some(monthly)) => {
            let planned = plan_by_amount(free_balance, monthly.halalas(), from);
            if planned.len() > usize::try_from(policy.max_installments).unwrap_or(0) {
                return Err(invalid("monthly_amount", "TOO_SMALL"));
            }
            planned
        }
        _ => return Err(invalid("installment_count", "ONE_OF")),
    };
    if planned.is_empty() {
        return Err(invalid("installment_count", "TOO_MANY_FOR_PRINCIPAL"));
    }
    let planned = round_closed_months(planned, runs);
    let (together, consent_missing) = consent::read(tx, &[employee.id], today)
        .await?
        .with_schedule(loan, &planned, &replaced)?;
    let last = planned.last().map(|p| p.due_month);
    let mut checks = Vec::new();
    match people::directory::contract_terms_on(tx, employee.id, today).await? {
        Some((wage, _)) if wage > 0 => {
            let share = share_bp(together, wage);
            checks.push(EligibilityCheck::share(share, consent::limit_bp(&policy)));
        }
        _ => checks.push(EligibilityCheck {
            code: EligibilityCode::WageUnknown,
            outcome: CheckOutcome::Warn,
            actual: None,
            limit: None,
            band: None,
        }),
    }
    if let Some(end) = employee.end_date {
        let past = last.is_some_and(|last| last > month_start(end));
        checks.push(EligibilityCheck {
            code: EligibilityCode::ExitDate,
            outcome: if past {
                CheckOutcome::Fail
            } else {
                CheckOutcome::Pass
            },
            actual: None,
            limit: None,
            band: None,
        });
    }
    Ok(ReschedulePlan {
        free_balance,
        replaced,
        planned,
        checks,
        consent_missing,
    })
}

/// Cancels the free installments (RESCHEDULED) and appends a new schedule version for the same
/// free balance. Needs `loans.loan.manage`; never one's own loan. 409 `consent` CONSENT_REQUIRED when the
/// new plan takes more than before and needs a consent that is missing (T-0228). Audited.
pub async fn reschedule(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &RescheduleInput,
) -> Result<Loan, AppError> {
    let reason = check_reason(&input.reason)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, crate::LOAN_MANAGE).await?;
    let loan = lock_with_schedule(&mut tx, id).await?;
    let employee = require_manage(&mut tx, caller, &loan).await?;
    require_repaying(&loan)?;
    check_version(&loan, input.schedule_version)?;
    let plan_input = ReschedulePlanInput {
        from_month: input.from_month.clone(),
        installment_count: input.installment_count,
        monthly_amount: input.monthly_amount,
    };
    let by = ChangeBy {
        actor: Some(caller.principal.membership_id),
        reason: Some(&reason),
        change_request_id: None,
        today: module.today(),
    };
    let count = apply_reschedule(
        &mut tx,
        module.payroll_months.as_ref(),
        &loan,
        &employee,
        &plan_input,
        by,
    )
    .await?;
    audit_change(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        LOAN_RESCHEDULED,
        id,
        json!({ "schedule_version": loan.schedule_version, "free_installments": loan.free().len() }),
        json!({ "from_month": input.from_month, "installments": count }),
    )
    .await?;
    let after = answer(module, &mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(after)
}

/// The shared core of a reschedule (the loan is locked and repaying). Returns the new count.
pub(crate) async fn apply_reschedule(
    tx: &mut TenantTx,
    months: &dyn PayrollMonths,
    loan: &Loan,
    employee: &EmployeeFacts,
    input: &ReschedulePlanInput,
    by: ChangeBy<'_>,
) -> Result<usize, AppError> {
    crate::loans::lock_employee(tx, loan.employee_id).await?;
    let from = runs_from(loan, month_start(by.today))?;
    let runs = months.hold_runs(tx, loan.employee_id, from, &[]).await?;
    let plan = plan_reschedule(tx, &runs, loan, employee, input, by.today).await?;
    plan.refuse_failures()?;
    // His own request for this plan is his consent.
    if plan.consent_missing && by.change_request_id.is_none() {
        return Err(consent::required());
    }
    let first_old = loan.free().first().map(|i| month_of(i)).transpose()?;
    replace_free(tx, loan, &plan.replaced, &plan.planned, None).await?;
    record_event(
        tx,
        loan.id,
        Event {
            kind: "RESCHEDULED",
            month: first_old,
            to_month: plan.planned.first().map(|p| p.due_month),
            amount: Some(plan.free_balance),
            count: i32::try_from(plan.planned.len()).ok(),
            reason: by.reason,
            change_request_id: by.change_request_id,
            actor: by.actor,
            monthly_before: loan.monthly(),
            ..Event::default()
        },
    )
    .await?;
    Ok(plan.planned.len())
}

/// Cancels the free installments `cancel` (RESCHEDULED) and appends `planned` as the next schedule version;
/// with `settled` = (payment, amount, month) a SETTLED row of that payment is appended first. The
/// caller keeps the sum: settled + planned = what `cancel` had.
async fn replace_free(
    tx: &mut TenantTx,
    loan: &Loan,
    cancel: &[i32],
    planned: &[Planned],
    settled: Option<(Uuid, i64, NaiveDate)>,
) -> Result<(), AppError> {
    let paid = settled.map(|(_, amount, month)| NewRow::plain(month, amount));
    let planned = planned.iter();
    let planned = planned.map(|row| NewRow::plain(row.due_month, row.amount));
    let rows: Vec<NewRow> = paid.into_iter().chain(planned).collect();
    let first = rewrite(tx, loan, cancel, &rows).await?;
    if let Some((payment, _, _)) = settled {
        sqlx::query(
            "UPDATE loan_installments SET status = 'SETTLED', closed_at = now(), payment_id = $4 \
             WHERE tenant_id = $1 AND loan_id = $2 AND seq = $3",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(loan.id)
        .bind(first)
        .bind(payment)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("settle installment"))?;
    }
    Ok(())
}

/// An installment as [`rewrite`] writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NewRow {
    pub month: NaiveDate,
    pub amount: i64,
    pub postponed_from: Option<NaiveDate>,
    pub added_by_skip: Option<Uuid>,
}

impl NewRow {
    fn plain(month: NaiveDate, amount: i64) -> Self {
        NewRow {
            month,
            amount,
            postponed_from: None,
            added_by_skip: None,
        }
    }
}

/// Cancels the open installments `cancel` (RESCHEDULED; a run that holds one lets it go) and appends `rows` as the
/// next schedule version. Every other row stays as it is. The caller holds the locks and keeps the sum. Returns the
/// `seq` of the first new row.
pub(crate) async fn rewrite(
    tx: &mut TenantTx,
    loan: &Loan,
    cancel: &[i32],
    rows: &[NewRow],
) -> Result<i32, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query(
        "UPDATE loan_installments SET payroll_run_id = NULL WHERE tenant_id = $1 AND loan_id = $2 AND seq = ANY($3) \
         AND status = 'SCHEDULED' AND payroll_run_id IS NOT NULL",
    )
    .bind(tenant)
    .bind(loan.id)
    .bind(cancel)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("take installments out of a run"))?;
    let cancelled = sqlx::query(
        "UPDATE loan_installments SET status = 'CANCELLED', cancel_reason = 'RESCHEDULED', closed_at = now() \
         WHERE tenant_id = $1 AND loan_id = $2 AND seq = ANY($3) AND status = 'SCHEDULED' AND payroll_run_id IS NULL",
    )
    .bind(tenant)
    .bind(loan.id)
    .bind(cancel)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("cancel installments of the old schedule"))?;
    if cancelled.rows_affected() != u64::try_from(cancel.len()).unwrap_or(u64::MAX) {
        // A payroll hold got in between (cannot happen with the row locks): refuse.
        return Err(conflict(
            "An installment is in a payroll being calculated.",
            "status",
            "IN_PAYROLL",
        ));
    }
    let version = bump_version(tx, loan.id).await?;
    let first = loan.installments.iter().map(|i| i.seq).max().unwrap_or(0) + 1;
    let count = i32::try_from(rows.len()).unwrap_or(i32::MAX);
    if first.saturating_add(count) - 1 > MAX_SEQ {
        return Err(conflict(
            "This loan was changed too often.",
            "status",
            "TOO_MANY_CHANGES",
        ));
    }
    for (seq, row) in (first..).zip(rows) {
        sqlx::query(
            "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount, schedule_version, \
             postponed_from_month, added_by_skip_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(tenant)
        .bind(loan.id)
        .bind(seq)
        .bind(row.month)
        .bind(row.amount)
        .bind(version)
        .bind(row.postponed_from)
        .bind(row.added_by_skip)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("insert installment"))?;
    }
    Ok(first)
}

// --- a skipped payroll month settled outside --------------------------------------------------

/// What [`settle_after_skip`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipSettlement {
    /// The installment is SETTLED. `others_moved`: later free ones came back one month (a skip from before 0124).
    Settled { others_moved: bool },
    /// Only for a skip from before 0124: the installment or its loan changed since the skip.
    NotWaiting,
    /// A payroll run took or gave back the installment while the caller waited.
    Busy,
    /// Only for a skip from before 0124. This run holds a LATER installment of the loan (d847-3): it stays in its month while the next free one would
    /// come back into the same month, so that month would deduct two. The run must let it go first.
    LaterRunHolds(Uuid),
    /// A run deducted the installment since the skip.
    Deducted,
    /// It is settled already: recorded as paid outside, or by an early payment.
    AlreadySettled,
    /// The company forgave it (T-0279 S4).
    Forgiven,
    /// A reschedule or a part payment made a new plan: the installment is not in it any more.
    Replanned,
    /// Its amount is not the skipped month's any more (an amount change), and only what was really taken is settled.
    AmountChanged,
    /// The loan's skip of the month was undone.
    SkipUndone,
    /// The loan waits for approval, or was rejected or cancelled.
    LoanNotActive,
}

/// Where the installment of a company-skipped month stands now ([`moved_by_skip`]).
pub(crate) struct Moved {
    id: Uuid,
    status: String,
    held_by: Option<Uuid>,
    due: NaiveDate,
    amount: i64,
    /// What the skipped month had.
    skipped_amount: i64,
    undone: bool,
    /// Cancelled by a new schedule that does not link to the skip.
    replanned: bool,
}

impl Moved {
    /// The run that holds it now; a run that deducted it does not hold it any more.
    pub(crate) fn holder(&self) -> Option<Uuid> {
        self.held_by.filter(|_| self.status == "SCHEDULED")
    }

    /// What the month lists again when it is skipped again: not after the skip was undone, the installment deducted or
    /// settled, or the loan cancelled.
    pub(crate) fn listed_again(&self) -> Option<crate::payroll::StillMoved> {
        let waits = self.status == "SCHEDULED";
        (!self.undone && (waits || self.replanned)).then_some(crate::payroll::StillMoved {
            amount: self.skipped_amount,
            waits,
        })
    }
}

/// The installment a payroll month moved when it was skipped at one of `skipped_at`, found through its skip and never by
/// a month. A month opened and skipped again has several times: only the skip that really moved it left a record.
/// `installment` = its id at the skip. A later change may have written it again under another id (the link to the skip
/// stays), or its added month was skipped too (`source_skip_id`, any number of times): the open installment at the end
/// of that chain, or the last one written there when none is open. The skip and the payroll month are written in one
/// transaction, so they carry the same time. None = a skip from before migration 0124.
pub(crate) async fn moved_by_skip(
    tx: &mut TenantTx,
    installment: Uuid,
    skipped_at: &[DateTime<Utc>],
) -> Result<Option<Moved>, AppError> {
    type Row = (Uuid, String, Option<Uuid>, NaiveDate, i64, i64, bool, bool);
    let row: Option<Row> = sqlx::query_as(
        "WITH RECURSIVE back AS ( \
           SELECT s.id, s.source_skip_id, s.amount, s.created_at, s.undone_at FROM loan_installments i \
           JOIN loan_skipped_months s ON s.tenant_id = i.tenant_id AND s.id = i.added_by_skip_id \
           WHERE i.tenant_id = $1 AND i.id = $2 \
           UNION ALL \
           SELECT s.id, s.source_skip_id, s.amount, s.created_at, s.undone_at FROM back \
           JOIN loan_skipped_months s ON s.tenant_id = $1 AND s.id = back.source_skip_id \
         ), own AS (SELECT * FROM back WHERE created_at = ANY($3) ORDER BY created_at LIMIT 1), \
         onward AS ( \
           SELECT id, 0 AS step FROM own \
           UNION ALL \
           SELECT s.id, onward.step + 1 FROM onward \
           JOIN loan_skipped_months s ON s.tenant_id = $1 AND s.source_skip_id = onward.id AND s.undone_at IS NULL \
         ) \
         SELECT i.id, i.status, i.payroll_run_id, i.due_month, i.amount, own.amount, own.undone_at IS NOT NULL, \
                i.cancel_reason IS NOT DISTINCT FROM 'RESCHEDULED' \
         FROM own JOIN loan_installments i ON i.tenant_id = $1 \
           AND i.added_by_skip_id = (SELECT id FROM onward ORDER BY step DESC LIMIT 1) \
         ORDER BY i.status = 'SCHEDULED' DESC, i.seq DESC LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(installment)
    .bind(skipped_at)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the installment a skip moved"))?;
    Ok(row.map(
        |(id, status, held_by, due, amount, skipped_amount, undone, replanned)| Moved {
            id,
            status,
            held_by,
            due,
            amount,
            skipped_amount,
            undone,
            replanned,
        },
    ))
}

/// The installment of the skipped payroll month starting `skipped_month` was taken outside this system (T-0244 S5,
/// q828-9): only that installment, never the rest of the loan. It becomes SETTLED (no payment record) in the month
/// the skip added for it (T-0279), and nothing else moves, so later changes of the loan do not matter: it is found
/// through its skip ([`moved_by_skip`]). Only the amount the skipped month had is settled, never another one.
/// `skipped_at` = when the payroll month was skipped, every time it was. `holder` = the run that holds the installment now
/// ([`crate::payroll::holder_of`]), as the caller locked it (payroll locks runs first); the installment is let go by
/// it. The loan is COMPLETED (EARLY_SETTLEMENT) when nothing is left.
///
/// A skip from before migration 0124 moved every later installment one month on (event SHIFTED): there the free ones
/// come back one month earlier, so the loan ends when it was planned to, and only while that shift is the loan's last
/// schedule change. Done as a reschedule of the free rows (the database lets a row move later only), with one
/// RESCHEDULED event that keeps HR's reason.
pub async fn settle_after_skip(
    tx: &mut TenantTx,
    installment_id: Uuid,
    skipped_month: NaiveDate,
    skipped_at: &[DateTime<Utc>],
    holder: Option<Uuid>,
    reason: &str,
    actor: Uuid,
) -> Result<SkipSettlement, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let loan_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT loan_id FROM loan_installments WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(installment_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the loan of an installment"))?;
    let Some(loan_id) = loan_id else {
        return Ok(SkipSettlement::NotWaiting);
    };
    // The loan first, then its open installments, as every schedule change locks them.
    let loan = lock_with_schedule(tx, loan_id).await?;
    // Read again under the lock: another change may have written the installment again meanwhile.
    if let Some(moved) = moved_by_skip(tx, installment_id, skipped_at).await? {
        return settle_moved_month(tx, &loan, &moved, holder, reason, actor).await;
    }
    let (status, held_by, due): (String, Option<Uuid>, NaiveDate) = sqlx::query_as(
        "SELECT status, payroll_run_id, due_month FROM loan_installments WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(installment_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read an installment"))?;
    let next = add_months(skipped_month, 1);
    if status != "SCHEDULED" || loan.status != LoanStatus::Active || due != next {
        return Ok(SkipSettlement::NotWaiting);
    }
    if held_by != holder {
        return Ok(SkipSettlement::Busy);
    }
    let last: Option<(String, Option<NaiveDate>)> = sqlx::query_as(
        "SELECT kind, month FROM loan_events WHERE tenant_id = $1 AND loan_id = $2 \
           AND kind IN ('SHIFTED', 'POSTPONED', 'RESCHEDULED', 'SETTLED_EARLY', 'MONTH_SKIPPED', 'SKIP_UNDONE', \
                        'AMOUNT_CHANGED') ORDER BY at DESC, id DESC LIMIT 1",
    )
    .bind(tenant)
    .bind(loan_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the last schedule change of a loan"))?;
    let shifted =
        matches!(&last, Some((kind, month)) if kind == "SHIFTED" && *month == Some(skipped_month));
    if !shifted {
        return Ok(SkipSettlement::NotWaiting);
    }
    // A held row never moves (0036): with one held after the skipped month, a month would deduct two (d847-3).
    let later_held: Option<Uuid> = sqlx::query_scalar(
        "SELECT payroll_run_id FROM loan_installments WHERE tenant_id = $1 AND loan_id = $2 AND id <> $3 \
           AND status = 'SCHEDULED' AND payroll_run_id IS NOT NULL AND due_month > $4 ORDER BY due_month, seq LIMIT 1",
    )
    .bind(tenant)
    .bind(loan_id)
    .bind(installment_id)
    .bind(skipped_month)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find a later held installment"))?;
    if let Some(run) = later_held {
        return Ok(SkipSettlement::LaterRunHolds(run));
    }
    let monthly_before = loan.monthly();
    settle_moved(tx, installment_id).await?;
    let loan = load(tx, loan_id).await?.ok_or_else(AppError::internal)?;
    let mut planned = Vec::new();
    let mut moved = false;
    for row in loan.free() {
        let month = month_of(row)?;
        let due_month = if month > skipped_month {
            moved = true;
            month
                .checked_sub_months(chrono::Months::new(1))
                .ok_or_else(AppError::internal)?
        } else {
            month
        };
        planned.push(Planned {
            seq: row.seq,
            due_month,
            amount: row.amount.halalas(),
        });
    }
    if moved {
        let cancel: Vec<i32> = planned.iter().map(|row| row.seq).collect();
        replace_free(tx, &loan, &cancel, &planned, None).await?;
    } else {
        bump_version(tx, loan_id).await?;
    }
    record_event(
        tx,
        loan_id,
        Event {
            kind: "RESCHEDULED",
            month: Some(next),
            to_month: planned.first().map(|p| p.due_month),
            amount: Some(planned.iter().map(|p| p.amount).sum()),
            count: i32::try_from(planned.len()).ok(),
            reason: Some(reason),
            actor: Some(actor),
            monthly_before,
            ..Event::default()
        },
    )
    .await?;
    complete_if_done(tx, &[loan_id], CompletedVia::EarlySettlement).await?;
    Ok(SkipSettlement::Settled {
        others_moved: moved,
    })
}

/// [`settle_after_skip`] for a skip from migration 0124 on; the loan is locked.
async fn settle_moved_month(
    tx: &mut TenantTx,
    loan: &Loan,
    moved: &Moved,
    holder: Option<Uuid>,
    reason: &str,
    actor: Uuid,
) -> Result<SkipSettlement, AppError> {
    if moved.undone {
        return Ok(SkipSettlement::SkipUndone);
    }
    if !matches!(loan.status, LoanStatus::Active | LoanStatus::Completed) {
        return Ok(SkipSettlement::LoanNotActive);
    }
    match moved.status.as_str() {
        "DEDUCTED" => return Ok(SkipSettlement::Deducted),
        "SETTLED" => return Ok(SkipSettlement::AlreadySettled),
        "FORGIVEN" => return Ok(SkipSettlement::Forgiven),
        "CANCELLED" => return Ok(SkipSettlement::Replanned),
        _ => {}
    }
    if moved.holder() != holder {
        return Ok(SkipSettlement::Busy);
    }
    if moved.amount != moved.skipped_amount {
        return Ok(SkipSettlement::AmountChanged);
    }
    settle_moved(tx, moved.id).await?;
    bump_version(tx, loan.id).await?;
    let event = Event {
        kind: "SETTLED_EARLY",
        month: Some(moved.due),
        amount: Some(moved.amount),
        reason: Some(reason),
        actor: Some(actor),
        monthly_before: loan.monthly(),
        ..Event::default()
    };
    record_event(tx, loan.id, event).await?;
    complete_if_done(tx, &[loan.id], CompletedVia::EarlySettlement).await?;
    Ok(SkipSettlement::Settled {
        others_moved: false,
    })
}

/// The installment paid outside: SETTLED, let go by the run that held it.
async fn settle_moved(tx: &mut TenantTx, installment_id: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE loan_installments SET status = 'SETTLED', closed_at = now(), payroll_run_id = NULL \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(installment_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("settle an installment paid outside"))?;
    Ok(())
}

// --- early settlement ---------------------------------------------------------------------------

/// Early settlement (spec 13 §6.3). Needs `loans.loan.manage` on the employee, never one's own
/// loan, only a paid-out ACTIVE loan. Without `input`: today's behaviour (every installment no
/// payroll run holds is settled, no payment record). With `input`: the payment is recorded; a
/// partial amount settles the last installments first (FEWER_INSTALLMENTS: exact whole
/// installments are settled as they are, otherwise the free balance is re-planned with the same
/// monthly amount) or lowers the remaining ones (SMALLER_INSTALLMENTS, same count). COMPLETED
/// (EARLY_SETTLEMENT) when nothing is left. While an approved SETTLE request of the loan waits for
/// its payment, only a payment naming it is taken (409 APPROVED_REQUEST_OPEN). With an `idempotency_key` a repeat answers with
/// the stored payment ([`repeat`]). Audited.
pub async fn settle(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: Option<&SettleInput>,
) -> Result<EarlySettlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, crate::LOAN_MANAGE).await?;
    let loan = lock_with_schedule(&mut tx, id).await?;
    require_manage(&mut tx, caller, &loan).await?;
    if let Some(keyed) = input.and_then(|input| repeat::of_payment(input, id)) {
        let by = caller.principal.membership_id;
        if let Some((payment, amount)) = repeat::earlier_payment(&mut tx, &keyed, by).await? {
            let now = answer(module, &mut tx, caller, id).await?;
            tx.commit().await?;
            return Ok(EarlySettlement {
                settled_amount: Money::from_halalas(amount),
                left_in_payroll: now.in_payroll,
                loan: now,
                payment_id: Some(payment),
                repeated: true,
            });
        }
    }
    if loan.status != LoanStatus::Active {
        return Err(conflict(
            "Only an active loan can be settled.",
            "status",
            "NOT_ACTIVE",
        ));
    }
    require_repaying(&loan)?;
    let free_rows = loan.free();
    let free: i64 = free_rows.iter().map(|i| i.amount.halalas()).sum();
    if free == 0 {
        return Err(conflict(
            "Every open installment is already in a payroll run.",
            "status",
            "NOTHING_TO_SETTLE",
        ));
    }
    if input.is_none_or(|i| i.change_request_id.is_none()) {
        crate::changes::refuse_beside_approved(&mut tx, id).await?;
    }
    let (settled, payment_id) = match input {
        None => {
            let settled = settle_free_installments(&mut tx, &[id], None, None).await?;
            bump_version(&mut tx, id).await?;
            (settled, None)
        }
        Some(input) => {
            let (settled, payment) =
                settle_with_payment(&mut tx, module, caller, &loan, input).await?;
            (settled, Some(payment))
        }
    };
    record_event(
        &mut tx,
        id,
        Event {
            kind: "SETTLED_EARLY",
            amount: Some(settled),
            change_request_id: input.and_then(|i| i.change_request_id),
            actor: Some(caller.principal.membership_id),
            monthly_before: loan.monthly(),
            ..Event::default()
        },
    )
    .await?;
    complete_if_done(&mut tx, &[id], CompletedVia::EarlySettlement).await?;
    let after = answer(module, &mut tx, caller, id).await?;
    audit_change(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        LOAN_SETTLED,
        id,
        json!({ "status": loan.status, "outstanding": loan.outstanding }),
        json!({
            "status": after.status, "settled_amount": settled, "outstanding": after.outstanding,
            "payment_id": payment_id,
            "method": input.map(|i| i.method), "effect": input.and_then(|i| i.effect),
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(EarlySettlement {
        settled_amount: Money::from_halalas(settled),
        left_in_payroll: after.in_payroll,
        loan: after,
        payment_id,
        repeated: false,
    })
}

/// How a partial payment is spread (pure): `Exact(seqs)` settles these whole installments (the
/// last ones first); `Replan` re-plans the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Spread {
    Exact(Vec<i32>),
    Replan(Vec<Planned>),
}

/// `free` = the free installments by month (seq, month, amount); `amount` ≤ their sum.
pub(crate) fn spread(free: &[(i32, NaiveDate, i64)], amount: i64, effect: SettleEffect) -> Spread {
    let total: i64 = free.iter().map(|f| f.2).sum();
    let first = free.first().map(|f| f.1);
    let rest = total - amount;
    if rest == 0 {
        return Spread::Exact(free.iter().rev().map(|f| f.0).collect());
    }
    if effect == SettleEffect::FewerInstallments {
        let mut sum = 0;
        let mut seqs = Vec::new();
        for (seq, _, value) in free.iter().rev() {
            if sum + value > amount {
                break;
            }
            sum += value;
            seqs.push(*seq);
            if sum == amount {
                return Spread::Exact(seqs);
            }
        }
        let monthly = free.first().map_or(rest, |f| f.2);
        return Spread::Replan(first.map_or_else(Vec::new, |m| plan_by_amount(rest, monthly, m)));
    }
    let count = i32::try_from(free.len())
        .unwrap_or(1)
        .min(i32::try_from(rest).unwrap_or(1))
        .max(1);
    Spread::Replan(first.map_or_else(Vec::new, |m| plan(rest, count, m)))
}

/// How a partial payment changes the schedule beside `runs` (pure, T-0116 l951-1): what it replaces or settles, and how.
/// It settles and plans the installments of the open months; what a closed month left over is touched only when the
/// payment is larger than all of those, and never what a sent run left over (409 MONTH_CLOSED: once that run is locked or
/// comes back, the payment is recorded). The new plan goes round closed months.
fn part_payment(
    free: &[(i32, NaiveDate, i64)],
    runs: &[PayRun],
    amount: i64,
    effect: SettleEffect,
) -> Result<(Vec<i32>, Spread), AppError> {
    let keep = |wanted: &dyn Fn(NaiveDate) -> bool| -> (Vec<(i32, NaiveDate, i64)>, i64) {
        let rows: Vec<_> = free.iter().filter(|row| wanted(row.1)).copied().collect();
        let sum = rows.iter().map(|row| row.2).sum();
        (rows, sum)
    };
    let (mut rows, mut sum) = keep(&|month| takes_installments(runs, month));
    if amount > sum {
        (rows, sum) = keep(&|month| !left_by_a_sent_run(runs, month));
    }
    if amount > sum {
        return Err(month_closed());
    }
    let spread = match spread(&rows, amount, effect) {
        Spread::Replan(planned) => Spread::Replan(round_closed_months(planned, runs)),
        exact => exact,
    };
    Ok((rows.iter().map(|row| row.0).collect(), spread))
}

async fn settle_with_payment(
    tx: &mut TenantTx,
    module: &Loans,
    caller: &Caller<'_>,
    loan: &Loan,
    input: &SettleInput,
) -> Result<(i64, Uuid), AppError> {
    let paid_on = input.paid_on.as_naive();
    let (reference, note) = check_payment(
        paid_on,
        input.method,
        input.reference.as_deref(),
        input.note.as_deref(),
        module.today(),
        None,
    )?;
    check_version(loan, input.schedule_version)?;
    let free_rows = loan.free();
    let free: i64 = free_rows.iter().map(|i| i.amount.halalas()).sum();
    // A skipped month's amount is an installment too, also when no open one is that small any more: what was taken
    // outside for it can always be recorded. Read from the skips themselves: `loan.skipped_months` holds only the months
    // that read 0 now, and a new plan can fill a skipped month.
    let skipped: Option<i64> = sqlx::query_scalar(
        "SELECT min(amount) FROM loan_skipped_months WHERE tenant_id = $1 AND loan_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the smallest skipped loan month"))?;
    let smallest = free_rows
        .iter()
        .map(|i| i.amount.halalas())
        .chain(skipped)
        .min()
        .unwrap_or(0);
    let amount = input.amount.map_or(free, Money::halalas);
    if amount > free {
        return Err(invalid("amount", "ABOVE_FREE_BALANCE"));
    }
    if amount < free && amount < smallest {
        return Err(invalid("amount", "BELOW_ONE_INSTALLMENT"));
    }
    let effect = if amount == free {
        "FULL"
    } else {
        input
            .effect
            .unwrap_or(SettleEffect::FewerInstallments)
            .db_value()
    };
    let part = if amount == free {
        None
    } else {
        let rows: Vec<(i32, NaiveDate, i64)> = free_rows
            .iter()
            .map(|i| Ok((i.seq, month_of(i)?, i.amount.halalas())))
            .collect::<Result<_, AppError>>()?;
        let from = runs_from(loan, month_start(module.today()))?;
        let runs = module
            .payroll_months
            .hold_runs(tx, loan.employee_id, from, &[])
            .await?;
        let effect = input.effect.unwrap_or(SettleEffect::FewerInstallments);
        Some(part_payment(&rows, &runs, amount, effect)?)
    };
    if let Some(request) = input.change_request_id {
        crate::changes::mark_settle_applied(tx, loan.id, request).await?;
    }
    let keyed = repeat::of_payment(input, loan.id);
    let payment: Uuid = sqlx::query_scalar(
        "INSERT INTO loan_payments (tenant_id, loan_id, amount, paid_on, method, reference, effect, note, \
         change_request_id, recorded_by_membership_id, idempotency_key, request_hash) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, sha256(convert_to($12, 'UTF8'))) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan.id)
    .bind(amount)
    .bind(paid_on)
    .bind(input.method.db_value())
    .bind(reference.as_deref())
    .bind(effect)
    .bind(note.as_deref())
    .bind(input.change_request_id)
    .bind(caller.principal.membership_id)
    .bind(keyed.as_ref().map(|keyed| keyed.key))
    .bind(keyed.as_ref().map(|keyed| keyed.content.as_str()))
    .fetch_one(&mut **tx)
    .await
    .map_err(repeat::insert_failed("record loan payment"))?;
    let Some((replaced, spread)) = part else {
        let settled = settle_free_installments(tx, &[loan.id], None, Some(payment)).await?;
        bump_version(tx, loan.id).await?;
        return Ok((settled, payment));
    };
    match spread {
        Spread::Exact(seqs) => {
            sqlx::query(
                "UPDATE loan_installments SET status = 'SETTLED', closed_at = now(), payment_id = $4 \
                 WHERE tenant_id = $1 AND loan_id = $2 AND seq = ANY($3) AND status = 'SCHEDULED' \
                   AND payroll_run_id IS NULL",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(loan.id)
            .bind(&seqs)
            .bind(payment)
            .execute(&mut **tx)
            .await
            .map_err(query_failed("settle installments"))?;
            bump_version(tx, loan.id).await?;
        }
        Spread::Replan(planned) => {
            let first = planned.first().ok_or_else(AppError::internal)?;
            let paid = Some((payment, amount, first.due_month));
            replace_free(tx, loan, &replaced, &planned, paid).await?;
        }
    }
    Ok((amount, payment))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, 1).unwrap()
    }

    fn free(n: i32, amount: i64) -> Vec<(i32, NaiveDate, i64)> {
        (1..=n)
            .map(|i| {
                (
                    i + 3,
                    add_months(d(2027, 1), u32::try_from(i - 1).unwrap()),
                    amount,
                )
            })
            .collect()
    }

    #[test]
    fn a_partial_payment_of_whole_installments_settles_the_last_ones() {
        // 7 × 500 free; 1,000 with «fewer instalments» settles the last two (spec 13 check 6).
        let rows = free(7, 50_000);
        assert_eq!(
            spread(&rows, 100_000, SettleEffect::FewerInstallments),
            Spread::Exact(vec![10, 9])
        );
    }

    #[test]
    fn a_partial_payment_keeps_the_balance_to_the_halala() {
        let rows = free(7, 50_000);
        // 1,200: not whole installments → the rest (2,300) re-planned at 500 a month.
        let Spread::Replan(planned) = spread(&rows, 120_000, SettleEffect::FewerInstallments)
        else {
            panic!("expected a new plan");
        };
        assert_eq!(planned.iter().map(|p| p.amount).sum::<i64>(), 230_000);
        assert_eq!(planned.len(), 5);
        assert_eq!(planned[4].amount, 30_000);
        assert_eq!(planned[0].due_month, d(2027, 1));
        // «smaller instalments»: same count, lower amounts.
        let Spread::Replan(planned) = spread(&rows, 100_000, SettleEffect::SmallerInstallments)
        else {
            panic!("expected a new plan");
        };
        assert_eq!(planned.len(), 7);
        assert_eq!(planned.iter().map(|p| p.amount).sum::<i64>(), 250_000);
    }

    #[test]
    fn a_partial_payment_leaves_closed_months_alone() {
        let run = |month: u32, open: bool, sent: bool| PayRun {
            id: Uuid::from_u128(u128::from(month)),
            month: d(2027, month),
            open,
            sent,
            trial: false,
            bank_file: false,
        };
        let (locked, sent) = (
            |month| run(month, false, false),
            |month| run(month, false, true),
        );
        let planned = |result: Result<(Vec<i32>, Spread), AppError>| {
            let (replaced, spread) = result.unwrap();
            let Spread::Replan(planned) = spread else {
                panic!("expected a new plan");
            };
            let months = planned.iter().map(|p| (p.due_month, p.amount));
            (replaced, months.collect::<Vec<_>>())
        };
        // January is locked and left its 500 over; February and March are open (seq 4, 5, 6).
        let rows = free(3, 50_000);
        let fewer = SettleEffect::FewerInstallments;
        assert_eq!(
            planned(part_payment(&rows, &[locked(1)], 70_000, fewer)),
            (vec![5, 6], vec![(d(2027, 2), 30_000)])
        );
        assert_eq!(
            planned(part_payment(
                &rows,
                &[locked(1)],
                70_000,
                SettleEffect::SmallerInstallments
            )),
            (vec![5, 6], vec![(d(2027, 2), 15_000), (d(2027, 3), 15_000)])
        );
        // More than the open months have: the rest of what January left over goes to the next open month.
        assert_eq!(
            planned(part_payment(&rows, &[locked(1)], 120_000, fewer)),
            (vec![4, 5, 6], vec![(d(2027, 2), 30_000)])
        );
        // The same while January is only sent: refused. Exactly the open months: settled as they are.
        let refusal = part_payment(&rows, &[sent(1)], 120_000, fewer).unwrap_err();
        assert_eq!(refusal.details[0].code, "MONTH_CLOSED");
        for effect in [fewer, SettleEffect::SmallerInstallments] {
            assert_eq!(
                part_payment(&rows, &[sent(1)], 100_000, effect).unwrap(),
                (vec![5, 6], Spread::Exact(vec![6, 5]))
            );
        }
    }

    #[test]
    fn payment_fields() {
        let today = d(2026, 12);
        assert!(check_payment(today, PayoutMethod::BankTransfer, None, None, today, None).is_err());
        assert!(
            check_payment(
                today,
                PayoutMethod::Cash,
                None,
                None,
                today,
                Some(add_months(today, 1))
            )
            .is_err()
        );
        let ok = check_payment(
            today,
            PayoutMethod::BankTransfer,
            Some(" TRX-1 "),
            Some(" "),
            today,
            None,
        )
        .unwrap();
        assert_eq!(ok, (Some("TRX-1".to_owned()), None));
        assert!(check_reason("short").is_err());
        assert!(check_reason("  a sufficiently long reason  ").is_ok());
    }
}
