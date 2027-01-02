//! Who was paid from a locked run (card T-0150 slice 1, specs/ux/16-pay-the-month.md): HR records the
//! payment it made, for one person or a chosen group, sees who is still due, and undoes a wrong record.
//! Whether the money arrived is in [`crate::receipts`] (slice 2); an unpaid salary that goes with the next one is
//! in [`crate::carry`] (slice 3).
//!
//! The system RECORDS payments; it never sends money. Nothing here writes into a run or a payslip.
//! - One locked payslip with a net above zero is one whole amount. It has one open row in
//!   `payroll_salary_places`, or none: then it is still due (migration 0056, partial unique index).
//! - Every change locks the runs of its payslips first ([`lock_runs`]), so two people recording the same person
//!   wait for each other: the second one is refused and nothing of his save is stored.
//! - A carried amount stands at one run only ([`Standing`]): it is paid at the later run once that one is locked.
//! - [`moves`] is the one table of what may be done in which status: the server checks it and the
//!   answer lists it (`allowed_actions`).
//! - What is recorded here for people is a transfer too, one per way of payment, as what is paid by block
//!   ([`crate::transfers`]). A salary in a prepared transfer is neither recorded nor carried here (IN_TRANSFER).
//! - Runs locked before migration 0056 are not tracked: nobody in them is shown as unpaid.

use std::collections::{BTreeSet, HashMap, HashSet};

use access::{Caller, Permission};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use jobs::{DomainEvent, EventType};
use kernel::{AppError, CivilDate, ErrorCode, FieldError, Money, Timestamp};
use loans::loans::PayoutMethod;
use loans::run_payout::{PaidPayslip, SalaryPaid};
use people::insights::EmployeeRef;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::carry::SalaryCarryStep;
use crate::group_rights::{GroupRight, holds, may_on_run, on_run};
use crate::payslips::PayslipEmployee;
use crate::receipts;
use crate::runs::{PayrollRun, RunStatus, load, month_start};
use crate::time_locks::LockedMonths;
use crate::wps::SkipReason;
use crate::{Payroll, RUN_MANAGE, RUN_READ, conflict, field_error, invalid, query_failed};

/// Who may record and undo payments: one constant, so that T-0181 can split the right.
pub(crate) const PAYMENT_RECORD: Permission = RUN_MANAGE;

pub const PAYMENT_RECORDED: Action = Action::new("payroll.payment.record");
pub const PAYMENT_UNDONE: Action = Action::new("payroll.payment.undo");
pub const PAYMENT_RECEIVED: Action = Action::new("payroll.payment.received");
pub const PAYMENT_NOT_RECEIVED: Action = Action::new("payroll.payment.not_received");
pub const RECEIPT_UNDONE: Action = Action::new("payroll.payment.receipt_undo");

/// The state change of a record, as the task engine reads it (`tasks::engine::RECORD_STATE_CHANGED`).
const RECORD_STATE_CHANGED: EventType = EventType::from_static("record.state_changed");

/// People one save takes.
pub const MAX_PAYMENTS: usize = 500;
const MAX_REFERENCE: usize = 60;
pub(crate) const MAX_NOTE: usize = 300;
pub(crate) const REASON: std::ops::RangeInclusive<usize> = 10..=300;

// --- statuses and moves -------------------------------------------------------------------------

/// Where the net pay of one locked payslip is. Derived by the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryPaymentStatus {
    /// The net pay is zero or below.
    NothingToPay,
    /// Not paid yet.
    Due,
    /// HR recorded that the money was given or sent.
    HandedOver,
    /// Paid, and the employee confirmed it or HR recorded the sheet he signed.
    Received,
    /// Recorded as paid, but the employee says that nothing arrived.
    NotReceived,
}

/// Who says that the money arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryReceiptVia {
    /// The employee confirmed it himself.
    Employee,
    /// HR recorded the sheet he signed.
    SignedSheet,
}

impl SalaryReceiptVia {
    fn from_db(value: &str) -> Result<Self, sqlx::Error> {
        match value {
            "EMPLOYEE" => Ok(SalaryReceiptVia::Employee),
            "SIGNED_SHEET" => Ok(SalaryReceiptVia::SignedSheet),
            _ => Err(sqlx::Error::Decode("unknown salary receipt".into())),
        }
    }
}

impl SalaryPaymentStatus {
    /// `state` = the open place of the amount, if it has one.
    pub(crate) fn of(payable: bool, state: Option<&str>) -> Result<Self, sqlx::Error> {
        match state {
            Some("HANDED_OVER") => Ok(SalaryPaymentStatus::HandedOver),
            Some("RECEIVED") => Ok(SalaryPaymentStatus::Received),
            Some("NOT_RECEIVED") => Ok(SalaryPaymentStatus::NotReceived),
            // Not paid yet: with which salary it goes is said beside the status.
            Some("CARRIED") => Ok(SalaryPaymentStatus::Due),
            Some(_) => Err(sqlx::Error::Decode("unknown salary place".into())),
            None if payable => Ok(SalaryPaymentStatus::Due),
            None => Ok(SalaryPaymentStatus::NothingToPay),
        }
    }
}

/// What the caller may do with one amount now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryPaymentAction {
    Record,
    Undo,
    /// Record the sheet the employee signed.
    RecordReceipt,
    /// Take the recorded sheet back.
    UndoReceipt,
    /// Pay it together with the next salary (`…/payments/carry`).
    Carry,
    /// Do not pay it with the next salary: it is due in its own month again (`…/payments/carry/undo`).
    UndoCarry,
}

/// Where an amount is, seen from the run whose page is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// A payslip of this run, paid with it.
    Own,
    /// A payslip of this run that goes with a later salary. `fixed`: that run was sent for approval or locked.
    Later { fixed: bool },
    /// A payslip of an earlier month that is paid with this LOCKED run.
    Earlier,
}

/// Every allowed move (spec §4); what is not here is refused.
/// The employee's own answer: [`can_answer`].
const fn moves(
    standing: Standing,
    status: SalaryPaymentStatus,
    via: Option<SalaryReceiptVia>,
) -> &'static [SalaryPaymentAction] {
    if let Standing::Later { fixed } = standing {
        // Paid, and everything after that, only where it is paid: at the later run.
        return match (status, fixed) {
            (SalaryPaymentStatus::Due, false) => &[SalaryPaymentAction::UndoCarry],
            _ => &[],
        };
    }
    match (status, via) {
        (SalaryPaymentStatus::NothingToPay, _) => &[],
        (SalaryPaymentStatus::Due, _) => &[SalaryPaymentAction::Record, SalaryPaymentAction::Carry],
        (SalaryPaymentStatus::HandedOver | SalaryPaymentStatus::NotReceived, _) => &[
            SalaryPaymentAction::Undo,
            SalaryPaymentAction::RecordReceipt,
        ],
        (SalaryPaymentStatus::Received, Some(SalaryReceiptVia::SignedSheet)) => {
            &[SalaryPaymentAction::UndoReceipt]
        }
        // The employee's word is not HR's to take back.
        (SalaryPaymentStatus::Received, _) => &[],
    }
}

/// The employee may say whether the money arrived; also after he said that it did not, and after HR recorded a
/// signed sheet: a wrong sheet must not silence him. Only his own "received" is final.
pub(crate) const fn can_answer(status: SalaryPaymentStatus, via: Option<SalaryReceiptVia>) -> bool {
    matches!(
        (status, via),
        (
            SalaryPaymentStatus::HandedOver | SalaryPaymentStatus::NotReceived,
            _
        ) | (
            SalaryPaymentStatus::Received,
            Some(SalaryReceiptVia::SignedSheet)
        )
    )
}

// --- sums ---------------------------------------------------------------------------------------

/// How far the payment of a locked run is. Calculated, never set by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RunPaymentState {
    /// Locked before payments were recorded in the system: no record, and nothing can be recorded.
    NotTracked,
    /// Nobody is paid yet.
    NotStarted,
    /// Some are paid, somebody is still due or says that nothing arrived.
    Partly,
    /// Nobody is due and nobody says that nothing arrived. Employees who have not answered do not count.
    Done,
}

/// People and the sum of their amounts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunPaymentSum {
    pub people: i64,
    pub amount: Money,
}

impl RunPaymentSum {
    pub(crate) fn add(&mut self, people: i64, amount: i64) {
        self.people += people;
        self.amount = Money::from_halalas(self.amount.halalas() + amount);
    }
}

/// The salaries of earlier months that are paid with a run. Always `to_pay` = `due` + `paid` + `not_received`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunPaymentEarlier {
    pub to_pay: RunPaymentSum,
    pub due: RunPaymentSum,
    pub paid: RunPaymentSum,
    pub not_received: RunPaymentSum,
}

/// The payment of a whole run. Always `to_pay` = `due` + `paid` + `not_received` + `with_later`, and the run's
/// `net_total` = `to_pay` + `below_zero`. `earlier` is in none of them. All zero when `state` is NOT_TRACKED.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunPaymentSummary {
    pub state: RunPaymentState,
    /// Everybody with a net pay above zero.
    pub to_pay: RunPaymentSum,
    /// Not paid yet.
    pub due: RunPaymentSum,
    /// Paid, whether the employee answered or not.
    pub paid: RunPaymentSum,
    /// Recorded as paid, but these employees say that nothing arrived.
    #[serde(default)]
    pub not_received: RunPaymentSum,
    /// How many of the paid have not answered yet, and no signed sheet is recorded.
    #[serde(default)]
    pub awaiting_receipt: i64,
    /// Net pay below zero: nothing is paid, and the system never deducts it later by itself. The amount
    /// is the negative sum.
    pub below_zero: RunPaymentSum,
    /// Salaries of this month that go with a later one, whether they are paid there yet or not. They do not keep
    /// this month open.
    #[serde(default)]
    pub with_later: RunPaymentSum,
    /// Unpaid salaries of earlier months that are paid with this one: apart from all the other numbers, but this
    /// month is DONE only when they are paid too. Two unpaid months of one person count as two.
    #[serde(default)]
    pub earlier: RunPaymentEarlier,
}

/// People of one status: where they stand, the status, how many, their amounts.
type Part = (Standing, SalaryPaymentStatus, i64, i64);

