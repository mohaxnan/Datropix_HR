//! A part of a salary held on a court order (card T-0244 slice 7, migration 0098). HR records the hold of one
//! employee from a month on; the system never does it by itself. Withholding a wage without a court instrument is a
//! listed violation (claude-orch decision 2026-12-27 on claude-research D15), so the one ground is
//! [`SalaryHoldReasonCode::CourtOrder`] with the reference of the court document; the database refuses any other.
//!
//! - The hold stores what the document orders: a share of the wage due (`share_bp`) or an amount a month
//!   (`month_amount`), exactly one, as a court decision of [`crate::deduction_limit`] does.
//! - While it is open, every run of that month or later that is calculated keeps back only that part, as a deduction
//!   line [`LINE_CODE`] ([`withhold`]), and pays the rest as usual: the bank file, payments and places see the net
//!   that is left. The line counts in the half of the wage due (Art. 93): with everything else taken that month it
//!   never goes past the half, or past what a recorded court decision allows. When the order asks for more, only what
//!   fits is kept and the payslip says SALARY_HOLD_LIMITED. It never makes the net negative.
//! - When it keeps the whole net, the run lists him as left out with SALARY_HELD ([`crate::exclusions`]).
//! - Releasing the hold stops it: an open run of a held month is marked for a new calculation (it no longer keeps
//!   anything back). What a sent or locked month kept is money for the court or the creditor: it stays kept
//!   (claude-orch decision 2026-12-27), and such a month keeps the hold when it is calculated again or reopened
//!   (`to_month`, the last sent month; q779-B1).
//! - Only when the court order was cancelled or annulled (`give_back` with the `cancel_reference` of that document)
//!   does what every LOCKED month kept come back as a payslip correction of that month
//!   ([`crate::corrections::give_back_held`]) that the next run pays (CORRECTION_ADDED naming the month), once. Then a
//!   held month whose run was sent and is not locked yet stops the release (409 HELD_RUN_SENT): lock it first.
//! - [`release_preview`] answers what a release would do now (u811-16), read only, by the same rule (`fate`).
//! - Rights: `payroll.run.manage` (as for every payment step), and nobody holds or releases his own salary. Every hold
//!   and release is audited with ids, months and amounts of the order only: no reason text, no document reference.

use access::{Caller, Permission};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Days, Months, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, Money, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::calc::{Calculated, LineKind, line};
use crate::corrections::{covers, give_back_held, held_to_give_back, refuse_own};
use crate::deduction_limit::{Allowance, PayslipDeductionLimit};
use crate::payments::month_of;
use crate::runs::{RunStatus, load, lock_later_open, lock_status, mark_stale};
use crate::{Payroll, RUN_MANAGE, RUN_READ, conflict, invalid, query_failed};

/// Holding and releasing a salary is a payment step: the same right.
pub(crate) const SALARY_HOLD: Permission = RUN_MANAGE;

pub const SALARY_HELD: Action = Action::new("payroll.salary.hold");
pub const SALARY_RELEASED: Action = Action::new("payroll.salary.release");

/// Characters of a reason.
const REASON: std::ops::RangeInclusive<usize> = 10..=300;

/// The deduction line of what a hold keeps back of a payslip.
pub(crate) const LINE_CODE: &str = "SALARY_HELD";

/// Warning: the order asks for more than the half of the wage due leaves this month; only what fits is kept back.
pub const LIMITED: &str = "SALARY_HOLD_LIMITED";

const WHOLE_BP: i32 = 10_000;
const MAX_AMOUNT: i64 = 100_000_000_000;

/// The lawful ground of a hold. There is one: a wage is never held by the company's own choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryHoldReasonCode {
    /// A court ordered it; `document_reference` names the court document.
    CourtOrder,
}

impl SalaryHoldReasonCode {
    pub const fn code(self) -> &'static str {
        match self {
            SalaryHoldReasonCode::CourtOrder => "COURT_ORDER",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        (value == "COURT_ORDER").then_some(SalaryHoldReasonCode::CourtOrder)
    }
}

/// What the debt behind the order is: it sets the most the hold may take (Enforcement Law 1447 H, Art. 26(3); read
/// strictly while claude-research verifies it, claude-orch 2026-12-27).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryHoldDebtKind {
    /// Maintenance (nafaqa): at most half of the wage.
    Nafaqa,
    /// Any other debt: at most a third of the wage.
    Other,
}

impl SalaryHoldDebtKind {
    pub const fn code(self) -> &'static str {
        match self {
            SalaryHoldDebtKind::Nafaqa => "NAFAQA",
            SalaryHoldDebtKind::Other => "OTHER",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "NAFAQA" => Some(SalaryHoldDebtKind::Nafaqa),
            "OTHER" => Some(SalaryHoldDebtKind::Other),
            _ => None,
        }
    }

    /// The most a hold for this debt may take of `wage`, rounded down.
    const fn cap(self, wage: i64) -> i64 {
        let wage = if wage > 0 { wage } else { 0 };
        match self {
            SalaryHoldDebtKind::Nafaqa => wage / 2,
            SalaryHoldDebtKind::Other => wage / 3,
        }
    }
}

/// What an open hold orders for a month, and for what debt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HoldOrder {
    pub order: Allowance,
    pub debt: SalaryHoldDebtKind,
}

