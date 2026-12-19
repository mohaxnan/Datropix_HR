//! Who was paid from a locked run (card T-0150 slice 1, specs/ux/16-pay-the-month.md): HR records the
//! payment it made, for one person or a chosen group, sees who is still due, and undoes a wrong record.
//! Whether the money arrived is in [`crate::receipts`] (slice 2).
//!
//! The system RECORDS payments; it never sends money. Nothing here writes into a run or a payslip.
//! - One locked payslip with a net above zero is one whole amount. It has one open row in
//!   `payroll_salary_places`, or none: then it is still due (migration 0056, partial unique index).
//! - Every change takes the run's row lock first, so two people recording the same person wait for each
//!   other: the second one is refused and nothing of his save is stored.
//! - [`moves`] is the one table of what may be done in which status: the server checks it and the
//!   answer lists it (`allowed_actions`).
//! - Runs locked before migration 0056 are not tracked: nobody in them is shown as unpaid.

use std::collections::{BTreeSet, HashMap, HashSet};

use access::{Caller, Permission, Target};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use jobs::{DomainEvent, EventType};
use kernel::{AppError, CivilDate, ErrorCode, FieldError, Money, Timestamp};
use loans::loans::PayoutMethod;
use people::insights::EmployeeRef;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::payslips::PayslipEmployee;
use crate::receipts;
use crate::runs::{PayrollRun, RunStatus, load, lock_status};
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
    fn of(payable: bool, state: Option<&str>) -> Result<Self, sqlx::Error> {
        match state {
            Some("HANDED_OVER") => Ok(SalaryPaymentStatus::HandedOver),
            Some("RECEIVED") => Ok(SalaryPaymentStatus::Received),
            Some("NOT_RECEIVED") => Ok(SalaryPaymentStatus::NotReceived),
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
}

/// Every allowed move (spec §4); what is not here is refused.
/// The employee's own answer: [`can_answer`].
const fn moves(
    status: SalaryPaymentStatus,
    via: Option<SalaryReceiptVia>,
) -> &'static [SalaryPaymentAction] {
    match (status, via) {
        (SalaryPaymentStatus::NothingToPay, _) => &[],
        (SalaryPaymentStatus::Due, _) => &[SalaryPaymentAction::Record],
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
    fn add(&mut self, people: i64, amount: i64) {
        self.people += people;
        self.amount = Money::from_halalas(self.amount.halalas() + amount);
    }
}

/// The payment of a whole run. Always `to_pay` = `due` + `paid` + `not_received`, and the run's `net_total` =
/// `to_pay` + `below_zero`. All zero when `state` is NOT_TRACKED.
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
}

/// The one place that adds up a run: the payments page passes its rows, the list of runs passes the
/// same rows grouped (status, people, amount). Amounts below zero come apart from zero.
fn summarize(
    tracked: bool,
    parts: impl IntoIterator<Item = (SalaryPaymentStatus, i64, i64)>,
) -> RunPaymentSummary {
    let mut summary = RunPaymentSummary {
        state: RunPaymentState::NotTracked,
        to_pay: RunPaymentSum::default(),
        due: RunPaymentSum::default(),
        paid: RunPaymentSum::default(),
        not_received: RunPaymentSum::default(),
        awaiting_receipt: 0,
        below_zero: RunPaymentSum::default(),
    };
    if !tracked {
        return summary;
    }
    for (status, people, amount) in parts {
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
    let recorded = summary.paid.people + summary.not_received.people;
    summary.state = if summary.due.people == 0 && summary.not_received.people == 0 {
        RunPaymentState::Done
    } else if recorded == 0 {
        RunPaymentState::NotStarted
    } else {
        RunPaymentState::Partly
    };
    summary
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
    type Group = (Uuid, bool, Option<String>, Option<bool>, i64, i64);
    let groups: Vec<Group> = sqlx::query_as(
        "SELECT r.id, r.payments_tracked, s.state, p.net_amount > 0 AS payable, \
                count(p.id) AS people, COALESCE(sum(p.net_amount), 0)::bigint AS amount \
         FROM payroll_runs r \
         LEFT JOIN payroll_payslips p ON r.payments_tracked AND p.tenant_id = r.tenant_id AND p.run_id = r.id \
         LEFT JOIN payroll_salary_places s ON s.tenant_id = p.tenant_id AND s.run_id = p.run_id \
                AND s.employee_id = p.employee_id AND s.closed_at IS NULL \
         WHERE r.tenant_id = $1 AND r.id = ANY($2) \
         GROUP BY r.id, r.payments_tracked, s.state, p.net_amount > 0, p.net_amount < 0",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&locked)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("sum the payments of runs"))?;
    let mut tracked: HashMap<Uuid, bool> = HashMap::new();
    let mut parts: HashMap<Uuid, Vec<(SalaryPaymentStatus, i64, i64)>> = HashMap::new();
    for (run, is_tracked, state, payable, people, amount) in groups {
        tracked.insert(run, is_tracked);
        let status = SalaryPaymentStatus::of(payable == Some(true), state.as_deref())
            .map_err(query_failed("decode the payments of runs"))?;
        parts.entry(run).or_default().push((status, people, amount));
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
    /// How a salary may be paid now (Art. 90): BANK_TRANSFER, and CASH with a recorded exemption. Payments recorded
    /// before keep their method.
    #[serde(default)]
    pub methods: Vec<PayoutMethod>,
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
}

// --- what is sent -------------------------------------------------------------------------------

/// One amount of a change, as the caller saw it.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SalaryPaymentTarget {
    /// A payslip of this run.
    pub payslip_id: Uuid,
    /// `version` of the row on the screen.
    pub expected_version: i32,
}