/// The one place that adds up a run: the payments page passes its rows, the list of runs passes the
/// same rows grouped (status, people, amount). Amounts below zero come apart from zero.
fn summarize(tracked: bool, parts: impl IntoIterator<Item = Part>) -> RunPaymentSummary {
    let mut summary = RunPaymentSummary {
        state: RunPaymentState::NotTracked,
        to_pay: RunPaymentSum::default(),
        due: RunPaymentSum::default(),
        paid: RunPaymentSum::default(),
        not_received: RunPaymentSum::default(),
        awaiting_receipt: 0,
        below_zero: RunPaymentSum::default(),
        with_later: RunPaymentSum::default(),
        earlier: RunPaymentEarlier::default(),
    };
    if !tracked {
        return summary;
    }
    for (standing, status, people, amount) in parts {
        match standing {
            Standing::Own => {}
            Standing::Later { .. } => {
                summary.with_later.add(people, amount);
                summary.to_pay.add(people, amount);
                continue;
            }
            Standing::Earlier => {
                let earlier = &mut summary.earlier;
                match status {
                    // Nothing to pay is never carried.
                    SalaryPaymentStatus::NothingToPay => continue,
                    SalaryPaymentStatus::Due => earlier.due.add(people, amount),
                    SalaryPaymentStatus::HandedOver | SalaryPaymentStatus::Received => {
                        earlier.paid.add(people, amount);
                    }
                    SalaryPaymentStatus::NotReceived => earlier.not_received.add(people, amount),
                }
                earlier.to_pay.add(people, amount);
                continue;
            }
        }
        match status {
            SalaryPaymentStatus::NothingToPay => {
                if amount < 0 {
                    summary.below_zero.add(people, amount);
                }
                continue;
            }
            SalaryPaymentStatus::Due => summary.due.add(people, amount),
            SalaryPaymentStatus::HandedOver => {
                summary.paid.add(people, amount);
                summary.awaiting_receipt += people;
            }
            SalaryPaymentStatus::Received => summary.paid.add(people, amount),
            SalaryPaymentStatus::NotReceived => summary.not_received.add(people, amount),
        }
        summary.to_pay.add(people, amount);
    }
    let earlier = &summary.earlier;
    let denied = summary.not_received.people + earlier.not_received.people;
    let recorded = summary.paid.people + earlier.paid.people + denied;
    summary.state = if summary.due.people + earlier.due.people + denied == 0 {
        RunPaymentState::Done
    } else if recorded == 0 {
        RunPaymentState::NotStarted
    } else {
        RunPaymentState::Partly
    };
    summary
}

/// The sums of a tracked run from the rows of [`amounts_of`].
pub(crate) fn summary_of(amounts: &[Amount]) -> RunPaymentSummary {
    summarize(
        true,
        amounts.iter().map(|a| (a.standing, a.status, 1, a.net)),
    )
}

/// Fills [`PayrollRun::payment`] of the LOCKED runs among `runs`.
pub(crate) async fn fill_summaries(
    tx: &mut TenantTx,
    runs: &mut [PayrollRun],
) -> Result<(), AppError> {
    let locked: Vec<Uuid> = runs
        .iter()
        .filter(|run| run.status == RunStatus::Locked)
        .map(|run| run.id)
        .collect();
    if locked.is_empty() {
        return Ok(());
    }
    type Group = (Uuid, bool, Option<String>, Option<bool>, bool, i64, i64);
    let groups: Vec<Group> = sqlx::query_as(
        "SELECT r.id, r.payments_tracked, s.state, p.net_amount > 0 AS payable, \
                (s.state = 'CARRIED' OR s.home_run_id IS NOT NULL) IS TRUE AS goes_later, count(p.id) AS people, COALESCE(sum(p.net_amount), 0)::bigint AS amount \
         FROM payroll_runs r \
         LEFT JOIN payroll_payslips p ON r.payments_tracked AND p.tenant_id = r.tenant_id AND p.run_id = r.id \
         LEFT JOIN payroll_salary_places s ON s.tenant_id = p.tenant_id AND s.run_id = p.run_id \
                AND s.employee_id = p.employee_id AND s.closed_at IS NULL \
         WHERE r.tenant_id = $1 AND r.id = ANY($2) \
         GROUP BY r.id, r.payments_tracked, s.state, p.net_amount > 0, p.net_amount < 0, goes_later",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&locked)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("sum the payments of runs"))?;
    let mut tracked: HashMap<Uuid, bool> = HashMap::new();
    let mut parts: HashMap<Uuid, Vec<Part>> = HashMap::new();
    for (run, is_tracked, state, payable, goes_later, people, amount) in groups {
        tracked.insert(run, is_tracked);
        let status = SalaryPaymentStatus::of(payable == Some(true), state.as_deref())
            .map_err(query_failed("decode the payments of runs"))?;
        let standing = if goes_later {
            Standing::Later { fixed: true }
        } else {
            Standing::Own
        };
        let part = (standing, status, people, amount);
        parts.entry(run).or_default().push(part);
    }
    let earlier: Vec<(Uuid, String, i64, i64)> = sqlx::query_as(
        "SELECT home_run_id, state, count(*), COALESCE(sum(amount), 0)::bigint FROM payroll_salary_places \
         WHERE tenant_id = $1 AND home_run_id = ANY($2) AND closed_at IS NULL GROUP BY home_run_id, state",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&locked)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("sum the earlier salaries of runs"))?;
    for (run, state, people, amount) in earlier {
        let status = SalaryPaymentStatus::of(true, Some(&state))
            .map_err(query_failed("decode the earlier salaries of runs"))?;
        let part = (Standing::Earlier, status, people, amount);
        parts.entry(run).or_default().push(part);
    }
    for run in runs {
        if let Some(is_tracked) = tracked.get(&run.id) {
            let parts = parts.remove(&run.id).unwrap_or_default();
            run.payment = Some(summarize(*is_tracked, parts));
        }
    }
    Ok(())
}

// --- what is shown ------------------------------------------------------------------------------

/// A recorded payment. For HR only: the employee sees PayslipPayment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryPayment {
    pub paid_on: CivilDate,
    pub method: PayoutMethod,
    /// The transfer or cheque number.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reference: Option<String>,
    /// Why it was not paid through a bank.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub method_reason: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    pub recorded_at: Timestamp,
    pub recorded_by_membership_id: Uuid,
    /// The person behind it; null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub recorded_by: Option<EmployeeRef>,
}

/// The last answer to a payment: the money arrived, or it did not. For HR only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryReceipt {
    /// Who says that it arrived; null when the employee says it did not.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub via: Option<SalaryReceiptVia>,
    /// SIGNED_SHEET: the day he signed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub received_on: Option<CivilDate>,
    /// What the employee wrote with "not received".
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    pub at: Timestamp,
    pub by_membership_id: Uuid,
    /// The employee himself, or who recorded the sheet; null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub by: Option<EmployeeRef>,
}

/// The salary of a later month that this one is paid with. Not part of that net pay: no insurance, limit or
/// deduction is calculated on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryCarry {
    /// The later run; null while the employee's pay group has no open one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub run_id: Option<Uuid>,
    /// Its month, `YYYY-MM`; null with `run_id`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub month: Option<String>,
    /// That run was sent for approval or locked: this is no longer taken back, and once it is locked the salary is
    /// paid on the payments page of that run.
    pub fixed: bool,
}

/// One person of a run and where his net pay is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunPaymentItem {
    pub payslip_id: Uuid,
    /// As in the payslip list of the run.
    pub employee: PayslipEmployee,
    /// The whole net pay of the locked payslip. Never split or changed.
    pub amount: Money,
    pub status: SalaryPaymentStatus,
    /// Send it back as `expected_version`. 0 = nothing was ever recorded; grows with every change.
    pub version: i32,
    /// DUE only: since when, that is since the lock or since the last undo.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub due_since: Option<Timestamp>,
    /// HANDED_OVER, RECEIVED, NOT_RECEIVED.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payment: Option<SalaryPayment>,
    /// RECEIVED, NOT_RECEIVED; null for the others.
    #[serde(default)]
    pub receipt: Option<SalaryReceipt>,
    /// He can answer himself. False: no user, or it is closed; record the signed sheet.
    #[serde(default)]
    pub has_login: bool,
    /// What the caller may do now; empty for a reader, for his own salary and when there is nothing to do.
    pub allowed_actions: Vec<SalaryPaymentAction>,
    /// The caller's own salary: somebody else records it.
    pub is_own: bool,
    /// The run of this payslip: for a row of `earlier` not the run that was asked for.
    #[serde(default)]
    pub run_id: Uuid,
    /// The month of this payslip, `YYYY-MM`.
    #[serde(default)]
    pub month: String,
    /// It goes with a later salary; null = it is paid in its own month. With DUE it is not paid yet.
    #[serde(default)]
    pub carried: Option<SalaryCarry>,
    /// The live transfer that has it (T-0261). With DUE it is prepared: `allowed_actions` has neither RECORD nor CARRY. Always sent.
    #[serde(default)]
    pub transfer_id: Option<Uuid>,
}

/// The payments of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunPayments {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    /// Always of the whole run: the sums of the rows of the full list.
    pub summary: RunPaymentSummary,
    /// By employee code. The full list: everybody in the run, not in pages. After a change: the
    /// changed people. Empty when `summary.state` is NOT_TRACKED.
    pub items: Vec<RunPaymentItem>,
    /// Unpaid salaries of earlier months that are paid with this one, by employee code. Record them here, in the same
    /// save as `items` or apart: each has its own payslip and version. After a change: the changed ones.
    #[serde(default)]
    pub earlier: Vec<RunPaymentItem>,
    /// How a salary may be paid now (Art. 90): BANK_TRANSFER, and CASH with a recorded exemption. Payments recorded
    /// before keep their method.
    #[serde(default)]
    pub methods: Vec<PayoutMethod>,
}

/// An unpaid salary of an earlier month that is paid together with this one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipEarlierSalary {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub amount: Money,
}

/// How this company may pay a salary (T-0229).
async fn offered_methods(tx: &mut TenantTx) -> Result<Vec<PayoutMethod>, AppError> {
    let mut methods = vec![PayoutMethod::BankTransfer];
    if tenancy::settings::pays_wages_in_cash(tx).await? {
        methods.push(PayoutMethod::Cash);
    }
    Ok(methods)
}

/// 400 `method` for a new payment in another way. Cash handed out without the exemption, or a cheque, is a listed
/// violation: the money then goes through the bank.
async fn check_method(tx: &mut TenantTx, method: PayoutMethod) -> Result<(), AppError> {
    if offered_methods(tx).await?.contains(&method) {
        return Ok(());
    }
    Err(invalid(
        "method",
        if method == PayoutMethod::Cash {
            "CASH_NOT_EXEMPT"
        } else {
            "NOT_OFFERED"
        },
    ))
}

/// What the owner of a payslip may know about its payment (also shown to HR beside the payslip).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipPayment {
    pub status: SalaryPaymentStatus,
    /// Null for DUE and NOTHING_TO_PAY.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub paid_on: Option<CivilDate>,
    /// Null for DUE and NOTHING_TO_PAY.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub method: Option<PayoutMethod>,
    /// RECEIVED: the employee himself, or the sheet he signed; null for the others.
    #[serde(default)]
    pub receipt_via: Option<SalaryReceiptVia>,
    /// The employee may say now whether the money arrived (`POST /v1/me/payslips/{run_id}/receipt`). With RECEIVED (HR
    /// recorded a signed sheet) the one answer left is NOT_RECEIVED.
    #[serde(default)]
    pub can_answer: bool,
    /// Sent back with the answer as `expected_version`.
    #[serde(default)]
    pub version: i32,
    /// It goes with a later salary; null = it is paid in its own month.
    #[serde(default)]
    pub carried: Option<SalaryCarry>,
    /// Unpaid salaries of earlier months that are handed over with this one, as they were when this run was locked:
    /// under the net pay and not part of it.
    #[serde(default)]
    pub earlier: Vec<PayslipEarlierSalary>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryPaymentEventKind {
    Recorded,
    Undone,
    /// By the employee himself, or with `received_on` by HR from the signed sheet.
    Received,
    /// By the employee himself.
    NotReceived,
    /// The recorded sheet was taken back.
    ReceiptUndone,
}