/// A salary held by HR on a court order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryHold {
    pub id: Uuid,
    pub employee_id: Uuid,
    /// `YYYY-MM`: the first month that is held.
    pub from_month: String,
    pub reason_code: SalaryHoldReasonCode,
    /// The number of the court document. For payroll staff only: in no notice and no audit row.
    pub document_reference: String,
    pub debt_kind: SalaryHoldDebtKind,
    /// What the document orders to keep back a month, as a share of the wage due in basis points; null when it names
    /// an amount.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub share_bp: Option<i32>,
    /// What the document orders to keep back a month, in halalas; null when it names a share.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub month_amount: Option<Money>,
    /// Why, as HR wrote it. For payroll staff only: in no notice and no audit row.
    pub reason: String,
    pub created_at: Timestamp,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub created_by: Option<EmployeeRef>,
    /// Null while the salary is held.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub released_at: Option<Timestamp>,
    /// `YYYY-MM`, after a plain release: the last month it still applies to (the last month that was sent when it was
    /// released; the month before `from_month` when none was). Null while open and after a cancelled order.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub to_month: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub released_by: Option<EmployeeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub release_reason: Option<String>,
    /// The reference of the court document that cancelled or annulled the order, when the release gave back what was
    /// kept; null otherwise. For payroll staff only: in no notice and no audit row.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub cancel_reference: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryHoldList {
    /// The newest first; at most one is open.
    pub items: Vec<SalaryHold>,
}

/// Hold a part of the salary of one employee from a month on, as a court document orders.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SalaryHoldInput {
    /// `YYYY-MM` (INVALID_FORMAT): the first month that is held. Its run, and every later run of his legal entity, may
    /// not be sent for approval yet (409 MONTH_SENT).
    pub from_month: String,
    /// The lawful ground: COURT_ORDER only (any other value is refused as a bad request).
    pub reason_code: SalaryHoldReasonCode,
    /// The number of the court document, 1–120 characters (REQUIRED, TOO_LONG).
    pub document_reference: String,
    /// NAFAQA (maintenance: the hold takes at most half of the wage) or OTHER (at most a third).
    pub debt_kind: SalaryHoldDebtKind,
    /// The share of the wage due the document orders to keep back a month, 1–10000 basis points (OUT_OF_RANGE).
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 10000))]
    pub share_bp: Option<i32>,
    /// The amount the document orders to keep back a month, halalas, 1–100000000000 (OUT_OF_RANGE). Either this or
    /// `share_bp` (`month_amount` ONE_OF_TWO).
    pub month_amount: Option<Money>,
    /// 10–300 characters (LENGTH).
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SalaryHoldReleaseInput {
    /// 10–300 characters (LENGTH). Also the reason of each correction that gives a held month back.
    pub reason: String,
    /// True only when the court order was cancelled or annulled: what the locked months kept is given back to him.
    /// False (the default): the hold only stops; what it kept stays for the court or the creditor.
    #[serde(default)]
    pub give_back: bool,
    /// With `give_back` only (`cancel_reference` REQUIRED / NOT_ALLOWED): the reference of the court document that
    /// cancelled or annulled the order, 1–120 characters (TOO_LONG).
    pub cancel_reference: Option<String>,
}

/// A held month, its run and what the hold kept back of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryHoldMonth {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    /// Halalas kept back of that payslip.
    pub amount: Money,
}

/// What the release did with every month the hold kept back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryHoldRelease {
    pub hold: SalaryHold,
    /// With `give_back` only (else empty): locked months whose kept part is now a payslip correction of that month,
    /// paid by the next run that covers him (`/v1/payroll/runs/{run_id}/payslips/{employee_id}/corrections`).
    pub given_back: Vec<SalaryHoldMonth>,
    /// Open runs that must be calculated again; then they keep nothing back.
    pub recalculate: Vec<SalaryHoldMonth>,
}

/// How a hold would be ended: as `give_back` false (STOP) or true (GIVE_BACK) of `SalaryHoldReleaseInput`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryHoldReleaseMode {
    /// The hold only stops; what sent or locked months kept stays kept.
    Stop,
    /// The court order was cancelled or annulled: what the locked months kept is given back.
    GiveBack,
}

/// The run that pays what is given back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryHoldNextRun {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
}

/// What ending the hold now would do, by the same rule as the release; nothing is changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryHoldReleasePreview {
    pub hold_id: Uuid,
    pub mode: SalaryHoldReleaseMode,
    /// STOP: `YYYY-MM`, the last month that keeps the hold: the last month in which a run that pays him (his pay group's run,
    /// or one with his payslip) was sent, approved or locked (the month before `from_month` when none was). Null for GIVE_BACK.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub to_month: Option<String>,
    /// `YYYY-MM`: from this month on, no run keeps anything back (STOP: the month after `to_month`; GIVE_BACK:
    /// `from_month`).
    pub stops_from: String,
    /// STOP: the months up to `to_month` the hold kept something back of; that stays for the court or the creditor.
    /// Empty for GIVE_BACK.
    pub kept: Vec<SalaryHoldMonth>,
    /// GIVE_BACK: the locked months whose kept part would become a payslip correction of that month. Empty for STOP.
    pub given_back: Vec<SalaryHoldMonth>,
    /// The sum of `given_back`: what the next run that covers him pays, once (CORRECTION_ADDED per month).
    pub given_back_total: Money,
    /// GIVE_BACK with something given back: the first open run of his legal entity after those months (it pays them
    /// when calculated again); null when there is none yet (then the next run made for him pays them).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub paid_in: Option<SalaryHoldNextRun>,
    /// Open runs of held months that would be marked for a new calculation; then they keep nothing back.
    pub recalculate: Vec<SalaryHoldMonth>,
    /// GIVE_BACK: the month that makes the release refuse now, with the 409 code it would answer (`code`): the first
    /// held month whose run was sent and is not locked yet (HELD_RUN_SENT), else the first locked month whose payslip
    /// cannot take another correction (TOO_MANY_CORRECTIONS). That month is in no other list. Always null for STOP.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub blocked_by: Option<SalaryHoldReleaseBlock>,
}