/// One payment, or the same payment for several people: one date, one method, one reference. The money was
/// given or sent BEFORE this is saved; the system sends nothing. Refusals name the person as
/// `payslips[n]`, and then nothing is stored: 400 OWN_SALARY, NOT_IN_RUN, DUPLICATE; 409 ALREADY_PAID,
/// NOTHING_TO_PAY, STALE (the row changed since it was read). 400 `payslips` REQUIRED (an empty list) or
/// TOO_MANY.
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
/// RECEIVED_BY_EMPLOYEE when he confirmed it himself, RECEIPT_RECORDED when a signed sheet must be taken back first.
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
    if targets.is_empty() {
        return Err(invalid("payslips", "REQUIRED"));
    }
    if targets.len() > MAX_PAYMENTS {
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

/// One payslip of a tracked run and its open place.
pub(crate) struct Amount {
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

fn to_amount(row: &sqlx::postgres::PgRow) -> Result<Amount, sqlx::Error> {
    let net: i64 = row.try_get("net_amount")?;
    let state: Option<String> = row.try_get("state")?;
    let status = SalaryPaymentStatus::of(net > 0, state.as_deref())?;
    let via: Option<String> = row.try_get("receipt_via")?;
    let answered = matches!(
        status,
        SalaryPaymentStatus::Received | SalaryPaymentStatus::NotReceived
    );
    Ok(Amount {
        payslip_id: row.try_get("payslip_id")?,
        employee_id: row.try_get("employee_id")?,
        net,
        status,
        via: via.as_deref().map(SalaryReceiptVia::from_db).transpose()?,
        version: row.try_get("version")?,
        changed_at: row.try_get("changed_at")?,
        place_id: row.try_get("place_id")?,
        payment: if state.is_some() {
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
    })
}

/// The amounts of a run (or of one person in it), by employee code.
pub(crate) async fn amounts_of(
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_id: Option<Uuid>,
) -> Result<Vec<Amount>, AppError> {
    let rows = sqlx::query(
        "SELECT p.id AS payslip_id, p.employee_id, p.net_amount, s.id AS place_id, s.state, s.paid_on, s.method, \
                s.reference, s.method_reason, s.note, rec.by_membership_id AS recorded_by, rec.at AS recorded_at, \
                COALESCE(newest.seq, 0) AS version, newest.at AS changed_at, s.receipt_via, \
                answer.received_on, answer.note AS answer_note, answer.at AS answered_at, \
                answer.by_membership_id AS answered_by, \
                EXISTS (SELECT 1 FROM payroll_payment_events d WHERE d.tenant_id = s.tenant_id AND d.run_id = s.run_id \
                    AND d.employee_id = s.employee_id AND d.place_id = s.id AND d.kind = 'NOT_RECEIVED') AS denied, \
                (SELECT max(d.at) FROM payroll_payment_events d WHERE d.tenant_id = p.tenant_id AND d.run_id = p.run_id \
                    AND d.employee_id = p.employee_id AND d.kind = 'NOT_RECEIVED') AS denied_at \
         FROM payroll_payslips p \
         LEFT JOIN payroll_salary_places s ON s.tenant_id = p.tenant_id AND s.run_id = p.run_id \
                AND s.employee_id = p.employee_id AND s.closed_at IS NULL \
         LEFT JOIN payroll_payment_events rec ON rec.tenant_id = s.tenant_id AND rec.run_id = s.run_id \
                AND rec.employee_id = s.employee_id AND rec.place_id = s.id AND rec.kind = 'RECORDED' \
         LEFT JOIN LATERAL (SELECT e.seq, e.at FROM payroll_payment_events e \
                             WHERE e.tenant_id = p.tenant_id AND e.run_id = p.run_id AND e.employee_id = p.employee_id \
                             ORDER BY e.seq DESC LIMIT 1) newest ON true \
         LEFT JOIN LATERAL (SELECT e.received_on, e.note, e.at, e.by_membership_id FROM payroll_payment_events e \
                             WHERE e.tenant_id = s.tenant_id AND e.run_id = s.run_id AND e.employee_id = s.employee_id \
                               AND e.place_id = s.id AND e.kind = s.state \
                             ORDER BY e.seq DESC LIMIT 1) answer ON true \
         WHERE p.tenant_id = $1 AND p.run_id = $2 AND ($3::uuid IS NULL OR p.employee_id = $3) \
         ORDER BY p.employee_code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the payments of a run"))?;
    rows.iter()
        .map(to_amount)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode the payments of a run"))
}

/// The caller's own employee record and whether he may record payments.
struct Viewer {
    own: Option<Uuid>,
    records: bool,
}

impl Viewer {
    async fn of(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<Self, AppError> {
        let principal = &caller.principal;
        let own = people::directory::employee_of_membership(tx, principal.membership_id).await?;
        let grants = caller.access.grants(tx, principal, PAYMENT_RECORD).await?;
        Ok(Viewer {
            own,
            records: grants.covers(principal, &Target::Tenant),
        })
    }
}

async fn names_of(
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
    run: &PayrollRun,
    amounts: Vec<Amount>,
) -> Result<Vec<RunPaymentItem>, AppError> {
    let employees: Vec<Uuid> = amounts.iter().map(|a| a.employee_id).collect();
    let mut facts: HashMap<Uuid, PayslipEmployee> = people::payroll::row_facts(tx, &employees)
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
            SalaryPaymentStatus::Due => amount
                .changed_at
                .map(Timestamp::from_datetime)
                .or(run.locked_at),
            _ => None,
        };
        items.push(RunPaymentItem {
            payslip_id: amount.payslip_id,
            employee: facts
                .remove(&amount.employee_id)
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
            allowed_actions: if viewer.records && !is_own {
                moves(amount.status, amount.via).to_vec()
            } else {
                Vec::new()
            },
            is_own,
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
    caller.require(&mut tx, RUN_READ).await?;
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
    let viewer = Viewer::of(tx, caller).await?;
    let mut amounts = amounts_of(tx, run.id, None).await?;
    let summary = summarize(true, amounts.iter().map(|a| (a.status, 1, a.net)));
    if let Some(only) = only {
        amounts.retain(|amount| only.contains(&amount.payslip_id));
    }
    Ok(RunPayments {
        run_id: run.id,
        month: run.month.clone(),
        summary,
        items: items_of(tx, &viewer, run, amounts).await?,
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
    caller.require(&mut tx, RUN_READ).await?;
    let found: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT run_id, employee_id FROM payroll_payslips WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(payslip_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find the payslip of a payment"))?;
    let (run_id, employee_id) = found.ok_or_else(AppError::not_found)?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::internal)?;
    require_tracked(&run)?;
    let viewer = Viewer::of(&mut tx, caller).await?;
    let amounts = amounts_of(&mut tx, run_id, Some(employee_id)).await?;
    let item = items_of(&mut tx, &viewer, &run, amounts)
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    let events = events_of(&mut tx, run_id, employee_id).await?;
    tx.commit().await?;
    Ok(SalaryPaymentHistory {
        run_id,
        month: run.month,
        locked_at: run.locked_at.ok_or_else(AppError::internal)?,
        item,
        events,
    })
}

/// An event as stored, nobody named yet.
struct Step {
    kind: SalaryPaymentEventKind,
    at: DateTime<Utc>,
    by: Uuid,
    reason: Option<String>,
    received_on: Option<NaiveDate>,
    note: Option<String>,
    payment: StoredPayment,
}

fn to_step(row: &sqlx::postgres::PgRow) -> Result<Step, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    Ok(Step {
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
    type Found = (
        Uuid,
        i64,
        Option<String>,
        Option<NaiveDate>,
        Option<String>,
        Option<String>,
        i32,
    );
    let rows: Vec<Found> = sqlx::query_as(
        "SELECT r.id, p.net_amount, s.state, s.paid_on, s.method, s.receipt_via, \
                COALESCE((SELECT max(e.seq) FROM payroll_payment_events e WHERE e.tenant_id = p.tenant_id \
                            AND e.run_id = p.run_id AND e.employee_id = p.employee_id), 0) AS version \
         FROM payroll_runs r \
         JOIN payroll_payslips p ON p.tenant_id = r.tenant_id AND p.run_id = r.id AND p.employee_id = $2 \
         LEFT JOIN payroll_salary_places s ON s.tenant_id = p.tenant_id AND s.run_id = p.run_id \
                AND s.employee_id = p.employee_id AND s.closed_at IS NULL \
         WHERE r.tenant_id = $1 AND r.id = ANY($3) AND r.payments_tracked",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(runs)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the payments of an employee"))?;
    rows.into_iter()
        .map(|(run, net, state, paid_on, method, via, version)| {
            let status = SalaryPaymentStatus::of(net > 0, state.as_deref())?;
            let receipt_via = via.as_deref().map(SalaryReceiptVia::from_db).transpose()?;
            let payment = PayslipPayment {
                status,
                paid_on: paid_on.map(CivilDate::from_naive),
                method: method.as_deref().map(method_from_db).transpose()?,
                receipt_via,
                can_answer: can_answer(status, receipt_via),
                version,
            };
            Ok((run, payment))
        })
        .collect::<Result<HashMap<_, _>, sqlx::Error>>()
        .map_err(query_failed("decode the payments of an employee"))
}

/// The employees of a run whose money must not be sent again (the bank file leaves them out). Empty for a
/// run that is not tracked.
pub(crate) async fn paid_in(tx: &mut TenantTx, run_id: Uuid) -> Result<BTreeSet<Uuid>, AppError> {
    let paid: Vec<Uuid> = sqlx::query_scalar(
        "SELECT employee_id FROM payroll_salary_places \
         WHERE tenant_id = $1 AND run_id = $2 AND closed_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who is paid in a run"))?;
    Ok(paid.into_iter().collect())
}

// --- change -------------------------------------------------------------------------------------

/// One save, as its events tell it: what makes a repeat the same save.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Save {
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
        "SELECT e.run_id, e.kind, e.reason, e.received_on, e.note AS answer_note, p.id AS payslip_id, \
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
        Some(_) => Err(conflict(
            "This key was already used for something else.",
            "idempotency_key",
            "KEY_REUSED",
        )),
    }
}

/// Why `action` is refused for this amount, or None. The codes are those of the spec §4.1.
fn refusal(
    amount: &Amount,
    action: SalaryPaymentAction,
    expected_version: i32,
) -> Option<&'static str> {
    if !moves(amount.status, amount.via).contains(&action) {
        return Some(match (action, amount.status) {
            (_, SalaryPaymentStatus::NothingToPay) => "NOTHING_TO_PAY",
            // Here the status is not DUE: it was recorded, answered or not.
            (SalaryPaymentAction::Record, _) => "ALREADY_PAID",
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
    (amount.version != expected_version).then_some("STALE")
}

fn refused_people(details: Vec<FieldError>) -> AppError {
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
    .bind(save.kind.db_value())
    .bind(save.reason.as_deref())
    .bind(key)
    .bind(caller.principal.membership_id)
    .bind(save.received_on)
    .bind(save.note.as_deref())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("add payment events"))?;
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
    caller.require(&mut tx, PAYMENT_RECORD).await?;
    check_targets(&input.payslips)?;
    let run = lock_status(&mut tx, run_id).await?;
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
        let places = hand_over(&mut tx, run_id, &amounts, &fields).await?;
        log_save(&mut tx, caller, meta, &save, Some(key), &places, &amounts).await?;
        receipts::tell_paid(&mut tx, &run, &places).await?;
    }
    receipts::finish(tx, caller, &run, &save).await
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
    if run.payment.is_some_and(|payment| payment.due.people > 0) {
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

/// The new places of `amounts`, handed over.
async fn hand_over(
    tx: &mut TenantTx,
    run_id: Uuid,
    amounts: &[Amount],
    fields: &PaymentFields,
) -> Result<Vec<Uuid>, AppError> {
    let payslips: Vec<Uuid> = amounts.iter().map(|a| a.payslip_id).collect();
    sqlx::query_scalar(
        "INSERT INTO payroll_salary_places \
           (tenant_id, run_id, employee_id, amount, state, paid_on, method, reference, method_reason, note) \
         SELECT tenant_id, run_id, employee_id, net_amount, 'HANDED_OVER', $4::date, $5::text, $6::text, $7::text, \
                $8::text \
         FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 AND id = ANY($3) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(&payslips)
    .bind(fields.paid_on)
    .bind(fields.method.db_value())
    .bind(fields.reference.as_deref())
    .bind(fields.method_reason.as_deref())
    .bind(fields.note.as_deref())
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
    caller.require(&mut tx, PAYMENT_RECORD).await?;
    check_targets(&input.payslips)?;
    let reason = input.reason.trim();
    if !REASON.contains(&reason.chars().count()) {
        return Err(invalid("reason", "LENGTH"));
    }
    let run = lock_status(&mut tx, run_id).await?;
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
        let places: Vec<Uuid> = amounts.iter().filter_map(|a| a.place_id).collect();
        sqlx::query(
            "UPDATE payroll_salary_places SET closed_at = clock_timestamp(), closed_as = 'UNDONE' \
             WHERE tenant_id = $1 AND id = ANY($2)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&places)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("undo payments"))?;
        log_save(&mut tx, caller, meta, &save, Some(key), &places, &amounts).await?;
        receipts::tell_undone(&mut tx, &run, &amounts).await?;
    }
    receipts::finish(tx, caller, &run, &save).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amount(status: SalaryPaymentStatus, via: Option<SalaryReceiptVia>, version: i32) -> Amount {
        Amount {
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
        }
    }

    #[test]
    fn every_move_that_is_not_in_the_table_is_refused_with_its_code() {
        use SalaryPaymentAction::{Record, RecordReceipt, Undo, UndoReceipt};
        use SalaryPaymentStatus::{Due, HandedOver, NotReceived, NothingToPay, Received};
        let himself = Some(SalaryReceiptVia::Employee);
        let sheet = Some(SalaryReceiptVia::SignedSheet);
        let nothing = Some("NOTHING_TO_PAY");
        let (stale, paid) = (Some("STALE"), Some("ALREADY_PAID"));
        let (received, his) = (Some("ALREADY_RECEIVED"), Some("RECEIVED_BY_EMPLOYEE"));
        let actions = [Record, Undo, RecordReceipt, UndoReceipt];
        for (status, via, expected) in [
            (NothingToPay, None, [nothing; 4]),
            (Due, None, [None, stale, stale, stale]),
            (HandedOver, None, [paid, None, None, stale]),
            (NotReceived, None, [paid, None, None, stale]),
            (Received, himself, [paid, his, received, his]),
            (
                Received,
                sheet,
                [paid, Some("RECEIPT_RECORDED"), received, None],
            ),
        ] {
            let now = amount(status, via, 3);
            for (action, expected) in actions.into_iter().zip(expected) {
                assert_eq!(refusal(&now, action, 3), expected, "{status:?} {action:?}");
                // An old page never changes anything.
                assert!(refusal(&now, action, 1).is_some(), "{status:?} {action:?}");
            }
        }
    }

    #[test]
    fn the_numbers_add_up_and_name_the_state() {
        use SalaryPaymentStatus::{Due, HandedOver, NotReceived, NothingToPay, Received};
        let sum = |part: RunPaymentSum| (part.people, part.amount.halalas());
        // The example of the spec §7.
        let mut rows = vec![
            (Due, 1, 526_500),
            (Due, 1, 406_125),
            (Due, 1, 300_000),
            (Due, 1, 720_000),
            (NothingToPay, 1, 0),
            (NothingToPay, 1, -15_000),
        ];
        let before = summarize(true, rows.clone());
        assert_eq!(before.state, RunPaymentState::NotStarted);
        assert_eq!(sum(before.to_pay), (4, 1_952_625));
        assert_eq!(sum(before.below_zero), (1, -15_000));
        rows[0].0 = HandedOver;
        rows[3].0 = HandedOver;
        let partly = summarize(true, rows.clone());
        assert_eq!(partly.state, RunPaymentState::Partly);
        assert_eq!(sum(partly.paid), (2, 1_246_500));
        assert_eq!(sum(partly.due), (2, 706_125));
        assert_eq!(partly.to_pay, before.to_pay);
        rows[1].0 = HandedOver;
        rows[2].0 = HandedOver;
        let done = summarize(true, rows.clone());
        assert_eq!(
            (done.state, done.awaiting_receipt),
            (RunPaymentState::Done, 4)
        );
        // Answers: a confirmed salary stays paid; one that did not arrive opens the month again.
        rows[0].0 = Received;
        rows[1].0 = NotReceived;
        let denied = summarize(true, rows.clone());
        assert_eq!(denied.state, RunPaymentState::Partly);
        assert_eq!(sum(denied.not_received), (1, 406_125));
        assert_eq!((denied.paid.people, denied.awaiting_receipt), (3, 2));
        assert_eq!(denied.to_pay, before.to_pay);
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