impl SalaryPaymentEventKind {
    const fn db_value(self) -> &'static str {
        match self {
            SalaryPaymentEventKind::Recorded => "RECORDED",
            SalaryPaymentEventKind::Undone => "UNDONE",
            SalaryPaymentEventKind::Received => "RECEIVED",
            SalaryPaymentEventKind::NotReceived => "NOT_RECEIVED",
            SalaryPaymentEventKind::ReceiptUndone => "RECEIPT_UNDONE",
        }
    }

    fn from_db(value: &str) -> Result<Self, sqlx::Error> {
        match value {
            "RECORDED" => Ok(SalaryPaymentEventKind::Recorded),
            "UNDONE" => Ok(SalaryPaymentEventKind::Undone),
            "RECEIVED" => Ok(SalaryPaymentEventKind::Received),
            "NOT_RECEIVED" => Ok(SalaryPaymentEventKind::NotReceived),
            "RECEIPT_UNDONE" => Ok(SalaryPaymentEventKind::ReceiptUndone),
            _ => Err(sqlx::Error::Decode("unknown payment event".into())),
        }
    }
}

/// One step in the payment of a payslip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryPaymentEvent {
    pub kind: SalaryPaymentEventKind,
    pub at: Timestamp,
    pub by_membership_id: Uuid,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub by: Option<EmployeeRef>,
    /// UNDONE, RECEIPT_UNDONE: why.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    /// RECEIVED from a signed sheet: the day he signed.
    #[serde(default)]
    pub received_on: Option<CivilDate>,
    /// NOT_RECEIVED: what the employee wrote.
    #[serde(default)]
    pub note: Option<String>,
    /// The payment the step is about.
    pub payment: SalaryPayment,
}

/// The payment of one payslip with everything that happened to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryPaymentHistory {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    /// The amount became payable here.
    pub locked_at: Timestamp,
    /// Now, as in the list of the run.
    pub item: RunPaymentItem,
    /// Newest first.
    pub events: Vec<SalaryPaymentEvent>,
    /// The steps that put it with a later salary or took it back, newest first. Sort them between `events` by `at`.
    #[serde(default)]
    pub carry_steps: Vec<SalaryCarryStep>,
}

// --- what is sent -------------------------------------------------------------------------------

/// One amount of a change, as the caller saw it.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SalaryPaymentTarget {
    /// A payslip of this run, or of a row of `earlier` in its payments.
    pub payslip_id: Uuid,
    /// `version` of the row on the screen.
    pub expected_version: i32,
}

/// One payment, or the same payment for several people: one date, one method, one reference. The money was
/// given or sent BEFORE this is saved; the system sends nothing. Refusals name the person as
/// `payslips[n]`, and then nothing is stored: 400 OWN_SALARY, NOT_IN_RUN, DUPLICATE; 409 ALREADY_PAID,
/// NOTHING_TO_PAY, CARRIED (it goes with a later salary), IN_TRANSFER (a prepared transfer has it, T-0261), STALE (the row
/// changed since it was read). 400 `payslips`
/// REQUIRED (an empty list) or TOO_MANY.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SalaryPaymentInput {
    /// 1–500 people.
    pub payslips: Vec<SalaryPaymentTarget>,
    /// From the first day of the salary month (DATE_BEFORE_MONTH) to today in Saudi Arabia (FUTURE_DATE).
    pub paid_on: CivilDate,
    /// One of `methods` of the run's payments, else 400 `method`: CHEQUE is NOT_OFFERED, CASH is CASH_NOT_EXEMPT while the
    /// company has not recorded the exemption from paying wages through a bank (settings
    /// `payroll.cash_exemption_reference` and `payroll.cash_exemption_date`, T-0229).
    pub method: PayoutMethod,
    /// The transfer or cheque number, up to 60 characters (TOO_LONG). Required unless CASH
    /// (REFERENCE_REQUIRED). The bank's batch number is enough for everybody.
    pub reference: Option<String>,
    /// Why not through a bank, 10–300 characters (LENGTH). Required for CASH and CHEQUE
    /// (METHOD_REASON_REQUIRED), refused for BANK_TRANSFER (NOT_ALLOWED). HR only.
    pub method_reason: Option<String>,
    /// Up to 300 characters (TOO_LONG). HR only.
    pub note: Option<String>,
    /// A UUID made once per opened form and sent again with every retry: the payment is stored once, and a
    /// repeat answers with the rows as they are now. With other content: 409 `idempotency_key` KEY_REUSED.
    pub idempotency_key: Uuid,
}

/// Takes recorded payments back: the amounts are due again and the history keeps both steps. It brings
/// no money back. Refusals as in SalaryPaymentInput; 409 STALE also when nothing is recorded any more, 409
/// RECEIVED_BY_EMPLOYEE when he confirmed it himself, RECEIPT_RECORDED when a signed sheet must be taken back first,
/// LOAN_REPAID when a loan paid out with this salary is repaid already or a run that was sent or locked deducts from it.
/// Any other loan on it waits for its payment again (T-0279 S5).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SalaryPaymentUndoInput {
    /// 1–500 people.
    pub payslips: Vec<SalaryPaymentTarget>,
    /// 10–300 characters (LENGTH). HR only.
    pub reason: String,
    /// As in SalaryPaymentInput.
    pub idempotency_key: Uuid,
}

/// The payment fields of a save, checked and trimmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PaymentFields {
    pub(crate) paid_on: NaiveDate,
    method: PayoutMethod,
    reference: Option<String>,
    method_reason: Option<String>,
    note: Option<String>,
}

impl PaymentFields {
    /// How a whole transfer is paid: the reason stands where a reader of one payment looks for it.
    pub(crate) fn of_transfer(
        in_cash: bool,
        paid_on: NaiveDate,
        reference: Option<String>,
        reason: String,
    ) -> Self {
        let (method_reason, note) = if in_cash {
            (Some(reason), None)
        } else {
            (None, Some(reason))
        };
        PaymentFields {
            paid_on,
            method: if in_cash {
                PayoutMethod::Cash
            } else {
                PayoutMethod::BankTransfer
            },
            reference,
            method_reason,
            note,
        }
    }

    pub(crate) fn reference(&self) -> Option<&str> {
        self.reference.as_deref()
    }

    pub(crate) fn method_reason(&self) -> Option<&str> {
        self.method_reason.as_deref()
    }

    pub(crate) const fn method(&self) -> PayoutMethod {
        self.method
    }
}