/// Why a release would be refused now: the 409 `status` code the release answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryHoldReleaseBlockCode {
    /// The run of that month was sent for approval and is not locked yet: lock it first.
    HeldRunSent,
    /// The payslip of that month has the most corrections a payslip may have: nothing more can be given back of it.
    TooManyCorrections,
}

/// A held month that would make the release refuse now, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryHoldReleaseBlock {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    /// Halalas the hold kept back of that payslip.
    pub amount: Money,
    pub code: SalaryHoldReleaseBlockCode,
}

impl SalaryHoldReleaseBlock {
    fn of(month: SalaryHoldMonth, code: SalaryHoldReleaseBlockCode) -> Self {
        SalaryHoldReleaseBlock {
            run_id: month.run_id,
            month: month.month,
            amount: month.amount,
            code,
        }
    }
}

/// Characters of a court document reference.
const MAX_REFERENCE: usize = 120;

fn checked_reference(reference: &str, field: &str) -> Result<String, AppError> {
    let reference = reference.trim();
    if reference.is_empty() {
        Err(invalid(field, "REQUIRED"))
    } else if reference.chars().count() > MAX_REFERENCE {
        Err(invalid(field, "TOO_LONG"))
    } else {
        Ok(reference.to_owned())
    }
}

/// The reference of the cancelling court document: required with `give_back`, refused without it.
fn checked_cancel(input: &SalaryHoldReleaseInput) -> Result<Option<String>, AppError> {
    match (input.give_back, input.cancel_reference.as_deref()) {
        (true, Some(reference)) => checked_reference(reference, "cancel_reference").map(Some),
        (true, None) => Err(invalid("cancel_reference", "REQUIRED")),
        (false, Some(_)) => Err(invalid("cancel_reference", "NOT_ALLOWED")),
        (false, None) => Ok(None),
    }
}

fn checked_reason(reason: &str, field: &str) -> Result<String, AppError> {
    let reason = reason.trim();
    if REASON.contains(&reason.chars().count()) {
        Ok(reason.to_owned())
    } else {
        Err(invalid(field, "LENGTH"))
    }
}

/// The order of a hold: exactly one of a share (1–10000 bp) and an amount.
fn checked_order(
    share_bp: Option<i32>,
    month_amount: Option<Money>,
) -> Result<Allowance, AppError> {
    match (share_bp, month_amount.map(Money::halalas)) {
        (Some(share), None) if (1..=WHOLE_BP).contains(&share) => Ok(Allowance::Share(share)),
        (Some(_), None) => Err(invalid("share_bp", "OUT_OF_RANGE")),
        (None, Some(amount)) if (1..=MAX_AMOUNT).contains(&amount) => Ok(Allowance::Amount(amount)),
        (None, Some(_)) => Err(invalid("month_amount", "OUT_OF_RANGE")),
        _ => Err(invalid("month_amount", "ONE_OF_TWO")),
    }
}

/// What the holds of `employees` order for the month that starts on `month_start`: every hold from that month or
/// before that is still open, or was released after that month was sent (`to_month`); never one whose order was
/// cancelled. A month keeps the hold it was sent with (q779-B1).
pub(crate) async fn orders_of(
    tx: &mut TenantTx,
    employees: &[Uuid],
    month_start: NaiveDate,
) -> Result<std::collections::HashMap<Uuid, HoldOrder>, AppError> {
    let rows: Vec<(Uuid, Option<i64>, Option<i32>, String)> = sqlx::query_as(
        "SELECT employee_id, month_amount, share_bp, debt_kind FROM payroll_salary_holds \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND from_month <= $3 AND cancel_reference IS NULL \
           AND (released_at IS NULL OR $3 <= to_month)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(month_start)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the salary holds of a run"))?;
    rows.into_iter()
        .map(|(employee, amount, share, debt)| {
            let debt = SalaryHoldDebtKind::from_db(&debt).ok_or_else(AppError::internal)?;
            let order = Allowance::new(amount, share);
            Ok((employee, HoldOrder { order, debt }))
        })
        .collect()
}

/// Keeps back of `result` what `order` asks for this month, within the half of the wage due (Art. 93) or what a court
/// `decision` allows, after everything else deducted; within the cap of its debt kind (half or a third, Enforcement
/// Law Art. 26(3), taken of the wage due: never more than the same share of the gross); never more than the net.
/// `own` = the month with the run's own entries only (the wage due, as [`PayslipDeductionLimit`] reads it).
/// [`LIMITED`] when less than ordered is kept.
pub(crate) fn withhold(
    order: HoldOrder,
    own: &Calculated,
    result: &mut Calculated,
    decision: Option<&Allowance>,
) -> Option<&'static str> {
    let limit = PayslipDeductionLimit::of(own, result);
    let ordered = order.order.of(limit.wage_due);
    let room = (limit.most(decision) - limit.taken)
        .min(order.debt.cap(limit.wage_due))
        .max(0);
    let kept = ordered.min(room).min(result.net.max(0));
    if kept > 0 {
        result.add(line(LINE_CODE, LineKind::Deduction, kept));
    }
    (kept < ordered).then_some(LIMITED)
}