pub(crate) fn trimmed(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn check_payment(
    input: &SalaryPaymentInput,
    today: NaiveDate,
    month_start: NaiveDate,
) -> Result<PaymentFields, AppError> {
    let mut problems = Vec::new();
    let paid_on = input.paid_on.as_naive();
    if paid_on > today {
        problems.push(field_error("paid_on", "FUTURE_DATE"));
    } else if paid_on < month_start {
        problems.push(field_error("paid_on", "DATE_BEFORE_MONTH"));
    }
    let reference = trimmed(input.reference.as_deref());
    match &reference {
        Some(text) if text.chars().count() > MAX_REFERENCE => {
            problems.push(field_error("reference", "TOO_LONG"));
        }
        None if input.method != PayoutMethod::Cash => {
            problems.push(field_error("reference", "REFERENCE_REQUIRED"));
        }
        _ => {}
    }
    let method_reason = trimmed(input.method_reason.as_deref());
    match (&method_reason, input.method) {
        (Some(_), PayoutMethod::BankTransfer) => {
            problems.push(field_error("method_reason", "NOT_ALLOWED"));
        }
        (None, PayoutMethod::Cash | PayoutMethod::Cheque) => {
            problems.push(field_error("method_reason", "METHOD_REASON_REQUIRED"));
        }
        (Some(text), _) if !REASON.contains(&text.chars().count()) => {
            problems.push(field_error("method_reason", "LENGTH"));
        }
        _ => {}
    }
    let note = trimmed(input.note.as_deref());
    if note.as_ref().is_some_and(|n| n.chars().count() > MAX_NOTE) {
        problems.push(field_error("note", "TOO_LONG"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    Ok(PaymentFields {
        paid_on,
        method: input.method,
        reference,
        method_reason,
        note,
    })
}

pub(crate) fn check_targets(targets: &[SalaryPaymentTarget]) -> Result<(), AppError> {
    check_targets_up_to(targets, MAX_PAYMENTS)
}

pub(crate) fn check_targets_up_to(
    targets: &[SalaryPaymentTarget],
    most: usize,
) -> Result<(), AppError> {
    if targets.is_empty() {
        return Err(invalid("payslips", "REQUIRED"));
    }
    if targets.len() > most {
        return Err(invalid("payslips", "TOO_MANY"));
    }
    let mut seen = BTreeSet::new();
    let repeated: Vec<FieldError> = targets
        .iter()
        .enumerate()
        .filter(|(_, target)| !seen.insert(target.payslip_id))
        .map(|(index, _)| field_error(format!("payslips[{index}]"), "DUPLICATE"))
        .collect();
    if repeated.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(repeated))
    }
}

// --- rows ---------------------------------------------------------------------------------------

/// A payment as stored, its recorder not yet named.
pub(crate) struct StoredPayment {
    pub(crate) fields: PaymentFields,
    recorded_by: Uuid,
    recorded_at: DateTime<Utc>,
}

impl StoredPayment {
    fn show(self, names: &HashMap<Uuid, EmployeeRef>) -> SalaryPayment {
        SalaryPayment {
            paid_on: CivilDate::from_naive(self.fields.paid_on),
            method: self.fields.method,
            reference: self.fields.reference,
            method_reason: self.fields.method_reason,
            note: self.fields.note,
            recorded_at: Timestamp::from_datetime(self.recorded_at),
            recorded_by_membership_id: self.recorded_by,
            recorded_by: names.get(&self.recorded_by).cloned(),
        }
    }
}

/// An answer as stored, its author not yet named.
struct StoredAnswer {
    received_on: Option<NaiveDate>,
    note: Option<String>,
    at: DateTime<Utc>,
    by: Uuid,
}

/// The later run an amount goes with: the one it was sent with, else the earliest later run that is open.
struct Home {
    run_id: Uuid,
    month: String,
    status: RunStatus,
}

/// One payslip of a tracked run and its open place.
pub(crate) struct Amount {
    /// The run of the payslip.
    pub(crate) run_id: Uuid,
    /// `YYYY-MM` of that run.
    pub(crate) month: String,
    /// When that run was locked.
    locked_at: Option<DateTime<Utc>>,
    /// Seen from the run that was asked for.
    standing: Standing,
    /// Not paid yet, and it goes with a later salary.
    pub(crate) waits: bool,
    home: Option<Home>,
    pub(crate) payslip_id: Uuid,
    pub(crate) employee_id: Uuid,
    net: i64,
    pub(crate) status: SalaryPaymentStatus,
    pub(crate) via: Option<SalaryReceiptVia>,
    pub(crate) version: i32,
    /// The last event of the amount.
    changed_at: Option<DateTime<Utc>>,
    pub(crate) place_id: Option<Uuid>,
    pub(crate) payment: Option<StoredPayment>,
    answer: Option<StoredAnswer>,
    /// He said of the open place that nothing arrived, whatever was recorded since.
    pub(crate) denied: bool,
    /// When he last said so of this payslip, also of a payment that was undone since.
    pub(crate) denied_at: Option<DateTime<Utc>>,
    /// The live transfer that has it.
    pub(crate) transfer_id: Option<Uuid>,
}

fn method_from_db(value: &str) -> Result<PayoutMethod, sqlx::Error> {
    PayoutMethod::from_db(value).ok_or_else(|| sqlx::Error::Decode("unknown payment method".into()))
}

fn to_fields(row: &sqlx::postgres::PgRow) -> Result<PaymentFields, sqlx::Error> {
    let method: String = row.try_get("method")?;
    Ok(PaymentFields {
        paid_on: row.try_get("paid_on")?,
        method: method_from_db(&method)?,
        reference: row.try_get("reference")?,
        method_reason: row.try_get("method_reason")?,
        note: row.try_get("note")?,
    })
}

fn to_stored(row: &sqlx::postgres::PgRow) -> Result<StoredPayment, sqlx::Error> {
    Ok(StoredPayment {
        fields: to_fields(row)?,
        recorded_by: row.try_get("recorded_by")?,
        recorded_at: row.try_get("recorded_at")?,
    })
}

fn to_answer(row: &sqlx::postgres::PgRow) -> Result<StoredAnswer, sqlx::Error> {
    Ok(StoredAnswer {
        received_on: row.try_get("received_on")?,
        note: row.try_get("answer_note")?,
        at: row.try_get("answered_at")?,
        by: row.try_get("answered_by")?,
    })
}

impl Amount {
    pub(crate) const fn net(&self) -> i64 {
        self.net
    }

    /// It is paid at another run than the one that was asked for.
    pub(crate) const fn goes_later(&self) -> bool {
        matches!(self.standing, Standing::Later { .. })
    }

    /// A prepared transfer has it: only that transfer pays it or lets it go.
    pub(crate) fn held(&self) -> bool {
        self.transfer_id.is_some() && self.status == SalaryPaymentStatus::Due
    }

    /// The later run it goes with or was paid with.
    pub(crate) fn home_run(&self) -> Option<Uuid> {
        self.home.as_ref().map(|home| home.run_id)
    }
}

fn carry_of(waits: bool, home: Option<&Home>) -> Option<SalaryCarry> {
    (waits || home.is_some()).then(|| SalaryCarry {
        run_id: home.map(|home| home.run_id),
        month: home.map(|home| home.month.clone()),
        fixed: home.is_some_and(|home| !home.status.is_open()),
    })
}

/// The later run `h` of a payslip's open place `s`; `r` is the payslip's own run. An untied carried salary goes with
/// the next open run that pays the employee: the run of his own pay group in its month (q852-1).
macro_rules! home_join {
    () => {
        concat!(
            " LEFT JOIN payroll_runs h ON h.tenant_id = s.tenant_id AND h.id = COALESCE(s.home_run_id, \
            CASE WHEN s.state = 'CARRIED' THEN (SELECT n.id FROM payroll_runs n WHERE n.tenant_id = r.tenant_id \
              AND n.legal_entity_id = r.legal_entity_id AND n.period_start > r.period_start \
              AND n.status IN ('DRAFT', 'CALCULATED') AND",
            crate::pay_groups::run_pays!("n", "s.employee_id"),
            "ORDER BY n.period_start LIMIT 1) END) "
        )
    };
}

pub(crate) use home_join;

/// `YYYY-MM` of a month's first day.
pub(crate) fn month_of(start: NaiveDate) -> String {
    format!("{:04}-{:02}", start.year(), start.month())
}

fn to_home(row: &sqlx::postgres::PgRow) -> Result<Option<Home>, sqlx::Error> {
    let Some(run_id) = row.try_get::<Option<Uuid>, _>("home_id")? else {
        return Ok(None);
    };
    let status: String = row.try_get("home_status")?;
    Ok(Some(Home {
        run_id,
        month: month_of(row.try_get("home_start")?),
        status: RunStatus::from_db(&status)
            .ok_or_else(|| sqlx::Error::Decode("unknown run status".into()))?,
    }))
}

/// `asked` = the run whose page it is.
fn to_amount(row: &sqlx::postgres::PgRow, asked: Uuid) -> Result<Amount, sqlx::Error> {
    let net: i64 = row.try_get("net_amount")?;
    let state: Option<String> = row.try_get("state")?;
    let status = SalaryPaymentStatus::of(net > 0, state.as_deref())?;
    let via: Option<String> = row.try_get("receipt_via")?;
    let answered = matches!(
        status,
        SalaryPaymentStatus::Received | SalaryPaymentStatus::NotReceived
    );
    let run_id: Uuid = row.try_get("run_id")?;
    let home = to_home(row)?;
    let waits = state.as_deref() == Some("CARRIED");
    let standing = if run_id != asked {
        Standing::Earlier
    } else if waits || home.is_some() {
        Standing::Later {
            fixed: home.as_ref().is_some_and(|home| !home.status.is_open()),
        }
    } else {
        Standing::Own
    };
    Ok(Amount {
        run_id,
        month: month_of(row.try_get("period_start")?),
        locked_at: row.try_get("locked_at")?,
        standing,
        waits,
        home,
        payslip_id: row.try_get("payslip_id")?,
        employee_id: row.try_get("employee_id")?,
        net,
        status,
        via: via.as_deref().map(SalaryReceiptVia::from_db).transpose()?,
        version: row.try_get("version")?,
        changed_at: row.try_get("changed_at")?,
        place_id: row.try_get("place_id")?,
        payment: if state.is_some() && !waits {
            Some(to_stored(row)?)
        } else {
            None
        },
        answer: if answered {
            Some(to_answer(row)?)
        } else {
            None
        },
        denied: row.try_get("denied")?,
        denied_at: row.try_get("denied_at")?,
        transfer_id: row.try_get("transfer_id")?,
    })
}

/// The amounts of a LOCKED run and those of earlier months that are paid with it, by employee code. With
/// `employee_id`: only his payslip of this run.
pub(crate) async fn amounts_of(
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_id: Option<Uuid>,
) -> Result<Vec<Amount>, AppError> {
    let rows = sqlx::query(
        concat!("SELECT p.id AS payslip_id, p.run_id, r.period_start, r.locked_at, h.id AS home_id, \
                h.period_start AS home_start, h.status AS home_status, \
                p.employee_id, p.net_amount, s.id AS place_id, s.state, s.paid_on, s.method, \
                s.reference, s.method_reason, s.note, rec.by_membership_id AS recorded_by, rec.at AS recorded_at, \
                COALESCE(newest.seq, 0) AS version, newest.at AS changed_at, s.receipt_via, \
                answer.received_on, answer.note AS answer_note, answer.at AS answered_at, \
                answer.by_membership_id AS answered_by, \
                EXISTS (SELECT 1 FROM payroll_payment_events d WHERE d.tenant_id = s.tenant_id AND d.run_id = s.run_id \
                    AND d.employee_id = s.employee_id AND d.place_id = s.id AND d.kind = 'NOT_RECEIVED') AS denied, \
                (SELECT max(d.at) FROM payroll_payment_events d WHERE d.tenant_id = p.tenant_id AND d.run_id = p.run_id \
                    AND d.employee_id = p.employee_id AND d.kind = 'NOT_RECEIVED') AS denied_at, \
                member.transfer_id \
         FROM (SELECT id FROM payroll_payslips \
                WHERE tenant_id = $1 AND run_id = $2 AND ($3::uuid IS NULL OR employee_id = $3) \
               UNION SELECT e.id FROM payroll_salary_places c \
                JOIN payroll_payslips e ON e.tenant_id = c.tenant_id AND e.run_id = c.run_id \
                 AND e.employee_id = c.employee_id \
                WHERE c.tenant_id = $1 AND c.home_run_id = $2 AND c.closed_at IS NULL AND $3::uuid IS NULL) asked \
         JOIN payroll_payslips p ON p.tenant_id = $1 AND p.id = asked.id \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         LEFT JOIN payroll_salary_places s ON s.tenant_id = p.tenant_id AND s.run_id = p.run_id \
                AND s.employee_id = p.employee_id AND s.closed_at IS NULL", home_join!(),
         "LEFT JOIN payroll_transfer_people member ON member.tenant_id = p.tenant_id AND member.run_id = p.run_id \
                AND member.employee_id = p.employee_id AND member.closed_at IS NULL \
         LEFT JOIN payroll_payment_events rec ON rec.tenant_id = s.tenant_id AND rec.run_id = s.run_id \
                AND rec.employee_id = s.employee_id AND rec.place_id = s.id AND rec.kind = 'RECORDED' \
         LEFT JOIN LATERAL (SELECT e.seq, e.at FROM payroll_payment_events e \
                             WHERE e.tenant_id = p.tenant_id AND e.run_id = p.run_id AND e.employee_id = p.employee_id \
                             ORDER BY e.seq DESC LIMIT 1) newest ON true \
         LEFT JOIN LATERAL (SELECT e.received_on, e.note, e.at, e.by_membership_id FROM payroll_payment_events e \
                             WHERE e.tenant_id = s.tenant_id AND e.run_id = s.run_id AND e.employee_id = s.employee_id \
                               AND e.place_id = s.id AND e.kind = s.state \
                             ORDER BY e.seq DESC LIMIT 1) answer ON true \
         ORDER BY p.employee_code, r.period_start, p.id"),
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the payments of a run"))?;
    rows.iter()
        .map(|row| to_amount(row, run_id))
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode the payments of a run"))
}

/// The caller's own employee record and whether he may record payments.
struct Viewer {
    own: Option<Uuid>,
    records: bool,
    /// Paying with the next salary reaches a later run, maybe of another pay group: a company right only.
    carries: bool,
}

impl Viewer {
    async fn of(tx: &mut TenantTx, caller: &Caller<'_>, run_id: Uuid) -> Result<Self, AppError> {
        let member = caller.principal.membership_id;
        Ok(Viewer {
            own: people::directory::employee_of_membership(tx, member).await?,
            records: may_on_run(tx, caller, GroupRight::RecordPayments, run_id).await?,
            carries: holds(tx, caller, PAYMENT_RECORD).await?,
        })
    }

    fn may(&self, action: SalaryPaymentAction) -> bool {
        match action {
            SalaryPaymentAction::Carry | SalaryPaymentAction::UndoCarry => self.carries,
            SalaryPaymentAction::Record
            | SalaryPaymentAction::Undo
            | SalaryPaymentAction::RecordReceipt
            | SalaryPaymentAction::UndoReceipt => self.records,
        }
    }
}

pub(crate) async fn names_of(
    tx: &mut TenantTx,
    memberships: BTreeSet<Uuid>,
) -> Result<HashMap<Uuid, EmployeeRef>, AppError> {
    let memberships: Vec<Uuid> = memberships.into_iter().collect();
    if memberships.is_empty() {
        return Ok(HashMap::new());
    }
    people::insights::refs_by_employee_or_membership(tx, &memberships).await
}

/// `amounts` with the people and the names behind them, in their order.
async fn items_of(
    tx: &mut TenantTx,
    viewer: &Viewer,
    amounts: Vec<Amount>,
) -> Result<Vec<RunPaymentItem>, AppError> {
    let employees: Vec<Uuid> = amounts.iter().map(|a| a.employee_id).collect();
    let facts: HashMap<Uuid, PayslipEmployee> = people::payroll::row_facts(tx, &employees)
        .await?
        .into_iter()
        .map(|facts| (facts.employee_id, PayslipEmployee::from(facts)))
        .collect();
    let recorders: BTreeSet<Uuid> = amounts
        .iter()
        .flat_map(|a| {
            let recorder = a.payment.as_ref().map(|p| p.recorded_by);
            recorder.into_iter().chain(a.answer.as_ref().map(|r| r.by))
        })
        .collect();
    let names = names_of(tx, recorders).await?;
    let logins = people::directory::memberships_of(tx, &employees).await?;
    let memberships: Vec<Uuid> = logins.values().copied().collect();
    let active: HashSet<Uuid> = access::pools::active_members(tx, &memberships).await?;
    let mut items = Vec::with_capacity(amounts.len());
    for amount in amounts {
        let is_own = viewer.own == Some(amount.employee_id);
        let due_since = match amount.status {
            // Moving it to another month did not pay him: he waits since the lock.
            SalaryPaymentStatus::Due => amount
                .changed_at
                .filter(|_| !amount.waits)
                .or(amount.locked_at)
                .map(Timestamp::from_datetime),
            _ => None,
        };
        let carried = carry_of(amount.waits, amount.home.as_ref());
        let held = amount.held();
        items.push(RunPaymentItem {
            payslip_id: amount.payslip_id,
            employee: facts
                .get(&amount.employee_id)
                .cloned()
                .ok_or_else(AppError::internal)?,
            amount: Money::from_halalas(amount.net),
            status: amount.status,
            version: amount.version,
            due_since,
            payment: amount.payment.map(|payment| payment.show(&names)),
            receipt: amount.answer.map(|answer| SalaryReceipt {
                via: amount.via,
                received_on: answer.received_on.map(CivilDate::from_naive),
                note: answer.note,
                at: Timestamp::from_datetime(answer.at),
                by_membership_id: answer.by,
                by: names.get(&answer.by).cloned(),
            }),
            has_login: logins
                .get(&amount.employee_id)
                .is_some_and(|membership| active.contains(membership)),
            allowed_actions: if !is_own {
                moves(amount.standing, amount.status, amount.via)
                    .iter()
                    .copied()
                    .filter(|action| viewer.may(*action) && !(held && needs_it_free(*action)))
                    .collect()
            } else {
                Vec::new()
            },
            is_own,
            run_id: amount.run_id,
            month: amount.month,
            carried,
            transfer_id: amount.transfer_id,
        });
    }
    Ok(items)
}

// --- read ---------------------------------------------------------------------------------------

fn not_locked() -> AppError {
    conflict(
        "Payments can be recorded only after the payroll run is locked.",
        "status",
        "RUN_NOT_LOCKED",
    )
}

/// 409 for a run that is not locked, or was locked before payments were recorded.
pub(crate) fn require_tracked(run: &PayrollRun) -> Result<(), AppError> {
    match run.payment {
        None => Err(not_locked()),
        Some(summary) if summary.state == RunPaymentState::NotTracked => Err(conflict(
            "This month was locked before payment records existed.",
            "status",
            "NOT_TRACKED",
        )),
        Some(_) => Ok(()),
    }
}

/// Needs `payroll.run.read`. Everybody in the run and the sums of these rows. 404 unknown run; 409
/// RUN_NOT_LOCKED. A run that is not tracked answers without people.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<RunPayments, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let summary = run.payment.ok_or_else(not_locked)?;
    let shown = if summary.state == RunPaymentState::NotTracked {
        RunPayments {
            run_id,
            month: run.month,
            summary,
            items: Vec::new(),
            earlier: Vec::new(),
            methods: offered_methods(&mut tx).await?,
        }
    } else {
        rows_now(&mut tx, caller, &run, None).await?
    };
    tx.commit().await?;
    Ok(shown)
}

/// The tracked run as it is now; `only` = the payslips to show, the sums are always of everybody.
pub(crate) async fn rows_now(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    run: &PayrollRun,
    only: Option<&BTreeSet<Uuid>>,
) -> Result<RunPayments, AppError> {
    let viewer = Viewer::of(tx, caller, run.id).await?;
    let mut amounts = amounts_of(tx, run.id, None).await?;
    let summary = summary_of(&amounts);
    if let Some(only) = only {
        amounts.retain(|amount| only.contains(&amount.payslip_id));
    }
    let (earlier, items): (Vec<_>, Vec<_>) = items_of(tx, &viewer, amounts)
        .await?
        .into_iter()
        .partition(|item| item.run_id != run.id);
    Ok(RunPayments {
        run_id: run.id,
        month: run.month.clone(),
        summary,
        items,
        earlier,
        methods: offered_methods(tx).await?,
    })
}

/// Needs `payroll.run.read`. The payment of one payslip now and every step so far. 404 unknown payslip; 409
/// RUN_NOT_LOCKED, NOT_TRACKED.
pub async fn history(
    module: &Payroll,
    caller: &Caller<'_>,
    payslip_id: Uuid,
) -> Result<SalaryPaymentHistory, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let found: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT run_id, employee_id FROM payroll_payslips WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(payslip_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find the payslip of a payment"))?;
    let Some((run_id, employee_id)) = found else {
        caller.require(&mut tx, RUN_READ).await?;
        return Err(AppError::not_found());
    };
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::internal)?;
    require_tracked(&run)?;
    let viewer = Viewer::of(&mut tx, caller, run_id).await?;
    let amounts = amounts_of(&mut tx, run_id, Some(employee_id)).await?;
    let item = items_of(&mut tx, &viewer, amounts)
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    let events = events_of(&mut tx, run_id, employee_id).await?;
    let carry_steps = crate::carry::steps_of(&mut tx, run_id, employee_id).await?;
    tx.commit().await?;
    Ok(SalaryPaymentHistory {
        run_id,
        month: run.month,
        locked_at: run.locked_at.ok_or_else(AppError::internal)?,
        item,
        events,
        carry_steps,
    })
}

/// An event as stored, nobody named yet.
struct StoredStep {
    kind: SalaryPaymentEventKind,
    at: DateTime<Utc>,
    by: Uuid,
    reason: Option<String>,
    received_on: Option<NaiveDate>,
    note: Option<String>,
    payment: StoredPayment,
}

fn to_step(row: &sqlx::postgres::PgRow) -> Result<StoredStep, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    Ok(StoredStep {
        kind: SalaryPaymentEventKind::from_db(&kind)?,
        at: row.try_get("at")?,
        by: row.try_get("by_membership_id")?,
        reason: row.try_get("reason")?,
        received_on: row.try_get("received_on")?,
        note: row.try_get("answer_note")?,
        payment: to_stored(row)?,
    })
}

async fn events_of(
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<Vec<SalaryPaymentEvent>, AppError> {
    let rows = sqlx::query(
        "SELECT e.kind, e.at, e.by_membership_id, e.reason, e.received_on, e.note AS answer_note, \
                s.paid_on, s.method, s.reference, s.method_reason, s.note, \
                rec.by_membership_id AS recorded_by, rec.at AS recorded_at \
         FROM payroll_payment_events e \
         JOIN payroll_salary_places s ON s.tenant_id = e.tenant_id AND s.id = e.place_id \
         JOIN payroll_payment_events rec ON rec.tenant_id = e.tenant_id AND rec.run_id = e.run_id \
                AND rec.employee_id = e.employee_id AND rec.place_id = e.place_id AND rec.kind = 'RECORDED' \
         WHERE e.tenant_id = $1 AND e.run_id = $2 AND e.employee_id = $3 ORDER BY e.seq DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the history of a payment"))?;
    let steps = rows
        .iter()
        .map(to_step)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode the history of a payment"))?;
    let memberships = steps
        .iter()
        .flat_map(|step| [step.by, step.payment.recorded_by])
        .collect();
    let names = names_of(tx, memberships).await?;
    Ok(steps
        .into_iter()
        .map(|step| SalaryPaymentEvent {
            kind: step.kind,
            at: Timestamp::from_datetime(step.at),
            by_membership_id: step.by,
            by: names.get(&step.by).cloned(),
            reason: step.reason,
            received_on: step.received_on.map(CivilDate::from_naive),
            note: step.note,
            payment: step.payment.show(&names),
        })
        .collect())
}

/// The payment of one employee's payslips in `runs`, by run. A run that is not locked, or not tracked, is
/// missing.
pub(crate) async fn of_employee(
    tx: &mut TenantTx,
    employee_id: Uuid,
    runs: &[Uuid],
) -> Result<HashMap<Uuid, PayslipPayment>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT r.id, p.net_amount, s.state, s.paid_on, s.method, s.receipt_via, h.id AS home_id, \
                h.period_start AS home_start, h.status AS home_status, \
                COALESCE((SELECT max(e.seq) FROM payroll_payment_events e WHERE e.tenant_id = p.tenant_id \
                            AND e.run_id = p.run_id AND e.employee_id = p.employee_id), 0) AS version \
         FROM payroll_runs r \
         JOIN payroll_payslips p ON p.tenant_id = r.tenant_id AND p.run_id = r.id AND p.employee_id = $2 \
         LEFT JOIN payroll_salary_places s ON s.tenant_id = p.tenant_id AND s.run_id = p.run_id \
                AND s.employee_id = p.employee_id AND s.closed_at IS NULL",
        home_join!(),
        "WHERE r.tenant_id = $1 AND r.id = ANY($3) AND r.payments_tracked"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(runs)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the payments of an employee"))?;
    let mut earlier = crate::carry::paid_with(tx, runs, &[employee_id]).await?;
    rows.iter()
        .map(|row| {
            let run: Uuid = row.try_get("id")?;
            let earlier = earlier.remove(&(run, employee_id)).unwrap_or_default();
            Ok((run, to_payslip_payment(row, earlier)?))
        })
        .collect::<Result<HashMap<_, _>, sqlx::Error>>()
        .map_err(query_failed("decode the payments of an employee"))
}

fn to_payslip_payment(
    row: &sqlx::postgres::PgRow,
    earlier: Vec<PayslipEarlierSalary>,
) -> Result<PayslipPayment, sqlx::Error> {
    let net: i64 = row.try_get("net_amount")?;
    let state: Option<String> = row.try_get("state")?;
    let paid_on: Option<NaiveDate> = row.try_get("paid_on")?;
    let method: Option<String> = row.try_get("method")?;
    let via: Option<String> = row.try_get("receipt_via")?;
    let status = SalaryPaymentStatus::of(net > 0, state.as_deref())?;
    let receipt_via = via.as_deref().map(SalaryReceiptVia::from_db).transpose()?;
    Ok(PayslipPayment {
        status,
        paid_on: paid_on.map(CivilDate::from_naive),
        method: method.as_deref().map(method_from_db).transpose()?,
        receipt_via,
        can_answer: can_answer(status, receipt_via),
        version: row.try_get("version")?,
        carried: carry_of(state.as_deref() == Some("CARRIED"), to_home(row)?.as_ref()),
        earlier,
    })
}