async fn holds_of(
    module: &Payroll,
    tx: &mut TenantTx,
    employee_id: Uuid,
    only: Option<Uuid>,
) -> Result<Vec<SalaryHold>, AppError> {
    type Row = (
        Uuid,
        NaiveDate,
        String,
        String,
        String,
        Option<i32>,
        Option<i64>,
        String,
        DateTime<Utc>,
        Uuid,
        Option<DateTime<Utc>>,
        Option<Uuid>,
        Option<String>,
        Option<String>,
        Option<NaiveDate>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, from_month, reason_code, document_reference, debt_kind, share_bp, month_amount, reason, created_at, \
                created_by_membership_id, released_at, released_by_membership_id, release_reason, \
                cancel_reference, to_month FROM payroll_salary_holds \
         WHERE tenant_id = $1 AND employee_id = $2 AND ($3::uuid IS NULL OR id = $3) ORDER BY created_at DESC, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(only)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list salary holds"))?;
    let mut people: Vec<Uuid> = rows.iter().map(|row| row.9).collect();
    people.extend(rows.iter().filter_map(|row| row.11));
    let org = module.attendance.approvals.org.clone();
    let names = org.names(tx, &people).await?;
    rows.into_iter()
        .map(
            |(
                id,
                from,
                code,
                document_reference,
                debt,
                share_bp,
                month_amount,
                reason,
                created_at,
                by,
                released_at,
                released_by,
                release_reason,
                cancel_reference,
                to_month,
            )| {
                Ok(SalaryHold {
                    id,
                    employee_id,
                    from_month: month_of(from),
                    reason_code: SalaryHoldReasonCode::from_db(&code)
                        .ok_or_else(AppError::internal)?,
                    document_reference,
                    debt_kind: SalaryHoldDebtKind::from_db(&debt).ok_or_else(AppError::internal)?,
                    share_bp,
                    month_amount: month_amount.map(Money::from_halalas),
                    reason,
                    created_at: Timestamp::from_datetime(created_at),
                    created_by: names.get(&by).cloned(),
                    released_at: released_at.map(Timestamp::from_datetime),
                    to_month: to_month.map(month_of),
                    released_by: released_by.and_then(|by| names.get(&by).cloned()),
                    release_reason,
                    cancel_reference,
                })
            },
        )
        .collect()
}

async fn one_hold(
    module: &Payroll,
    tx: &mut TenantTx,
    employee_id: Uuid,
    id: Uuid,
) -> Result<SalaryHold, AppError> {
    holds_of(module, tx, employee_id, Some(id))
        .await?
        .into_iter()
        .next()
        .ok_or_else(AppError::not_found)
}

/// The first month of the open hold `hold_id` of the employee: the one read of [`release`] (`lock`: FOR UPDATE, so two
/// releases never both pass) and [`release_preview`] (no lock). 404 unknown hold of this employee (another company's
/// too); 403 `employee_id` OWN_PAYSLIP; 409 `status` ALREADY_RELEASED.
async fn open_hold(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Uuid,
    hold_id: Uuid,
    lock: bool,
) -> Result<NaiveDate, AppError> {
    type Found = (Option<DateTime<Utc>>, NaiveDate);
    let query = if lock {
        sqlx::query_as::<_, Found>(
            "SELECT released_at, from_month FROM payroll_salary_holds WHERE tenant_id = $1 AND id = $2 \
             AND employee_id = $3 FOR UPDATE",
        )
    } else {
        sqlx::query_as::<_, Found>(
            "SELECT released_at, from_month FROM payroll_salary_holds WHERE tenant_id = $1 AND id = $2 \
             AND employee_id = $3",
        )
    };
    let found = query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(hold_id)
        .bind(employee_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find a salary hold"))?;
    let (released, from) = found.ok_or_else(AppError::not_found)?;
    refuse_own(tx, caller, employee_id).await?;
    if released.is_some() {
        return Err(conflict(
            "This hold was released already.",
            "status",
            "ALREADY_RELEASED",
        ));
    }
    Ok(from)
}

/// The legal entity of an employee of this company; 404 otherwise.
async fn legal_entity_of(tx: &mut TenantTx, employee_id: Uuid) -> Result<Uuid, AppError> {
    people::directory::employee_facts(tx, employee_id)
        .await?
        .map(|facts| facts.legal_entity_id)
        .ok_or_else(AppError::not_found)
}

/// Needs `payroll.run.read`. 404 unknown employee (another company's too).
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<SalaryHoldList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    legal_entity_of(&mut tx, employee_id).await?;
    let items = holds_of(module, &mut tx, employee_id, None).await?;
    tx.commit().await?;
    Ok(SalaryHoldList { items })
}

/// Needs `payroll.run.manage`. 400 `from_month` INVALID_FORMAT, `document_reference` REQUIRED / TOO_LONG, `share_bp`
/// OUT_OF_RANGE, `month_amount` ONE_OF_TWO / OUT_OF_RANGE, `reason` LENGTH; 404 unknown employee; 403
/// `employee_id` OWN_PAYSLIP; 409 `employee_id` ALREADY_HELD (release that one first), `from_month` MONTH_SENT (the run
/// of that month or of a later one was sent for approval or locked). Open runs of those months are marked for a new
/// calculation. Audited without the reason.
pub async fn hold(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &SalaryHoldInput,
) -> Result<SalaryHold, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SALARY_HOLD).await?;
    let (from, _) = attendance::report::parse_month(&input.from_month)
        .ok_or_else(|| invalid("from_month", "INVALID_FORMAT"))?;
    let reference = checked_reference(&input.document_reference, "document_reference")?;
    let order = checked_order(input.share_bp, input.month_amount)?;
    let reason = checked_reason(&input.reason, "reason")?;
    let legal_entity = legal_entity_of(&mut tx, employee_id).await?;
    refuse_own(&mut tx, caller, employee_id).await?;
    // Held until the end: none of these runs is sent meanwhile, and each is calculated again before it is sent.
    let before = from
        .checked_sub_days(Days::new(1))
        .ok_or_else(AppError::internal)?;
    for run in lock_later_open(&mut tx, before).await? {
        if run.legal_entity_id == legal_entity {
            mark_stale(&mut tx, &run).await?;
        }
    }
    let sent: Option<NaiveDate> = sqlx::query_scalar(
        "SELECT period_start FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 AND period_start >= $3 \
         AND status NOT IN ('DRAFT', 'CALCULATED') ORDER BY period_start LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity)
    .bind(from)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find a sent run after a month"))?;
    if let Some(sent) = sent {
        return Err(conflict(
            &format!(
                "The payroll run of {} was sent for approval already: hold the salary from a later month.",
                month_of(sent)
            ),
            "from_month",
            "MONTH_SENT",
        ));
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO payroll_salary_holds (tenant_id, employee_id, from_month, reason_code, document_reference, \
         share_bp, month_amount, reason, created_by_membership_id, debt_kind) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
         ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(from)
    .bind(input.reason_code.code())
    .bind(&reference)
    .bind(match order {
        Allowance::Share(share) => Some(share),
        Allowance::Amount(_) => None,
    })
    .bind(match order {
        Allowance::Amount(amount) => Some(amount),
        Allowance::Share(_) => None,
    })
    .bind(&reason)
    .bind(caller.principal.membership_id)
    .bind(input.debt_kind.code())
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("hold a salary"))?;
    let Some(id) = id else {
        return Err(conflict(
            "This employee's salary is held already. Release that hold first.",
            "employee_id",
            "ALREADY_HELD",
        ));
    };
    let created = one_hold(module, &mut tx, employee_id, id).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SALARY_HELD,
            entity_type: "payroll_salary_hold",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "employee_id": employee_id, "from_month": created.from_month, "held": true,
                "reason_code": created.reason_code, "debt_kind": created.debt_kind, "share_bp": created.share_bp,
                "month_amount": created.month_amount,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// The last month from `from` on whose run that pays the employee (T-0250 S1: the run of his pay group in that month, or a
/// run with his payslip) was sent, approved or locked; the month before `from` when there is none. The open runs of those months are held (row locks) until the end of the transaction.
async fn last_sent_month(
    tx: &mut TenantTx,
    employee_id: Uuid,
    from: NaiveDate,
) -> Result<NaiveDate, AppError> {
    let legal_entity = legal_entity_of(tx, employee_id).await?;
    let before = from
        .checked_sub_days(Days::new(1))
        .ok_or_else(AppError::internal)?;
    lock_later_open(tx, before).await?;
    last_sent(tx, employee_id, legal_entity, from).await
}

/// [`last_sent_month`] without the locks.
async fn last_sent(
    tx: &mut TenantTx,
    employee_id: Uuid,
    legal_entity: Uuid,
    from: NaiveDate,
) -> Result<NaiveDate, AppError> {
    let sent: Vec<(NaiveDate, Uuid, bool)> = sqlx::query_as(
        "SELECT r.period_start, r.pay_group_id, EXISTS (SELECT 1 FROM payroll_payslips p WHERE p.tenant_id = r.tenant_id \
           AND p.run_id = r.id AND p.employee_id = $4) \
         FROM payroll_runs r WHERE r.tenant_id = $1 AND r.legal_entity_id = $2 \
         AND r.period_start >= $3 AND r.status NOT IN ('DRAFT', 'CALCULATED') ORDER BY r.period_start DESC, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity)
    .bind(from)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the last sent month of a hold"))?;
    let last = pays_him(tx, employee_id, legal_entity, sent).await?;
    match last {
        Some(last) => Ok(last),
        None => from
            .checked_sub_months(Months::new(1))
            .ok_or_else(AppError::internal),
    }
}

/// The month of the first of `runs` (month, pay group, has his payslip) that pays the employee: his payslip is in it, or
/// it is the run of his pay group in that month (T-0250 S1). Another group's run of the month never pays him.
async fn pays_him(
    tx: &mut TenantTx,
    employee_id: Uuid,
    legal_entity: Uuid,
    runs: Vec<(NaiveDate, Uuid, bool)>,
) -> Result<Option<NaiveDate>, AppError> {
    for (month, group, has_payslip) in runs {
        if has_payslip
            || crate::pay_groups::employee_group_at(tx, employee_id, legal_entity, month).await?
                == group
        {
            return Ok(Some(month));
        }
    }
    Ok(None)
}

/// The runs of the months a hold from `from` kept something back of, with that amount (the SALARY_HELD lines of the
/// payslip), the oldest first.
async fn held_months(
    tx: &mut TenantTx,
    employee_id: Uuid,
    from: NaiveDate,
) -> Result<Vec<(Uuid, i64)>, AppError> {
    sqlx::query_as(
        "SELECT p.run_id, held.amount FROM payroll_payslips p \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         CROSS JOIN LATERAL (SELECT coalesce(sum((l.line->>'amount')::bigint), 0)::bigint AS amount \
                             FROM jsonb_array_elements(p.lines) AS l(line) \
                             WHERE l.line->>'code' = $4 AND l.line->>'kind' = 'DEDUCTION') AS held \
         WHERE p.tenant_id = $1 AND p.employee_id = $2 AND r.period_start >= $3 AND held.amount > 0 \
         ORDER BY r.period_start, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(from)
    .bind(LINE_CODE)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the months of a salary hold"))
}

/// What ending a hold does with one month it kept something back of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MonthFate {
    /// An open run after the months that keep the hold: calculated again, it keeps nothing back.
    Recalculate,
    /// Sent or locked (or open and up to `to_month`): what it kept stays for the court or the creditor.
    Kept,
    /// LOCKED, and the order was cancelled: what it kept comes back as a correction of that month.
    GiveBack,
    /// The order was cancelled, and the run was sent and is not locked yet: the release is refused (HELD_RUN_SENT).
    Blocked,
}

/// The one rule of [`release`] and [`release_preview`]. `to_month`: the last month that keeps the hold (a plain release);
/// None when the order was cancelled (`give_back`).
fn fate(
    status: RunStatus,
    month_start: NaiveDate,
    to_month: Option<NaiveDate>,
    give_back: bool,
) -> MonthFate {
    if give_back && matches!(status, RunStatus::Reviewed | RunStatus::Approved) {
        return MonthFate::Blocked;
    }
    let still_held = to_month.is_some_and(|last| month_start <= last);
    if status.is_open() && !still_held {
        MonthFate::Recalculate
    } else if give_back && status == RunStatus::Locked {
        MonthFate::GiveBack
    } else {
        MonthFate::Kept
    }
}

/// Needs `payroll.run.manage`. 400 `reason` LENGTH, `cancel_reference` REQUIRED / NOT_ALLOWED / TOO_LONG; 404 unknown
/// hold of this employee (another company's too); 403 `employee_id` OWN_PAYSLIP; 409 `status` ALREADY_RELEASED, with
/// `give_back` also HELD_RUN_SENT (a held month was sent for approval and is not locked yet: lock it first) and
/// TOO_MANY_CORRECTIONS. See the module for what happens to each held month. Audited
/// without the reason.
pub async fn release(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    hold_id: Uuid,
    input: &SalaryHoldReleaseInput,
) -> Result<SalaryHoldRelease, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SALARY_HOLD).await?;
    let reason = checked_reason(&input.reason, "reason")?;
    let cancel_reference = checked_cancel(input)?;
    let give_back = cancel_reference.is_some();
    let from = open_hold(&mut tx, caller, employee_id, hold_id, true).await?;
    let before = one_hold(module, &mut tx, employee_id, hold_id).await?;

    // The months it kept something back of, oldest first.
    let rows = held_months(&mut tx, employee_id, from).await?;
    let mut runs = Vec::with_capacity(rows.len());
    for (run_id, amount) in &rows {
        runs.push((lock_status(&mut tx, *run_id).await?, *amount));
    }
    // Only a give-back corrects a month: a sent month that is not locked yet cannot be corrected.
    let sent = runs.iter().find(|(run, _)| {
        fate(run.status, run.period_start.as_naive(), None, give_back) == MonthFate::Blocked
    });
    if let Some((sent, _)) = sent {
        return Err(conflict(
            &format!(
                "The payroll run of {} was sent for approval and is not locked yet. Lock it first.",
                sent.month
            ),
            "status",
            "HELD_RUN_SENT",
        ));
    }
    // Held before the corrections are written: each later run that covers him is calculated again and pays them.
    let first_locked = runs
        .iter()
        .filter(|(run, _)| give_back && run.status == RunStatus::Locked)
        .map(|(run, _)| run.period_start.as_naive())
        .min();
    let later = match first_locked {
        Some(start) => lock_later_open(&mut tx, start).await?,
        None => Vec::new(),
    };
    // A plain release: every month that was sent keeps the hold (q779-B1). The open runs are held first, so none of
    // them is sent while the last sent month is read.
    let to_month = if give_back {
        None
    } else {
        Some(last_sent_month(&mut tx, employee_id, from).await?)
    };
    let by = caller.principal.membership_id;
    let (mut given_back, mut recalculate) = (Vec::new(), Vec::new());
    for (run, amount) in &runs {
        match fate(run.status, run.period_start.as_naive(), to_month, give_back) {
            MonthFate::Recalculate => {
                mark_stale(&mut tx, run).await?;
                recalculate.push(SalaryHoldMonth {
                    run_id: run.id,
                    month: run.month.clone(),
                    amount: Money::from_halalas(*amount),
                });
                continue;
            }
            // What it kept stays for the court or the creditor (a blocked month refused the release above).
            MonthFate::Kept | MonthFate::Blocked => continue,
            MonthFate::GiveBack => {}
        }
        let back = give_back_held(&mut tx, run, employee_id, &reason, by).await?;
        if back > 0 {
            given_back.push(SalaryHoldMonth {
                run_id: run.id,
                month: run.month.clone(),
                amount: Money::from_halalas(back),
            });
        }
    }
    if !given_back.is_empty() {
        for run in &later {
            if covers(&mut tx, run.id, employee_id).await? {
                mark_stale(&mut tx, run).await?;
            }
        }
    }
    sqlx::query(
        "UPDATE payroll_salary_holds SET released_at = now(), released_by_membership_id = $3, release_reason = $4, \
         cancel_reference = $5, to_month = $6 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(hold_id)
    .bind(by)
    .bind(&reason)
    .bind(cancel_reference.as_deref())
    .bind(to_month)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("release a salary hold"))?;
    let hold = one_hold(module, &mut tx, employee_id, hold_id).await?;
    let months =
        |list: &[SalaryHoldMonth]| list.iter().map(|m| m.month.clone()).collect::<Vec<_>>();
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SALARY_RELEASED,
            entity_type: "payroll_salary_hold",
            entity_id: Some(hold_id),
            before: Some(json!({
                "employee_id": employee_id, "from_month": before.from_month, "held": true,
            })),
            after: Some(json!({
                "employee_id": employee_id, "from_month": hold.from_month, "held": false,
                "order_cancelled": give_back, "to_month": hold.to_month, "given_back_months": months(&given_back), "recalculate_months": months(&recalculate),
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(SalaryHoldRelease {
        hold,
        given_back,
        recalculate,
    })
}

/// Needs `payroll.run.manage` (the right to end a hold). What [`release`] would do now with `mode`, read only: no row
/// is locked, marked or written, nothing is audited. 404 unknown hold of this employee (another company's too); 403
/// `employee_id` OWN_PAYSLIP; 409 `status` ALREADY_RELEASED. A refusal the release would answer (HELD_RUN_SENT,
/// TOO_MANY_CORRECTIONS) is a 200 with `blocked_by`. A month sent meanwhile can change the answer: the release
/// itself decides under its locks.
pub async fn release_preview(
    module: &Payroll,
    caller: &Caller<'_>,
    employee_id: Uuid,
    hold_id: Uuid,
    mode: SalaryHoldReleaseMode,
) -> Result<SalaryHoldReleasePreview, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SALARY_HOLD).await?;
    let from = open_hold(&mut tx, caller, employee_id, hold_id, false).await?;
    let give_back = mode == SalaryHoldReleaseMode::GiveBack;
    let legal_entity = legal_entity_of(&mut tx, employee_id).await?;
    let to_month = if give_back {
        None
    } else {
        Some(last_sent(&mut tx, employee_id, legal_entity, from).await?)
    };
    let (mut kept, mut given_back, mut recalculate) = (Vec::new(), Vec::new(), Vec::new());
    // The release refuses a sent month before it writes anything, and a full payslip while it gives back.
    let (mut sent, mut full) = (None, None);
    let mut last_given_back = None;
    for (run_id, amount) in held_months(&mut tx, employee_id, from).await? {
        let run = load(&mut tx, run_id)
            .await?
            .ok_or_else(AppError::internal)?;
        let start = run.period_start.as_naive();
        let mut month = SalaryHoldMonth {
            run_id,
            month: run.month.clone(),
            amount: Money::from_halalas(amount),
        };
        match fate(run.status, start, to_month, give_back) {
            MonthFate::Blocked => {
                sent.get_or_insert(SalaryHoldReleaseBlock::of(
                    month,
                    SalaryHoldReleaseBlockCode::HeldRunSent,
                ));
            }
            MonthFate::Recalculate => recalculate.push(month),
            MonthFate::Kept => kept.push(month),
            MonthFate::GiveBack => {
                let back = held_to_give_back(&mut tx, run_id, employee_id).await?;
                if back.amount > 0 {
                    month.amount = Money::from_halalas(back.amount);
                    if back.too_many {
                        full.get_or_insert(SalaryHoldReleaseBlock::of(
                            month,
                            SalaryHoldReleaseBlockCode::TooManyCorrections,
                        ));
                    } else {
                        given_back.push(month);
                        last_given_back = Some(start);
                    }
                }
            }
        }
    }
    let blocked_by = sent.or(full);
    let given_back_total = given_back.iter().map(|m| m.amount.halalas()).sum::<i64>();
    let paid_in = match last_given_back {
        Some(after) => next_open_run(&mut tx, employee_id, legal_entity, after).await?,
        None => None,
    };
    let stops_from = match to_month {
        Some(last) => last
            .checked_add_months(Months::new(1))
            .ok_or_else(AppError::internal)?,
        None => from,
    };
    tx.commit().await?;
    Ok(SalaryHoldReleasePreview {
        hold_id,
        mode,
        to_month: to_month.map(month_of),
        stops_from: month_of(stops_from),
        kept,
        given_back,
        given_back_total: Money::from_halalas(given_back_total),
        paid_in,
        recalculate,
        blocked_by,
    })
}

/// The first open run of `legal_entity` after the month that starts on `after` that pays the employee (his pay group's
/// run of that month, or one with his payslip; T-0250 S1).
async fn next_open_run(
    tx: &mut TenantTx,
    employee_id: Uuid,
    legal_entity: Uuid,
    after: NaiveDate,
) -> Result<Option<SalaryHoldNextRun>, AppError> {
    let open: Vec<(Uuid, NaiveDate, Uuid, bool)> = sqlx::query_as(
        "SELECT r.id, r.period_start, r.pay_group_id, EXISTS (SELECT 1 FROM payroll_payslips p \
           WHERE p.tenant_id = r.tenant_id AND p.run_id = r.id AND p.employee_id = $4) \
         FROM payroll_runs r WHERE r.tenant_id = $1 AND r.legal_entity_id = $2 \
         AND r.period_start > $3 AND r.status IN ('DRAFT', 'CALCULATED') ORDER BY r.period_start, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity)
    .bind(after)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the next open run"))?;
    for (run_id, start, group, has_payslip) in open {
        if has_payslip
            || crate::pay_groups::employee_group_at(tx, employee_id, legal_entity, start).await?
                == group
        {
            return Ok(Some(SalaryHoldNextRun {
                run_id,
                month: month_of(start),
            }));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn month(gross: i64, deductions: &[(&str, i64)]) -> Calculated {
        let mut result = Calculated {
            lines: vec![line("BASIC", LineKind::Earning, gross)],
            gross,
            deductions: 0,
            net: gross,
            employer: 0,
            insurable_wage: None,
            insurable_commission: None,
            not_taken: 0,
            warnings: Vec::new(),
        };
        for (code, amount) in deductions {
            result.add(line(code, LineKind::Deduction, *amount));
        }
        result
    }

    fn nafaqa(order: Allowance) -> HoldOrder {
        HoldOrder {
            order,
            debt: SalaryHoldDebtKind::Nafaqa,
        }
    }

    fn other(order: Allowance) -> HoldOrder {
        HoldOrder {
            order,
            debt: SalaryHoldDebtKind::Other,
        }
    }

    fn kept(result: &Calculated) -> i64 {
        result
            .lines
            .iter()
            .filter(|l| l.code == LINE_CODE)
            .map(|l| l.amount)
            .sum()
    }

    #[test]
    fn a_share_keeps_only_its_part_and_the_rest_is_paid() {
        let own = month(1_000_000, &[]);
        let mut result = month(1_000_000, &[("GOSI_EMPLOYEE", 97_500)]);
        assert_eq!(
            withhold(nafaqa(Allowance::Share(2_500)), &own, &mut result, None),
            None
        );
        assert_eq!(kept(&result), 250_000);
        assert_eq!(result.net, 1_000_000 - 97_500 - 250_000);
    }

    #[test]
    fn an_amount_is_kept_as_ordered() {
        let own = month(1_000_000, &[]);
        let mut result = month(1_000_000, &[]);
        assert_eq!(
            withhold(nafaqa(Allowance::Amount(120_000)), &own, &mut result, None),
            None
        );
        assert_eq!(kept(&result), 120_000);
        assert_eq!(result.net, 880_000);
    }

    #[test]
    fn never_past_the_half_of_the_wage_due_without_a_court_decision() {
        let own = month(1_000_000, &[]);
        let mut result = month(1_000_000, &[("GOSI_EMPLOYEE", 97_500), ("LOAN", 100_000)]);
        // Half is 500 000; 197 500 is taken already.
        assert_eq!(
            withhold(nafaqa(Allowance::Share(8_000)), &own, &mut result, None),
            Some(LIMITED)
        );
        assert_eq!(kept(&result), 302_500);
        // A court decision that allows 90 % lifts Art. 93, but a maintenance hold still takes at most half.
        let mut result = month(1_000_000, &[("GOSI_EMPLOYEE", 97_500)]);
        let decision = Allowance::Share(9_000);
        assert_eq!(
            withhold(
                nafaqa(Allowance::Share(8_000)),
                &own,
                &mut result,
                Some(&decision)
            ),
            Some(LIMITED)
        );
        assert_eq!(kept(&result), 500_000);
    }

    #[test]
    fn the_debt_kind_caps_the_hold_at_half_for_maintenance_and_a_third_for_other_debts() {
        let own = month(900_000, &[]);
        let mut maintenance = month(900_000, &[]);
        assert_eq!(
            withhold(
                nafaqa(Allowance::Share(5_000)),
                &own,
                &mut maintenance,
                None
            ),
            None
        );
        assert_eq!(kept(&maintenance), 450_000);
        let mut debt = month(900_000, &[]);
        assert_eq!(
            withhold(other(Allowance::Share(5_000)), &own, &mut debt, None),
            Some(LIMITED)
        );
        assert_eq!(kept(&debt), 300_000);
        // Within the third, an amount is kept whole.
        let mut small = month(900_000, &[]);
        assert_eq!(
            withhold(other(Allowance::Amount(200_000)), &own, &mut small, None),
            None
        );
        assert_eq!(kept(&small), 200_000);
    }

    #[test]
    fn nothing_is_kept_when_there_is_no_room_and_the_net_never_goes_below_zero() {
        let own = month(1_000_000, &[]);
        let mut full = month(1_000_000, &[("MANUAL", 600_000)]);
        assert_eq!(
            withhold(nafaqa(Allowance::Amount(10_000)), &own, &mut full, None),
            Some(LIMITED)
        );
        assert_eq!(kept(&full), 0);
        assert!(!full.lines.iter().any(|l| l.code == LINE_CODE));
        let mut small = month(100_000, &[]);
        let decision = Allowance::Share(WHOLE_BP);
        withhold(
            nafaqa(Allowance::Share(WHOLE_BP)),
            &own,
            &mut small,
            Some(&decision),
        );
        assert_eq!(small.net, 0);
    }

    #[test]
    fn ending_a_hold_keeps_sent_months_recalculates_open_ones_and_gives_back_only_locked_ones() {
        use MonthFate::*;
        use RunStatus::*;
        let day = |m| NaiveDate::from_ymd_opt(2026, m, 1).unwrap();
        let october = Some(day(10));
        // STOP up to October: October keeps the hold whatever its state; November is open and calculated again.
        for status in [Calculated, Reviewed, Approved, Locked] {
            assert_eq!(fate(status, day(10), october, false), Kept);
        }
        assert_eq!(fate(Calculated, day(11), october, false), Recalculate);
        assert_eq!(fate(Draft, day(11), october, false), Recalculate);
        // GIVE_BACK: locked months come back, a sent month that is not locked blocks, open ones are calculated again.
        assert_eq!(fate(Locked, day(10), None, true), GiveBack);
        assert_eq!(fate(Reviewed, day(10), None, true), Blocked);
        assert_eq!(fate(Approved, day(10), None, true), Blocked);
        assert_eq!(fate(Calculated, day(10), None, true), Recalculate);
    }

    #[test]
    fn an_order_is_one_share_or_one_amount() {
        let code = |share, amount: Option<i64>| {
            checked_order(share, amount.map(Money::from_halalas))
                .err()
                .and_then(|e| e.details.into_iter().next())
                .map(|f| (f.field, f.code))
        };
        assert_eq!(code(Some(2_500), None), None);
        assert_eq!(code(None, Some(1)), None);
        let one = Some(("month_amount".to_owned(), "ONE_OF_TWO".to_owned()));
        assert_eq!(code(None, None), one);
        assert_eq!(code(Some(2_500), Some(100)), one);
        assert_eq!(
            code(Some(0), None),
            Some(("share_bp".to_owned(), "OUT_OF_RANGE".to_owned()))
        );
        assert_eq!(
            code(Some(10_001), None),
            Some(("share_bp".to_owned(), "OUT_OF_RANGE".to_owned()))
        );
        assert_eq!(
            code(None, Some(0)),
            Some(("month_amount".to_owned(), "OUT_OF_RANGE".to_owned()))
        );
    }
}