/// Refused while a prepared transfer has the salary.
const fn needs_it_free(action: SalaryPaymentAction) -> bool {
    matches!(
        action,
        SalaryPaymentAction::Record | SalaryPaymentAction::Carry
    )
}

/// The employees of a run whose money must not be sent again, and why (the bank file leaves them out). A salary that
/// goes with a later one can be sent once that run is locked, in the file of its own month. Empty for a run that is
/// not tracked. People of a prepared transfer are in the file of that transfer (`asked`) only (T-0261).
pub(crate) async fn not_to_send(
    tx: &mut TenantTx,
    run_id: Uuid,
    asked: Option<Uuid>,
) -> Result<HashMap<Uuid, SkipReason>, AppError> {
    let rows: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT s.employee_id, s.state = 'CARRIED' FROM payroll_salary_places s \
         LEFT JOIN payroll_runs h ON h.tenant_id = s.tenant_id AND h.id = s.home_run_id \
         WHERE s.tenant_id = $1 AND s.run_id = $2 AND s.closed_at IS NULL \
           AND (s.state <> 'CARRIED' OR h.status IS DISTINCT FROM 'LOCKED')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who is paid in a run"))?;
    let held: Vec<Uuid> = sqlx::query_scalar(
        "SELECT p.employee_id FROM payroll_transfer_people p \
         JOIN payroll_transfers t ON t.tenant_id = p.tenant_id AND t.id = p.transfer_id \
         WHERE p.tenant_id = $1 AND p.run_id = $2 AND p.closed_at IS NULL AND t.state = 'PREPARED' \
           AND t.id IS DISTINCT FROM $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(asked)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who is in a prepared transfer"))?;
    let held = held
        .into_iter()
        .map(|employee| (employee, SkipReason::InTransfer));
    Ok(held
        .chain(rows.into_iter().map(|(employee, waits)| {
            let reason = if waits {
                SkipReason::WithLaterSalary
            } else {
                SkipReason::AlreadyPaid
            };
            (employee, reason)
        }))
        .collect())
}

// --- change -------------------------------------------------------------------------------------

/// The asked run as it is now, with the rows of its payslips' runs locked: a salary of an earlier month is paid here,
/// and the employee answers at its own run. Always in the order of the months and before any open run
/// ([`crate::runs::lock_later_open`]), so two changes never wait for each other. 404 unknown run.
pub(crate) async fn lock_runs(
    tx: &mut TenantTx,
    run_id: Uuid,
    payslips: &[SalaryPaymentTarget],
) -> Result<PayrollRun, AppError> {
    let payslips: Vec<Uuid> = payslips.iter().map(|target| target.payslip_id).collect();
    lock_runs_of(tx, run_id, &payslips).await
}

/// [`lock_runs`] for payslips known by their ids.
pub(crate) async fn lock_runs_of(
    tx: &mut TenantTx,
    run_id: Uuid,
    payslips: &[Uuid],
) -> Result<PayrollRun, AppError> {
    sqlx::query(
        "SELECT r.id FROM payroll_runs r WHERE r.tenant_id = $1 AND (r.id = $2 OR (r.status = 'LOCKED' \
           AND r.id IN (SELECT p.run_id FROM payroll_payslips p WHERE p.tenant_id = $1 AND p.id = ANY($3)))) \
         ORDER BY r.period_start, r.id FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(payslips)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock the runs of payments"))?;
    load(tx, run_id).await?.ok_or_else(AppError::not_found)
}

/// One save, as its events tell it: what makes a repeat the same save.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Save {
    /// The run it was made at: for a salary of an earlier month the one it is paid with.
    pub(crate) run_id: Uuid,
    pub(crate) kind: SalaryPaymentEventKind,
    pub(crate) payslips: BTreeSet<Uuid>,
    /// RECORDED only.
    pub(crate) payment: Option<PaymentFields>,
    /// UNDONE and RECEIPT_UNDONE only.
    pub(crate) reason: Option<String>,
    /// RECEIVED from a signed sheet only.
    pub(crate) received_on: Option<NaiveDate>,
    /// NOT_RECEIVED only.
    pub(crate) note: Option<String>,
}

impl Save {
    pub(crate) fn new(
        run_id: Uuid,
        kind: SalaryPaymentEventKind,
        payslips: impl IntoIterator<Item = Uuid>,
    ) -> Self {
        Save {
            run_id,
            kind,
            payslips: payslips.into_iter().collect(),
            payment: None,
            reason: None,
            received_on: None,
            note: None,
        }
    }
}

/// The save that `row` belongs to, with this one person.
fn to_save(row: &sqlx::postgres::PgRow) -> Result<Save, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    let kind = SalaryPaymentEventKind::from_db(&kind)?;
    let payslip: Uuid = row.try_get("payslip_id")?;
    Ok(Save {
        payment: if kind == SalaryPaymentEventKind::Recorded {
            Some(to_fields(row)?)
        } else {
            None
        },
        reason: row.try_get("reason")?,
        received_on: row.try_get("received_on")?,
        note: row.try_get("answer_note")?,
        ..Save::new(row.try_get("run_id")?, kind, [payslip])
    })
}

/// True when this very save is stored already; 409 KEY_REUSED when its key was used for another one.
pub(crate) async fn is_repeat(tx: &mut TenantTx, key: Uuid, save: &Save) -> Result<bool, AppError> {
    let rows = sqlx::query(
        "SELECT COALESCE(s.home_run_id, e.run_id) AS run_id, e.kind, e.reason, e.received_on, e.note AS answer_note, \
                p.id AS payslip_id, e.kind IN ('CARRIED', 'CARRY_UNDONE') AS of_carry, \
                s.paid_on, s.method, s.reference, s.method_reason, s.note \
         FROM payroll_payment_events e \
         JOIN payroll_salary_places s ON s.tenant_id = e.tenant_id AND s.id = e.place_id \
         JOIN payroll_payslips p ON p.tenant_id = e.tenant_id AND p.run_id = e.run_id AND p.employee_id = e.employee_id \
         WHERE e.tenant_id = $1 AND e.idempotency_key = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(key)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the save of a key"))?;
    for row in &rows {
        if row
            .try_get::<bool, _>("of_carry")
            .map_err(query_failed("decode the save of a key"))?
        {
            return Err(key_reused());
        }
    }
    // Every event of one save says the same; only the person differs.
    let stored = rows
        .iter()
        .map(to_save)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode the save of a key"))?
        .into_iter()
        .reduce(|mut all, one| {
            all.payslips.extend(one.payslips);
            all
        });
    match stored {
        None => Ok(false),
        Some(stored) if stored == *save => Ok(true),
        Some(_) => Err(key_reused()),
    }
}

pub(crate) fn key_reused() -> AppError {
    conflict(
        "This key was already used for something else.",
        "idempotency_key",
        "KEY_REUSED",
    )
}

/// Why `action` is refused for this amount, or None. The codes are those of the spec §4.1.
pub(crate) fn refusal(
    amount: &Amount,
    action: SalaryPaymentAction,
    expected_version: i32,
) -> Option<&'static str> {
    if !moves(amount.standing, amount.status, amount.via).contains(&action) {
        use SalaryPaymentAction::{Carry, Record, UndoCarry};
        let later = matches!(amount.standing, Standing::Later { .. });
        return Some(match (action, amount.status) {
            (_, SalaryPaymentStatus::NothingToPay) => "NOTHING_TO_PAY",
            // Its run was sent or locked: it is paid there.
            (UndoCarry, SalaryPaymentStatus::Due) if later => "CARRY_FIXED",
            (_, SalaryPaymentStatus::Due) if later => "CARRIED",
            // Here the status is not DUE: it was recorded, answered or not.
            (Record | Carry, _) => "ALREADY_PAID",
            (UndoCarry, _) => "STALE",
            // Paid with the later salary: what follows is done there.
            _ if later => "CARRIED",
            (SalaryPaymentAction::RecordReceipt, SalaryPaymentStatus::Received) => {
                "ALREADY_RECEIVED"
            }
            (_, SalaryPaymentStatus::Received) => match amount.via {
                Some(SalaryReceiptVia::SignedSheet) => "RECEIPT_RECORDED",
                _ => "RECEIVED_BY_EMPLOYEE",
            },
            _ => "STALE",
        });
    }
    if amount.held() && needs_it_free(action) {
        return Some("IN_TRANSFER");
    }
    (amount.version != expected_version).then_some("STALE")
}

/// 409 `payslips[n]`: a loan paid out with this salary is repaid already, or a run that was sent or locked deducts from it.
pub(crate) const LOAN_REPAID: &str = "LOAN_REPAID";

fn payslips_of(amounts: &[Amount]) -> Result<Vec<PaidPayslip>, AppError> {
    amounts
        .iter()
        .map(|amount| {
            Ok(PaidPayslip {
                run_id: amount.run_id,
                month: month_start(&amount.month)?,
                employee_id: amount.employee_id,
            })
        })
        .collect()
}

pub(crate) fn refused_people(details: Vec<FieldError>) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: "Nothing was saved: some of these salaries cannot be changed like this now."
            .to_owned(),
        details,
    }
}

/// The amounts of `targets` in `run`, all of them free for `action`; otherwise every refused person is named.
/// The caller holds the run's row lock.
pub(crate) async fn pick(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    run_id: Uuid,
    targets: &[SalaryPaymentTarget],
    action: SalaryPaymentAction,
) -> Result<Vec<Amount>, AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    let mut amounts: HashMap<Uuid, Amount> = amounts_of(tx, run_id, None)
        .await?
        .into_iter()
        .map(|amount| (amount.payslip_id, amount))
        .collect();
    let mut picked = Vec::with_capacity(targets.len());
    let (mut wrong, mut refused) = (Vec::new(), Vec::new());
    for (index, target) in targets.iter().enumerate() {
        let field = format!("payslips[{index}]");
        let Some(amount) = amounts.remove(&target.payslip_id) else {
            wrong.push(field_error(field, "NOT_IN_RUN"));
            continue;
        };
        if own == Some(amount.employee_id) {
            wrong.push(field_error(field, "OWN_SALARY"));
        } else if let Some(code) = refusal(&amount, action, target.expected_version) {
            refused.push(field_error(field, code));
        } else {
            picked.push(amount);
        }
    }
    if !wrong.is_empty() {
        return Err(AppError::validation(wrong));
    }
    if !refused.is_empty() {
        return Err(refused_people(refused));
    }
    Ok(picked)
}

/// One step in the history.
pub(crate) struct Step<'a> {
    pub(crate) kind: &'a str,
    pub(crate) reason: Option<&'a str>,
    pub(crate) key: Option<Uuid>,
    /// None = no person did it.
    pub(crate) by: Option<Uuid>,
    pub(crate) received_on: Option<NaiveDate>,
    pub(crate) note: Option<&'a str>,
}

/// Writes `step` for each of `places`. The caller holds what keeps others from adding a step to these payslips.
pub(crate) async fn add_steps(
    tx: &mut TenantTx,
    places: &[Uuid],
    step: Step<'_>,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO payroll_payment_events \
           (tenant_id, place_id, run_id, employee_id, seq, kind, reason, idempotency_key, by_membership_id, \
            received_on, note) \
         SELECT s.tenant_id, s.id, s.run_id, s.employee_id, \
                1 + COALESCE((SELECT max(e.seq) FROM payroll_payment_events e WHERE e.tenant_id = s.tenant_id \
                                AND e.run_id = s.run_id AND e.employee_id = s.employee_id), 0), \
                $3::text, $4::text, $5::uuid, $6::uuid, $7::date, $8::text \
         FROM payroll_salary_places s WHERE s.tenant_id = $1 AND s.id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(places)
    .bind(step.kind)
    .bind(step.reason)
    .bind(step.key)
    .bind(step.by)
    .bind(step.received_on)
    .bind(step.note)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("add payment events"))?;
    Ok(())
}

/// The history and the audit row of a save, in the transaction of the change. The audit row says who was
/// paid (ids) and how much in all; no reference, reason or note.
pub(crate) async fn log_save(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    save: &Save,
    key: Option<Uuid>,
    places: &[Uuid],
    amounts: &[Amount],
) -> Result<(), AppError> {
    let step = Step {
        kind: save.kind.db_value(),
        reason: save.reason.as_deref(),
        key,
        by: Some(caller.principal.membership_id),
        received_on: save.received_on,
        note: save.note.as_deref(),
    };
    add_steps(tx, places, step).await?;
    let employees: Vec<Uuid> = amounts.iter().map(|a| a.employee_id).collect();
    let total: i64 = amounts.iter().map(|a| a.net).sum();
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: match save.kind {
                SalaryPaymentEventKind::Recorded => PAYMENT_RECORDED,
                SalaryPaymentEventKind::Undone => PAYMENT_UNDONE,
                SalaryPaymentEventKind::Received => PAYMENT_RECEIVED,
                SalaryPaymentEventKind::NotReceived => PAYMENT_NOT_RECEIVED,
                SalaryPaymentEventKind::ReceiptUndone => RECEIPT_UNDONE,
            },
            entity_type: "payroll_run",
            entity_id: Some(save.run_id),
            before: None,
            after: Some(json!({
                "people": employees.len(), "total_amount": total, "employee_ids": employees,
                "paid_on": save.payment.as_ref().map(|p| CivilDate::from_naive(p.paid_on)),
                "method": save.payment.as_ref().map(|p| p.method),
                "received_on": save.received_on.map(CivilDate::from_naive),
            })),
        },
    )
    .await?;
    Ok(())
}

/// Needs `payroll.run.manage`. Records that these people were paid: all of them or nobody. 404 unknown run; 409
/// RUN_NOT_LOCKED, NOT_TRACKED; the others see [`SalaryPaymentInput`]. Audited.
pub async fn record(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &SalaryPaymentInput,
) -> Result<RunPayments, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::RecordPayments, run_id).await?;
    check_targets(&input.payslips)?;
    let run = lock_runs(&mut tx, run_id, &input.payslips).await?;
    require_tracked(&run)?;
    let fields = check_payment(input, module.today(), run.period_start.as_naive())?;
    let chosen = input.payslips.iter().map(|t| t.payslip_id);
    let save = Save {
        payment: Some(fields.clone()),
        ..Save::new(run_id, SalaryPaymentEventKind::Recorded, chosen)
    };
    let key = input.idempotency_key;
    if !is_repeat(&mut tx, key, &save).await? {
        check_method(&mut tx, fields.method).await?;
        let action = SalaryPaymentAction::Record;
        let amounts = pick(&mut tx, caller, run_id, &input.payslips, action).await?;
        let transfers =
            crate::transfers::for_people(&mut tx, caller, &run, &amounts, &fields).await?;
        let paid = Paid {
            amounts: &amounts,
            transfers: &transfers,
            key: Some(key),
        };
        pay_out(&mut tx, (caller, meta), module.today(), &save, paid).await?;
    }
    receipts::finish(tx, caller, &run, &save.payslips).await
}

/// Salaries that are paid now.
pub(crate) struct Paid<'a> {
    pub(crate) amounts: &'a [Amount],
    /// Payslip → its PAID transfer, which has it already.
    pub(crate) transfers: &'a HashMap<Uuid, Uuid>,
    pub(crate) key: Option<Uuid>,
}

/// Everything that follows when salaries are paid, for one save: their places, the loans on them, the history, the
/// audit row and the notices. The caller holds the locks of [`lock_runs`] and has checked every amount; `save.payment` is set.
pub(crate) async fn pay_out(
    tx: &mut TenantTx,
    (caller, meta): (&Caller<'_>, &RequestMeta),
    today: NaiveDate,
    save: &Save,
    paid: Paid<'_>,
) -> Result<(), AppError> {
    let fields = save.payment.as_ref().ok_or_else(AppError::internal)?;
    let amounts = paid.amounts;
    let places = hand_over(tx, save.run_id, amounts, fields, paid.transfers).await?;
    // A loan on one of these payslips is paid out now (T-0279 S5).
    loans::run_payout::paid(
        tx,
        &LockedMonths,
        (caller, meta),
        &payslips_of(amounts)?,
        SalaryPaid {
            paid_on: fields.paid_on,
            method: fields.method,
            reference: fields.reference.as_deref(),
        },
    )
    .await?;
    log_save(tx, caller, meta, save, paid.key, &places, amounts).await?;
    receipts::tell_paid(tx, &places, today).await
}

/// Tells the task engine when the payment of a run is complete, or open again after it was. The caller holds
/// the run's row lock, so `run.payment` is what stood before the change.
///
/// A run that opens again gets a new task: it names the person when only one is open (`open`).
pub(crate) async fn announce(
    tx: &mut TenantTx,
    run: &PayrollRun,
    now: &RunPaymentSummary,
    open: &[Uuid],
) -> Result<(), AppError> {
    let was_done = run
        .payment
        .is_some_and(|before| before.state == RunPaymentState::Done);
    match (was_done, now.state == RunPaymentState::Done) {
        (false, true) => publish_state(tx, run, "PAID", None, None).await,
        (true, false) => {
            let person = match open {
                [one] => Some(*one),
                _ => None,
            };
            publish_state(tx, run, "LOCKED", Some(Uuid::now_v7()), person).await
        }
        _ => Ok(()),
    }
}

/// The run is locked: there are salaries to pay (unless nobody has a net pay above zero).
pub(crate) async fn announce_locked(tx: &mut TenantTx, run: &PayrollRun) -> Result<(), AppError> {
    let open = |payment: RunPaymentSummary| payment.due.people + payment.earlier.due.people;
    if run.payment.is_some_and(|payment| open(payment) > 0) {
        publish_state(tx, run, "LOCKED", None, None).await?;
    }
    Ok(())
}

/// Ids and codes only. `again` tells a later opening of the same run from the first one.
async fn publish_state(
    tx: &mut TenantTx,
    run: &PayrollRun,
    state: &str,
    again: Option<Uuid>,
    employee_id: Option<Uuid>,
) -> Result<(), AppError> {
    let payload = json!({
        "record_type": "PAYROLL_RUN", "record_id": run.id, "state": state,
        "legal_entity_id": run.legal_entity_id, "source_ref": again, "employee_id": employee_id,
    });
    jobs::publish(tx, DomainEvent::new(RECORD_STATE_CHANGED, payload))
        .await
        .map_err(|_| AppError::internal())?;
    Ok(())
}

/// The new places of `amounts`, handed over with `run_id`. A salary of an earlier month leaves its carried place first.
async fn hand_over(
    tx: &mut TenantTx,
    run_id: Uuid,
    amounts: &[Amount],
    fields: &PaymentFields,
    transfers: &HashMap<Uuid, Uuid>,
) -> Result<Vec<Uuid>, AppError> {
    let payslips: Vec<Uuid> = amounts.iter().map(|a| a.payslip_id).collect();
    let transfers: Vec<Uuid> = payslips
        .iter()
        .map(|payslip| transfers.get(payslip).copied())
        .collect::<Option<_>>()
        .ok_or_else(AppError::internal)?;
    crate::carry::close(tx, amounts, "PAID").await?;
    sqlx::query_scalar(
        "INSERT INTO payroll_salary_places \
           (tenant_id, run_id, employee_id, amount, state, paid_on, method, reference, method_reason, note, home_run_id, \
            transfer_id) \
         SELECT p.tenant_id, p.run_id, p.employee_id, p.net_amount, 'HANDED_OVER', $4::date, $5::text, $6::text, $7::text, \
                $8::text, NULLIF($2::uuid, p.run_id), x.transfer_id \
         FROM UNNEST($3::uuid[], $9::uuid[]) AS x (payslip_id, transfer_id) \
         JOIN payroll_payslips p ON p.tenant_id = $1 AND p.id = x.payslip_id RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(&payslips)
    .bind(fields.paid_on)
    .bind(fields.method.db_value())
    .bind(fields.reference.as_deref())
    .bind(fields.method_reason.as_deref())
    .bind(fields.note.as_deref())
    .bind(&transfers)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| {
        // The second layer under the run's row lock: the amount already has a place.
        let taken = error
            .as_database_error()
            .is_some_and(|e| e.is_unique_violation());
        if taken {
            refused_people(vec![field_error("payslips", "ALREADY_PAID")])
        } else {
            query_failed("record payments")(error)
        }
    })
}

/// Needs `payroll.run.manage`. Takes recorded payments back: all of them or none. Refusals as for [`record`].
/// Audited.
pub async fn undo(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &SalaryPaymentUndoInput,
) -> Result<RunPayments, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::RecordPayments, run_id).await?;
    check_targets(&input.payslips)?;
    let reason = input.reason.trim();
    if !REASON.contains(&reason.chars().count()) {
        return Err(invalid("reason", "LENGTH"));
    }
    let run = lock_runs(&mut tx, run_id, &input.payslips).await?;
    require_tracked(&run)?;
    let chosen = input.payslips.iter().map(|t| t.payslip_id);
    let save = Save {
        reason: Some(reason.to_owned()),
        ..Save::new(run_id, SalaryPaymentEventKind::Undone, chosen)
    };
    let key = input.idempotency_key;
    if !is_repeat(&mut tx, key, &save).await? {
        let action = SalaryPaymentAction::Undo;
        let amounts = pick(&mut tx, caller, run_id, &input.payslips, action).await?;
        let repaid = take_back(&mut tx, (caller, meta), &save, Some(key), &amounts).await?;
        if !repaid.is_empty() {
            // `amounts` stand in the order of the targets: all of them were picked.
            let refused = amounts.iter().enumerate();
            let refused = refused
                .filter(|(_, amount)| repaid.contains(&amount.employee_id))
                .map(|(index, _)| field_error(format!("payslips[{index}]"), LOAN_REPAID));
            return Err(refused_people(refused.collect()));
        }
    }
    receipts::finish(tx, caller, &run, &save.payslips).await
}

/// Everything that follows when recorded payments are taken back, for one save; a transfer that loses the last of its
/// salaries is cancelled with the same reason. The caller holds the locks and has checked every amount. Returns whose
/// loans are repaid already: when there is one, nothing may be stored and the caller drops the transaction.
pub(crate) async fn take_back(
    tx: &mut TenantTx,
    (caller, meta): (&Caller<'_>, &RequestMeta),
    save: &Save,
    key: Option<Uuid>,
    amounts: &[Amount],
) -> Result<BTreeSet<Uuid>, AppError> {
    let reason = save.reason.as_deref().ok_or_else(AppError::internal)?;
    let places: Vec<Uuid> = amounts.iter().filter_map(|a| a.place_id).collect();
    // A loan on one of them waits for its payment again (T-0279 S5).
    let slips = payslips_of(amounts)?;
    let repaid = loans::run_payout::unpaid(tx, &LockedMonths, (caller, meta), &slips).await?;
    if !repaid.is_empty() {
        return Ok(repaid);
    }
    let emptied = crate::transfers::leave_with(tx, amounts).await?;
    sqlx::query(
        "UPDATE payroll_salary_places SET closed_at = clock_timestamp(), closed_as = 'UNDONE' \
         WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&places)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("undo payments"))?;
    crate::transfers::mark_cancelled(tx, caller, &emptied, reason).await?;
    crate::carry::reopen(tx, &places).await?;
    log_save(tx, caller, meta, save, key, &places, amounts).await?;
    receipts::tell_undone(tx, amounts).await?;
    Ok(repaid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amount(status: SalaryPaymentStatus, via: Option<SalaryReceiptVia>, version: i32) -> Amount {
        Amount {
            run_id: Uuid::from_u128(3),
            month: "2026-11".to_owned(),
            locked_at: None,
            standing: Standing::Own,
            waits: false,
            home: None,
            payslip_id: Uuid::from_u128(1),
            employee_id: Uuid::from_u128(2),
            net: 100,
            status,
            via,
            version,
            changed_at: None,
            place_id: None,
            payment: None,
            answer: None,
            denied: false,
            denied_at: None,
            transfer_id: None,
        }
    }

    #[test]
    fn every_move_that_is_not_in_the_table_is_refused_with_its_code() {
        use SalaryPaymentAction::{Carry, Record, RecordReceipt, Undo, UndoCarry, UndoReceipt};
        use SalaryPaymentStatus::{Due, HandedOver, NotReceived, NothingToPay, Received};
        let himself = Some(SalaryReceiptVia::Employee);
        let sheet = Some(SalaryReceiptVia::SignedSheet);
        let nothing = Some("NOTHING_TO_PAY");
        let (stale, paid) = (Some("STALE"), Some("ALREADY_PAID"));
        let (received, his) = (Some("ALREADY_RECEIVED"), Some("RECEIVED_BY_EMPLOYEE"));
        let (carried, fixed) = (Some("CARRIED"), Some("CARRY_FIXED"));
        let sheeted = Some("RECEIPT_RECORDED");
        let actions = [Record, Undo, RecordReceipt, UndoReceipt, Carry, UndoCarry];
        for (status, via, expected) in [
            (NothingToPay, None, [nothing; 6]),
            (Due, None, [None, stale, stale, stale, None, stale]),
            (HandedOver, None, [paid, None, None, stale, paid, stale]),
            (NotReceived, None, [paid, None, None, stale, paid, stale]),
            (Received, himself, [paid, his, received, his, paid, stale]),
            (
                Received,
                sheet,
                [paid, sheeted, received, None, paid, stale],
            ),
        ] {
            let now = amount(status, via, 3);
            for (action, expected) in actions.into_iter().zip(expected) {
                assert_eq!(refusal(&now, action, 3), expected, "{status:?} {action:?}");
                // An old page never changes anything.
                assert!(refusal(&now, action, 1).is_some(), "{status:?} {action:?}");
            }
        }
        // A salary that goes with a later one: at its own month it can only be taken back, and only while that run
        // is open. At the later run it is like any other.
        let open = Standing::Later { fixed: false };
        let sent = Standing::Later { fixed: true };
        let here = Standing::Earlier;
        let elsewhere = [paid, carried, carried, carried, paid, stale];
        for (standing, status, expected) in [
            (
                open,
                Due,
                [carried, carried, carried, carried, carried, None],
            ),
            (
                sent,
                Due,
                [carried, carried, carried, carried, carried, fixed],
            ),
            (sent, HandedOver, elsewhere),
            (sent, Received, elsewhere),
            (here, Due, [None, stale, stale, stale, None, stale]),
            (here, HandedOver, [paid, None, None, stale, paid, stale]),
        ] {
            let now = Amount {
                standing,
                ..amount(status, None, 3)
            };
            for (action, expected) in actions.into_iter().zip(expected) {
                let code = refusal(&now, action, 3);
                assert_eq!(code, expected, "{standing:?} {status:?} {action:?}");
            }
        }
    }

    #[test]
    fn a_salary_of_a_prepared_transfer_is_neither_paid_nor_carried_alone() {
        use SalaryPaymentAction::{Carry, Record, Undo};
        let held = Amount {
            transfer_id: Some(Uuid::from_u128(9)),
            ..amount(SalaryPaymentStatus::Due, None, 3)
        };
        assert_eq!(refusal(&held, Record, 3), Some("IN_TRANSFER"));
        assert_eq!(refusal(&held, Carry, 3), Some("IN_TRANSFER"));
        // Once it is paid it is undone like any other.
        let paid = Amount {
            transfer_id: held.transfer_id,
            ..amount(SalaryPaymentStatus::HandedOver, None, 3)
        };
        assert_eq!(refusal(&paid, Undo, 3), None);
    }

    #[test]
    fn the_numbers_add_up_and_name_the_state() {
        use SalaryPaymentStatus::{Due, HandedOver, NotReceived, NothingToPay, Received};
        use Standing::{Earlier, Later, Own};
        let sum = |part: RunPaymentSum| (part.people, part.amount.halalas());
        // The example of the spec §7.
        let mut rows = vec![
            (Own, Due, 1, 526_500),
            (Own, Due, 1, 406_125),
            (Own, Due, 1, 300_000),
            (Own, Due, 1, 720_000),
            (Own, NothingToPay, 1, 0),
            (Own, NothingToPay, 1, -15_000),
        ];
        let before = summarize(true, rows.clone());
        assert_eq!(before.state, RunPaymentState::NotStarted);
        assert_eq!(sum(before.to_pay), (4, 1_952_625));
        assert_eq!(sum(before.below_zero), (1, -15_000));
        rows[0].1 = HandedOver;
        rows[3].1 = HandedOver;
        let partly = summarize(true, rows.clone());
        assert_eq!(partly.state, RunPaymentState::Partly);
        assert_eq!(sum(partly.paid), (2, 1_246_500));
        assert_eq!(sum(partly.due), (2, 706_125));
        assert_eq!(partly.to_pay, before.to_pay);
        rows[1].1 = HandedOver;
        rows[2].1 = HandedOver;
        let done = summarize(true, rows.clone());
        assert_eq!(
            (done.state, done.awaiting_receipt),
            (RunPaymentState::Done, 4)
        );
        // Answers: a confirmed salary stays paid; one that did not arrive opens the month again.
        rows[0].1 = Received;
        rows[1].1 = NotReceived;
        let denied = summarize(true, rows.clone());
        assert_eq!(denied.state, RunPaymentState::Partly);
        assert_eq!(sum(denied.not_received), (1, 406_125));
        assert_eq!((denied.paid.people, denied.awaiting_receipt), (3, 2));
        assert_eq!(denied.to_pay, before.to_pay);
        // What goes with a later salary is no longer due here; what comes from an earlier month stands apart from
        // this month's numbers, but the month is not complete without it.
        rows[1] = (Later { fixed: true }, NotReceived, 1, 406_125);
        let later = summarize(true, rows.clone());
        assert_eq!(later.state, RunPaymentState::Done);
        assert_eq!(sum(later.with_later), (1, 406_125));
        assert_eq!(later.to_pay, before.to_pay);
        rows.push((Earlier, Due, 1, 300_000));
        let earlier = summarize(true, rows.clone());
        assert_eq!(earlier.state, RunPaymentState::Partly);
        assert_eq!(sum(earlier.earlier.due), (1, 300_000));
        assert_eq!((earlier.to_pay, earlier.due), (later.to_pay, later.due));
        // Nobody to pay is complete; a run without records says nothing.
        assert_eq!(
            summarize(true, std::iter::empty()).state,
            RunPaymentState::Done
        );
        let old = summarize(false, rows);
        assert_eq!(old.state, RunPaymentState::NotTracked);
        assert_eq!(sum(old.to_pay), (0, 0));
    }

    #[test]
    fn the_payment_fields_follow_the_method() {
        use PayoutMethod::{BankTransfer, Cash, Cheque};
        let day = |month, day| CivilDate::from_ymd(2026, month, day).unwrap();
        let checked = |method, paid_on, reference: Option<&str>, why: Option<&str>| {
            let input = SalaryPaymentInput {
                payslips: vec![],
                paid_on,
                method,
                reference: reference.map(str::to_owned),
                method_reason: why.map(str::to_owned),
                note: Some("  ".into()),
                idempotency_key: Uuid::nil(),
            };
            check_payment(&input, day(12, 11).as_naive(), day(11, 1).as_naive())
        };
        let why = Some("Synthetic reason");
        let ok = day(12, 1);
        let kept = checked(BankTransfer, ok, Some(" TRX-1 "), None).unwrap();
        assert_eq!(kept.reference.as_deref(), Some("TRX-1"));
        assert_eq!(kept.note, None);
        assert!(checked(Cash, ok, None, why).is_ok());
        assert!(checked(Cheque, ok, Some("17"), why).is_ok());
        let long = "1".repeat(MAX_REFERENCE + 1);
        for (result, expected) in [
            (
                checked(BankTransfer, ok, None, why),
                "reference REFERENCE_REQUIRED, method_reason NOT_ALLOWED",
            ),
            (
                checked(Cheque, ok, None, None),
                "reference REFERENCE_REQUIRED, method_reason METHOD_REASON_REQUIRED",
            ),
            (
                checked(Cash, ok, None, Some("short")),
                "method_reason LENGTH",
            ),
            (checked(Cash, day(12, 12), None, why), "paid_on FUTURE_DATE"),
            (
                checked(Cash, day(10, 31), None, why),
                "paid_on DATE_BEFORE_MONTH",
            ),
            (
                checked(BankTransfer, ok, Some(long.as_str()), None),
                "reference TOO_LONG",
            ),
        ] {
            let codes: Vec<String> = result
                .unwrap_err()
                .details
                .iter()
                .map(|d| format!("{} {}", d.field, d.code))
                .collect();
            assert_eq!(codes.join(", "), expected);
        }
    }

    #[test]
    fn the_people_of_a_save_are_checked() {
        let target = |id: u128| SalaryPaymentTarget {
            payslip_id: Uuid::from_u128(id),
            expected_version: 0,
        };
        let code = |targets: &[SalaryPaymentTarget]| {
            let error = check_targets(targets).unwrap_err();
            format!("{} {}", error.details[0].field, error.details[0].code)
        };
        assert_eq!(code(&[]), "payslips REQUIRED");
        assert_eq!(
            code(&[target(1), target(2), target(1)]),
            "payslips[2] DUPLICATE"
        );
        let many: Vec<SalaryPaymentTarget> = (0..=500).map(target).collect();
        assert_eq!(code(&many), "payslips TOO_MANY");
        assert!(check_targets(&many[1..]).is_ok());
    }
}
