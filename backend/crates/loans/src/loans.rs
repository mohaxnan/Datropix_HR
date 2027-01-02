//! Loans and salary advances (cards T-0122, T-0154): request (the loan, its installment schedule
//! and its approvals request in ONE transaction, after the company policy's eligibility checks) →
//! the decision job makes it ACTIVE (or REJECTED / CANCELLED) → HR records the payment made outside
//! the system → payroll deducts one installment per month → COMPLETED. HR can settle early, postpone
//! or reschedule ([`crate::lifecycle`]); the end-of-service settlement deducts what is outstanding.
//!
//! Outstanding = the SCHEDULED installments of an ACTIVE loan. An installment already held by a
//! calculated payroll run stays with that run (it is deducted when the run is locked), so early
//! settlement and end of service settle only the installments no run holds.

use std::collections::{BTreeMap, HashMap};

use access::Caller;
use approvals::money::ShareBand;
use approvals::requests::SubmitInput;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Money, PageInfo, PageRequest, Timestamp};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::additions::{LoanAddition, MAX_TEXT};
use crate::consent::{self, LoanConsentCheck, LoanConsentState};
use crate::month_changes::{fill_for_reader, fill_skipped};
use crate::policy::{self, CheckOutcome, EligibilityCode, LoanPreview};
use crate::repeat;
use crate::schedule::{Planned, month_start, plan, plan_by_amount};
use crate::types::{self, LoanPayoutWay, LoanTypeRef};
use crate::{
    APPROVAL_TYPE_CODE, LOAN_MANAGE, LOAN_READ, LOAN_REQUEST, LOAN_REQUEST_ON_BEHALF, Loans,
    conflict, ensure_setup, field_error, invalid, query_failed, require_on_employee,
};

pub const LOAN_REQUESTED: Action = Action::new("loans.loan.request");
pub const LOAN_SETTLED: Action = Action::new("loans.loan.settle_early");
pub const LOAN_ADDED_TO: Action = Action::new("loans.loan.add_to");
/// Largest principal: 10 million SAR.
pub const MAX_PRINCIPAL: i64 = 1_000_000_000;
/// Smallest principal: 1 SAR.
pub const MIN_PRINCIPAL: i64 = 100;
pub const MAX_INSTALLMENTS: i32 = 120;
const MAX_NOTE: usize = 500;

/// The derived stage (spec 13 §1) as SQL over a `loans` row.
macro_rules! stage_sql {
    ($p:literal) => {
        concat!(
            "(CASE WHEN ",
            $p,
            "status = 'PENDING' THEN 'AWAITING_APPROVAL' WHEN ",
            $p,
            "status = 'ACTIVE' AND ",
            $p,
            "payout_required AND ",
            $p,
            "disbursed_on IS NULL THEN 'AWAITING_PAYOUT' WHEN ",
            $p,
            "status = 'ACTIVE' THEN 'REPAYING' WHEN ",
            $p,
            "completed_via = 'FORGIVEN' THEN 'FORGIVEN' WHEN ",
            $p,
            "status = 'COMPLETED' THEN 'REPAID' ELSE ",
            $p,
            "status END)"
        )
    };
}
pub(crate) use stage_sql;

macro_rules! loan_columns {
    () => {
        "id, employee_id, kind, principal, installment_count, first_month, status, completed_via, \
         approval_request_id, note, decided_at, completed_at, created_at, payout_required, disbursed_on, \
         disbursement_method, disbursement_ref, disbursement_note, disbursement_recorded_at, schedule_version, \
         payout_way, payout_run_id, payout_due_on, guarantor_names, \
         consent_at, date_trunc('month', now() AT TIME ZONE 'Asia/Riyadh')::date AS current_month"
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanKind {
    /// A loan repaid over several months.
    Loan,
    /// A salary advance (usually one installment).
    Advance,
}

impl LoanKind {
    pub const fn db_value(self) -> &'static str {
        match self {
            LoanKind::Loan => "LOAN",
            LoanKind::Advance => "ADVANCE",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "LOAN" => Some(LoanKind::Loan),
            "ADVANCE" => Some(LoanKind::Advance),
            _ => None,
        }
    }

    /// (Arabic, English) name, as the loan pages call it (T-0278 S10).
    pub const fn names(self) -> (&'static str, &'static str) {
        match self {
            LoanKind::Loan => ("سلفة", "Loan"),
            LoanKind::Advance => ("سلفة على الراتب", "Salary advance"),
        }
    }

    /// The kind whose installments have this line code.
    pub fn of_line_code(code: &str) -> Option<Self> {
        [LoanKind::Loan, LoanKind::Advance]
            .into_iter()
            .find(|kind| kind.line_code() == code)
    }

    /// The payslip line code of its installments.
    pub const fn line_code(self) -> &'static str {
        match self {
            LoanKind::Loan => "LOAN_INSTALLMENT",
            LoanKind::Advance => "ADVANCE_RECOVERY",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanStatus {
    /// Waiting for the approval decision.
    Pending,
    /// Approved: installments are deducted in payroll (once paid out, T-0154).
    Active,
    /// Fully repaid or settled.
    Completed,
    Rejected,
    Cancelled,
}

impl LoanStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            LoanStatus::Pending => "PENDING",
            LoanStatus::Active => "ACTIVE",
            LoanStatus::Completed => "COMPLETED",
            LoanStatus::Rejected => "REJECTED",
            LoanStatus::Cancelled => "CANCELLED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "PENDING" => Some(LoanStatus::Pending),
            "ACTIVE" => Some(LoanStatus::Active),
            "COMPLETED" => Some(LoanStatus::Completed),
            "REJECTED" => Some(LoanStatus::Rejected),
            "CANCELLED" => Some(LoanStatus::Cancelled),
            _ => None,
        }
    }
}

/// The one vocabulary of a loan's life (spec 13 §1, D1), derived from the status and the payment
/// record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanStage {
    AwaitingApproval,
    /// Approved; the payment to the employee is not recorded yet.
    AwaitingPayout,
    Repaying,
    Repaid,
    /// Closed, and a part or all of it was forgiven ([`Loan::forgiven`], T-0279 S4): never REPAID.
    Forgiven,
    Rejected,
    Cancelled,
}

impl LoanStage {
    pub const fn db_value(self) -> &'static str {
        match self {
            LoanStage::AwaitingApproval => "AWAITING_APPROVAL",
            LoanStage::AwaitingPayout => "AWAITING_PAYOUT",
            LoanStage::Repaying => "REPAYING",
            LoanStage::Repaid => "REPAID",
            LoanStage::Forgiven => "FORGIVEN",
            LoanStage::Rejected => "REJECTED",
            LoanStage::Cancelled => "CANCELLED",
        }
    }

    pub fn of(
        status: LoanStatus,
        via: Option<CompletedVia>,
        payout_required: bool,
        disbursed: bool,
    ) -> Self {
        match status {
            LoanStatus::Pending => LoanStage::AwaitingApproval,
            LoanStatus::Active if payout_required && !disbursed => LoanStage::AwaitingPayout,
            LoanStatus::Active => LoanStage::Repaying,
            LoanStatus::Completed if via == Some(CompletedVia::Forgiven) => LoanStage::Forgiven,
            LoanStatus::Completed => LoanStage::Repaid,
            LoanStatus::Rejected => LoanStage::Rejected,
            LoanStatus::Cancelled => LoanStage::Cancelled,
        }
    }
}

/// How a completed loan was closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CompletedVia {
    /// The last installment was deducted by a locked payroll run.
    Payroll,
    /// HR settled the rest early.
    EarlySettlement,
    /// The end-of-service settlement deducted the rest.
    Eos,
    /// A part or all of it was forgiven, whatever closed what was left (T-0279 S4).
    Forgiven,
}

impl CompletedVia {
    pub const fn db_value(self) -> &'static str {
        match self {
            CompletedVia::Payroll => "PAYROLL",
            CompletedVia::EarlySettlement => "EARLY_SETTLEMENT",
            CompletedVia::Eos => "EOS",
            CompletedVia::Forgiven => "FORGIVEN",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "PAYROLL" => Some(CompletedVia::Payroll),
            "EARLY_SETTLEMENT" => Some(CompletedVia::EarlySettlement),
            "EOS" => Some(CompletedVia::Eos),
            "FORGIVEN" => Some(CompletedVia::Forgiven),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InstallmentStatus {
    /// Still to be repaid.
    Scheduled,
    /// Deducted by a locked payroll run.
    Deducted,
    /// Settled early or by the end-of-service settlement.
    Settled,
    /// Forgiven by the company: no longer owed, never paid (T-0279 S4).
    Forgiven,
    /// The loan was rejected or cancelled, or the installment was rescheduled.
    Cancelled,
}

impl InstallmentStatus {
    fn from_db(value: &str) -> Option<Self> {
        match value {
            "SCHEDULED" => Some(InstallmentStatus::Scheduled),
            "DEDUCTED" => Some(InstallmentStatus::Deducted),
            "SETTLED" => Some(InstallmentStatus::Settled),
            "FORGIVEN" => Some(InstallmentStatus::Forgiven),
            "CANCELLED" => Some(InstallmentStatus::Cancelled),
            _ => None,
        }
    }
}

/// What the schedule shows for one installment (spec 13 §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InstallmentState {
    Scheduled,
    /// Held by a calculated payroll run.
    InRun,
    Deducted,
    /// Its month passed and payroll could not hold it (Art. 93 half-wage cap).
    Carried,
    Postponed,
    SettledEarly,
    SettledEos,
    Forgiven,
    Cancelled,
    /// Replaced by a new schedule version.
    Rescheduled,
}

/// How a payment was made (outside the system).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayoutMethod {
    BankTransfer,
    Cash,
    Cheque,
}

impl PayoutMethod {
    pub const fn db_value(self) -> &'static str {
        match self {
            PayoutMethod::BankTransfer => "BANK_TRANSFER",
            PayoutMethod::Cash => "CASH",
            PayoutMethod::Cheque => "CHEQUE",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "BANK_TRANSFER" => Some(PayoutMethod::BankTransfer),
            "CASH" => Some(PayoutMethod::Cash),
            "CHEQUE" => Some(PayoutMethod::Cheque),
            _ => None,
        }
    }
}

/// One installment of the schedule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanInstallment {
    pub seq: i32,
    /// `YYYY-MM`: the payroll month it is deducted in.
    pub due_month: String,
    pub amount: Money,
    pub status: InstallmentStatus,
    /// The payroll run that holds (calculated) or deducted it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payroll_run_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub closed_at: Option<Timestamp>,
    pub state: InstallmentState,
    /// The schedule version that created it.
    pub schedule_version: i32,
    /// `YYYY-MM` it was due in before it was postponed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub postponed_from_month: Option<String>,
    /// The skipped month this month was added for ([`LoanSkippedMonth::id`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added_by_skip_id: Option<Uuid>,
    /// The money of an early payment, written beside the new plan of the rest: no installment of its month.
    #[serde(skip)]
    pub(crate) early_payment: bool,
}

/// A month of the schedule that takes 0 (T-0279): the payroll officer or the company skipped it, or it was postponed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanSkippedMonth {
    pub id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    /// What the month would have taken, and gets back when the skip is undone.
    pub skipped_amount: Money,
    /// It used the yearly postponement limit; undone, it gives its count back.
    pub counted: bool,
    /// The undo would be saved now, for this reader: he may change the loan, the added month can go, and
    /// neither the month's run nor a run that holds a moved installment was sent, approved, locked or skipped. The consent
    /// rule counts only for a reader who may see the employee's pay; for others the undo can still answer
    /// CONSENT_REQUIRED.
    pub can_undo: bool,
    pub skipped_at: Timestamp,
    /// Who skipped it. Left out in the employee's view of his own loan, and for a user without an employee record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_by: Option<EmployeeRef>,
    #[serde(skip)]
    pub(crate) skipped_by_membership_id: Option<Uuid>,
}

/// The last skip, undo or amount change of the loan (T-0279).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanMonthChange {
    /// MONTH_SKIPPED, SKIP_UNDONE or AMOUNT_CHANGED.
    pub kind: crate::timeline::LoanEventKind,
    /// `YYYY-MM`.
    pub month: String,
    pub at: Timestamp,
    /// As [`LoanSkippedMonth::skipped_by`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<EmployeeRef>,
    #[serde(skip)]
    pub(crate) by_membership_id: Option<Uuid>,
}

/// The recorded payment of the loan to the employee (made outside the system). Date, method and
/// reference are the valid ones: those of the last correction, if there was one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanDisbursement {
    pub paid_on: CivilDate,
    pub method: PayoutMethod,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reference: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    /// When the payment was first recorded.
    pub recorded_at: Timestamp,
    /// What was recorded first. Left out when nothing was corrected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_entry: Option<LoanPayoutEntry>,
    /// Every correction, oldest first. Left out when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub corrections: Vec<LoanPayoutCorrection>,
}

/// The payout as it was first recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanPayoutEntry {
    pub paid_on: CivilDate,
    pub method: PayoutMethod,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reference: Option<String>,
}

/// One correction of the payout record: the complete corrected values and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanPayoutCorrection {
    pub paid_on: CivilDate,
    pub method: PayoutMethod,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reference: Option<String>,
    pub reason: String,
    pub corrected_at: Timestamp,
}

impl LoanDisbursement {
    /// Shows `correction` as the valid record and keeps what was recorded first.
    fn correct(&mut self, correction: LoanPayoutCorrection) {
        if self.first_entry.is_none() {
            self.first_entry = Some(LoanPayoutEntry {
                paid_on: self.paid_on,
                method: self.method,
                reference: self.reference.clone(),
            });
        }
        self.paid_on = correction.paid_on;
        self.method = correction.method;
        self.reference.clone_from(&correction.reference);
        self.corrections.push(correction);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanNextInstallment {
    /// `YYYY-MM`.
    pub due_month: String,
    pub amount: Money,
}

/// A loan or salary advance with its schedule and balance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Loan {
    pub id: Uuid,
    pub employee_id: Uuid,
    /// The rule its type follows.
    pub kind: LoanKind,
    /// The company's type, by the names it has today. Always sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loan_type: Option<LoanTypeRef>,
    pub principal: Money,
    pub installment_count: i32,
    /// `YYYY-MM` of the first installment.
    pub first_month: String,
    pub status: LoanStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub completed_via: Option<CompletedVia>,
    /// `/v1/approvals/requests/{id}`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    /// Deducted by payroll or settled.
    pub repaid: Money,
    /// Forgiven by the company (T-0279 S4): no longer owed and never paid, so not in `repaid`. 0 when nothing was. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub forgiven: Money,
    /// What is still owed although the rest was forgiven: a payroll run held it then, and deducts it, or gives it back open when it
    /// is returned or deleted; then it can be forgiven too. 0 once the loan is closed. Null when nothing was forgiven. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub open_after_forgiving: Option<Money>,
    /// Still to be repaid: paid-out ACTIVE loans only, 0 otherwise.
    pub outstanding: Money,
    /// Approved but not paid out yet (stage AWAITING_PAYOUT): the amount to pay out, not owed yet.
    /// Left out in every other stage.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub awaiting_payout_amount: Option<Money>,
    /// The description given with the request. It never changes afterwards; what is added later is in `additions`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    /// The names of the guarantors given with the request (T-0279 S3). They never change afterwards; what is added later is in
    /// `additions`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub guarantor_names: Option<String>,
    /// What was added to the guarantors and the description after the request was sent, oldest first. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub additions: Vec<LoanAddition>,
    /// What a month takes, for a list: the amount most open installments have, of two equally frequent ones the larger; of a loan
    /// with no open installment, the same over the ones it had. Null without a schedule. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub monthly_amount: Option<Money>,
    /// `YYYY-MM` of the first installment in the schedule as it is now (`first_month` is the one requested). An early payment is no
    /// month. Of a loan forgiven before a month took anything: the first month of the schedule that held last. Null without a
    /// schedule. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub first_deduction_month: Option<String>,
    /// `YYYY-MM` of the last one. Null without a schedule. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub last_deduction_month: Option<String>,
    pub installments: Vec<LoanInstallment>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub completed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub stage: LoanStage,
    /// The recorded payment; null while not paid out (and for loans from before T-0154).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub disbursement: Option<LoanDisbursement>,
    /// How it is paid out (T-0279 S5); changed with `changeLoanPayoutWay` until it is paid. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub payout_way: LoanPayoutWay,
    /// The ways its type allows now, and its own. OUTSIDE also for an employee who is known to leave, read by who may change
    /// the way. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub payout_ways: Vec<LoanPayoutWay>,
    /// Only with `payout_way` IN_RUN: the payroll run whose payslip pays it out. Without `disbursement` that salary is not
    /// paid yet. Null while no calculated run has it. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub payout_run_id: Option<Uuid>,
    /// Only with `payout_way` OUTSIDE: the day it is to be paid by hand, as stated with `changeLoanPayoutWay` (T-0279 S3). It stays
    /// after the payment. Null when nobody stated one. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub payout_due_on: Option<CivilDate>,
    /// Revision of the schedule; sent back by postpone / reschedule / settle.
    pub schedule_version: i32,
    /// Open installments a calculated payroll run already holds (part of `outstanding`).
    pub in_payroll: Money,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next_installment: Option<LoanNextInstallment>,
    /// An open installment falls after the employee's end-of-service month.
    pub ends_after_exit: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub consent_at: Option<Timestamp>,
    /// Whether the employee's consent is needed and there (T-0228). Only of a PENDING or ACTIVE loan with open
    /// installments, and only when loans are read or requested; left out otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent_check: Option<LoanConsentCheck>,
    /// Signed papers that can be opened or are still being checked (T-0208): `/v1/files`, owner type
    /// `loan_paper`, for the employee and HR.
    #[serde(default)]
    pub file_count: i64,
    /// Papers nobody can open: harmful, or the check could not be done.
    #[serde(default)]
    pub unusable_file_count: i64,
    /// Files that came with the request and can be opened or are still being checked (T-0279 S3): `/v1/files`, owner type
    /// `loan_request_file`, for who opens the signed papers. They are never the signed consent.
    #[serde(default)]
    pub request_file_count: i64,
    /// Files of the request nobody can open.
    #[serde(default)]
    pub unusable_request_file_count: i64,
    /// The months that take 0, in month order (T-0279). A month that got an installment again is not here.
    #[serde(default)]
    pub skipped_months: Vec<LoanSkippedMonth>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_month_change: Option<LoanMonthChange>,
    /// Only in the answer to a request: true when its `idempotency_key` was used before, so this is the loan stored then, as it is
    /// now, and nothing was written. Left out otherwise.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub repeated: bool,
    /// Pre-0036 loans need no payment record (internal).
    #[serde(skip)]
    pub payout_required: bool,
}

impl Loan {
    /// The free SCHEDULED installments (no payroll run holds them), by month then seq.
    pub(crate) fn free(&self) -> Vec<&LoanInstallment> {
        let mut free: Vec<&LoanInstallment> = self
            .installments
            .iter()
            .filter(|i| i.status == InstallmentStatus::Scheduled && i.payroll_run_id.is_none())
            .collect();
        free.sort_by(|a, b| (&a.due_month, a.seq).cmp(&(&b.due_month, b.seq)));
        free
    }

    /// [`Loan::monthly_amount`] in halalas.
    pub(crate) fn monthly(&self) -> Option<i64> {
        self.monthly_amount.map(Money::halalas)
    }
}

/// The installments that say what the schedule is: the open ones, else the ones it was repaid with, else (never paid out) all it
/// had. Never the money of an early payment, and a forgiven month only when nothing was repaid.
fn schedule_rows(installments: &[LoanInstallment], open: bool) -> Vec<&LoanInstallment> {
    fn rows(
        installments: &[LoanInstallment],
        keep: impl Fn(InstallmentStatus) -> bool,
    ) -> Vec<&LoanInstallment> {
        let rows = installments.iter().filter(|i| !i.early_payment);
        rows.filter(|i| keep(i.status)).collect()
    }
    let scheduled = rows(installments, |status| {
        status == InstallmentStatus::Scheduled
    });
    if open && !scheduled.is_empty() {
        return scheduled;
    }
    let taken = rows(installments, |status| {
        !matches!(
            status,
            InstallmentStatus::Cancelled | InstallmentStatus::Forgiven
        )
    });
    if !taken.is_empty() {
        return taken;
    }
    let standing = rows(installments, |status| {
        status != InstallmentStatus::Cancelled
    });
    if standing.is_empty() {
        rows(installments, |_| true)
    } else {
        standing
    }
}

/// See [`Loan::first_deduction_month`]. What was forgiven is the schedule only together with the months an early payment took away:
/// the ones it settled, and the ones it cancelled for its new plan (they are closed in its transaction). A skip or a new
/// plan after the payment began another schedule, which has none of them.
fn first_deduction_month(rows: &[InstallmentRow]) -> Option<String> {
    use InstallmentStatus as Is;
    fn first<'a>(rows: impl Iterator<Item = &'a LoanInstallment>) -> Option<String> {
        rows.map(|i| i.due_month.clone()).min()
    }
    let took = |r: &InstallmentRow| match r.installment.status {
        Is::Scheduled | Is::Deducted => true,
        Is::Settled => !r.by_payment,
        Is::Cancelled | Is::Forgiven => false,
    };
    let forgiven = |r: &InstallmentRow| r.installment.status == Is::Forgiven;
    if rows.iter().any(took) || !rows.iter().any(forgiven) {
        let installments: Vec<LoanInstallment> =
            rows.iter().map(|r| r.installment.clone()).collect();
        return first(schedule_rows(&installments, false).into_iter());
    }
    let paid_at = |at: Option<Timestamp>| {
        rows.iter()
            .any(|r| r.installment.early_payment && r.installment.closed_at == at)
    };
    let cancelled = |r: &&InstallmentRow| r.installment.status == Is::Cancelled;
    let changed = rows
        .iter()
        .filter(cancelled)
        .map(|r| r.installment.closed_at)
        .filter(|at| !paid_at(*at))
        .max()
        .flatten();
    let held = rows.iter().filter(|r| {
        let at = r.installment.closed_at;
        match r.installment.status {
            Is::Forgiven => true,
            Is::Settled => !r.installment.early_payment && at > changed,
            Is::Cancelled => paid_at(at) && at > changed,
            Is::Scheduled | Is::Deducted => false,
        }
    });
    first(held.map(|r| &r.installment))
}

/// See [`Loan::monthly_amount`].
fn monthly_amount(installments: &[LoanInstallment]) -> Option<Money> {
    let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
    for row in schedule_rows(installments, true) {
        *counts.entry(row.amount.halalas()).or_default() += 1;
    }
    let usual = counts
        .into_iter()
        .max_by_key(|(amount, count)| (*count, *amount));
    usual.map(|(amount, _)| Money::from_halalas(amount))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanPage {
    pub items: Vec<Loan>,
    pub page: PageInfo,
}

/// A new loan or advance request (also the body of the preview).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LoanInput {
    /// The employee; omit for yourself.
    pub employee_id: Option<Uuid>,
    /// The `kind` of the chosen type.
    pub kind: LoanKind,
    /// A type of `/v1/loan-types` that is `offered`. Left out: the ready type of `kind`.
    #[serde(default)]
    pub loan_type_id: Option<Uuid>,
    /// Halalas, 100 … 1 000 000 000.
    pub principal: Money,
    /// 1–120 monthly installments. Exactly one of this and `monthly_amount`.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 120))]
    pub installment_count: Option<i32>,
    /// What a month takes (T-0279 S3): as many months as needed, at most 120, and the last one takes what is left.
    #[serde(default)]
    pub monthly_amount: Option<Money>,
    /// `YYYY-MM` of the first installment: this month or later.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub first_month: String,
    /// The description, up to 500 characters. Never changed after the request is sent: `addToLoan`.
    pub note: Option<String>,
    /// The names of the guarantors, separated by commas, up to 500 characters (T-0279 S3). Plain text, not linked to employees.
    /// Never changed after the request is sent: `addToLoan`.
    #[serde(default)]
    pub guarantor_names: Option<String>,
    /// The employee agrees that his loans take more of his wage than the limit (stored with the time). Counts
    /// only when he sends the request himself: for somebody else it is not stored (T-0228).
    #[serde(default)]
    pub consent: Option<bool>,
    /// How it is to be paid out (T-0279 S3): one of the preview's `payout.payout_ways`. Left out: the default of the type. Only from
    /// who may change it later (`changeLoanPayoutWay`), never for oneself.
    #[serde(default)]
    pub payout_way: Option<LoanPayoutWay>,
    /// The day it is to be paid by hand, at most two years before or after today. Needed when the request states `payout_way` OUTSIDE,
    /// not allowed when it is paid with the run. The same senders as `payout_way`. The payment itself is recorded after the approval.
    #[serde(default)]
    pub payout_due_on: Option<CivilDate>,
    /// Files with the request, such as an invoice: at most 10, sent before as `unsent` files. They become files of the loan of owner
    /// type `loan_request_file` and never count as the signed consent.
    #[serde(default)]
    pub file_ids: Vec<Uuid>,
    /// A UUID made once per opened form and sent again with every retry: the request is stored once, and a repeat by the same
    /// person answers with the loan as it is now. With other content: 409 `idempotency_key` KEY_REUSED. Without it every
    /// request is a new one. The preview ignores it.
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct LoanFilter {
    pub employee_id: Option<Uuid>,
    pub status: Option<LoanStatus>,
    pub stage: Option<LoanStage>,
    pub kind: Option<LoanKind>,
    pub loan_type_id: Option<Uuid>,
    pub legal_entity_id: Option<Uuid>,
    pub org_unit_id: Option<Uuid>,
    /// The first day of the month.
    pub first_month: Option<NaiveDate>,
}

/// Totals over every loan matching a filter (spec 13 §8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanSummary {
    pub count: i64,
    pub principal_total: Money,
    pub repaid_total: Money,
    /// Forgiven by the company (T-0279 S4), not part of `repaid_total`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub forgiven_total: Money,
    pub outstanding_total: Money,
    /// Open installments due in the current month.
    pub this_month_total: Money,
    /// Approved loans whose payment is not recorded.
    pub awaiting_payout: i64,
    /// Their amount; not part of `outstanding_total` or `this_month_total`. Left out when there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub awaiting_payout_total: Option<Money>,
    /// Repaying loans with an installment whose month passed undeducted.
    pub carried: i64,
    /// Repaying loans with an installment after the employee's end-of-service month.
    pub ends_after_exit: i64,
}

/// The outcome of an early settlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EarlySettlement {
    /// The amount settled now (to be paid by the employee outside payroll).
    pub settled_amount: Money,
    /// Installments a calculated payroll run already holds: they are deducted by that run.
    pub left_in_payroll: Money,
    pub loan: Loan,
    /// The recorded payment (null without a body).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payment_id: Option<Uuid>,
    /// True when the `idempotency_key` was used before, so this is the payment stored then and nothing was written. Left out
    /// otherwise.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub repeated: bool,
}

/// `YYYY-MM` → the first day of that month.
pub fn parse_month(value: &str) -> Option<NaiveDate> {
    let (year, month) = value.split_once('-')?;
    if year.len() != 4 || month.len() != 2 {
        return None;
    }
    NaiveDate::from_ymd_opt(year.parse().ok()?, month.parse().ok()?, 1)
}

pub(crate) fn format_month(date: NaiveDate) -> String {
    format!("{:04}-{:02}", date.year(), date.month())
}

// --- request ------------------------------------------------------------------------------------

/// Self: `loans.loan.request`; for another employee: `loans.loan.request_on_behalf` with a scope
/// covering him. The approvals permissions apply as well. Its type as [`types`] says: 400 `loan_type_id` NOT_FOUND,
/// `kind` OTHER_KIND; 409 `loan_type_id` TYPE_STOPPED. The company loan policy is checked
/// (T-0154): amount limits → 400 `principal` BELOW_MIN / ABOVE_MAX, instalments → 400
/// `installment_count` ABOVE_MAX, any other FAIL line → 409 NOT_ELIGIBLE with one detail per line
/// (field `eligibility`). The payout as [`crate::run_payout::start_of`] says, with `payout_due_on` REQUIRED when the request states
/// OUTSIDE; its files as [`crate::paper::take`] says. With an `idempotency_key` a repeat answers with the stored loan ([`repeat`]). Audited (no note text in the
/// audit row).
pub async fn request(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &LoanInput,
) -> Result<Loan, AppError> {
    let checked = match check_input(input, module.today()) {
        Err(error) if input.idempotency_key.is_none() => return Err(error),
        // A repeat is answered also when its first month has passed since.
        checked => checked,
    };
    let text = |text: &Option<String>| -> Option<String> {
        let text = text.as_deref().map(str::trim);
        text.filter(|text| !text.is_empty()).map(str::to_owned)
    };
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, input.employee_id).await?;
    let keyed = repeat::of_request(input, employee.id);
    if let Some(keyed) = &keyed {
        lock_employee(&mut tx, employee.id).await?;
        let by = caller.principal.membership_id;
        if let Some(stored) = repeat::earlier_request(&mut tx, keyed, by).await? {
            let mut loan = load(&mut tx, stored)
                .await?
                .ok_or_else(AppError::internal)?;
            loan.repeated = true;
            fill_for_reader(module, &mut tx, caller, std::slice::from_mut(&mut loan)).await?;
            consent::fill(
                &mut tx,
                caller,
                std::slice::from_mut(&mut loan),
                module.today(),
            )
            .await?;
            tx.commit().await?;
            return Ok(loan);
        }
    }
    let (first_month, planned) = checked?;
    let count = i32::try_from(planned.len()).map_err(|_| AppError::internal())?;
    if !employee.active {
        return Err(invalid("employee_id", "INACTIVE"));
    }
    if employee.end_date.is_some_and(|end| first_month > end) {
        return Err(invalid("first_month", "AFTER_EMPLOYMENT_END"));
    }
    // One request per employee at a time: the one-active rule and the eligibility lines see the
    // other requests of this employee committed.
    lock_employee(&mut tx, employee.id).await?;
    let entity = employee.legal_entity_id;
    let loan_type = types::chosen(&mut tx, input, entity).await?;
    let start =
        crate::run_payout::start_of(module, &mut tx, caller, &employee, loan_type, input).await?;
    if input.payout_way == Some(LoanPayoutWay::Outside) && start.due_on.is_none() {
        return Err(invalid("payout_due_on", "REQUIRED"));
    }
    let payout_way = start.way.db_value();
    let preview = policy::evaluate(&mut tx, &employee, input, &planned, module.today()).await?;
    refuse_ineligible(&preview, input.monthly_amount.is_some())?;
    ensure_setup(&mut tx).await?;
    let principal = input.principal.halalas();
    // Nobody agrees for somebody else (T-0228).
    let himself =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id).await?
            == Some(employee.id);
    let consent_at =
        (preview.consent_required == Some(true) && himself && input.consent == Some(true))
            .then(|| module.now());
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month, \
         requested_by_membership_id, note, consent_at, loan_type_id, payout_way, guarantor_names, idempotency_key, \
         request_hash) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, sha256(convert_to($14, 'UTF8'))) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(input.kind.db_value())
    .bind(principal)
    .bind(count)
    .bind(first_month)
    .bind(caller.principal.membership_id)
    .bind(text(&input.note))
    .bind(consent_at)
    .bind(loan_type)
    .bind(payout_way)
    .bind(text(&input.guarantor_names))
    .bind(keyed.as_ref().map(|keyed| keyed.key))
    .bind(keyed.as_ref().map(|keyed| keyed.content.as_str()))
    .fetch_one(&mut *tx)
    .await
    .map_err(repeat::insert_failed("insert loan"))?;
    if let Some(day) = start.due_on {
        sqlx::query("UPDATE loans SET payout_due_on = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .bind(day.as_naive())
            .execute(&mut *tx)
            .await
            .map_err(query_failed("store the due date of a payout"))?;
    }
    crate::paper::take(&mut tx, caller, meta, id, &input.file_ids).await?;
    for planned in &planned {
        sqlx::query(
            "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(planned.seq)
        .bind(planned.due_month)
        .bind(planned.amount)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("insert installment"))?;
    }
    // Approval facts are scalars only (approvals::condition): the share is left out without a wage,
    // the warning codes travel as one comma-separated string. The note is never a fact (T-0194): a
    // decider without `loans.loan.read` reads the facts too; the loan itself has it.
    let mut facts = json!({
        "kind": input.kind.db_value(), "principal": principal,
        "installment_count": count, "first_month": format_month(first_month),
        // The largest installment: the count alone hides that the last month can take less.
        "monthly_amount": planned.iter().map(|row| row.amount).max(),
    });
    if let Some(share) = preview.installment_share_bp {
        facts["installment_share_bp"] = json!(share);
        // T-0233b: what a reader without the payroll right sees in its place (approvals::shares).
        facts["installment_share_band"] = json!(ShareBand::of(share, preview.limit_bp).code());
    }
    let warnings: Vec<&str> = preview
        .checks
        .iter()
        .filter(|c| c.outcome == CheckOutcome::Warn)
        .map(|c| c.code.code())
        .collect();
    if !warnings.is_empty() {
        facts["warnings"] = json!(warnings.join(","));
    }
    let approval = approvals::requests::submit_in(
        &module.approvals,
        &mut tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: APPROVAL_TYPE_CODE.to_owned(),
            subject_ref: Some(employee.id),
            entity_ref: Some(id),
            facts: Some(facts),
        },
    )
    .await?;
    sqlx::query("UPDATE loans SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(approval.id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("link approval request"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LOAN_REQUESTED,
            entity_type: "loan",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "employee_id": employee.id, "kind": input.kind, "loan_type_id": loan_type, "principal": principal,
                "installment_count": count, "first_month": input.first_month,
                "approval_request_id": approval.id, "consent": consent_at.is_some(), "payout_way": payout_way,
                "payout_due_on": start.due_on, "files": input.file_ids.len(),
                "has_guarantors": text(&input.guarantor_names).is_some(),
            })),
        },
    )
    .await?;
    let mut created = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    consent::fill(
        &mut tx,
        caller,
        std::slice::from_mut(&mut created),
        module.today(),
    )
    .await?;
    let missing = created
        .consent_check
        .as_ref()
        .is_some_and(|check| check.state == LoanConsentState::Missing);
    if missing && !himself {
        crate::consent_answer::tell_employee(&mut tx, module, &created).await?;
    }
    tx.commit().await?;
    Ok(created)
}

/// The eligibility lines and schedule a request would get (T-0154 §3). Same permissions as a
/// request; no loan is written. Field errors and the refusals of the type as for a request.
pub async fn preview(
    module: &Loans,
    caller: &Caller<'_>,
    input: &LoanInput,
) -> Result<LoanPreview, AppError> {
    let (_, planned) = check_input(input, module.today())?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, input.employee_id).await?;
    let loan_type = types::chosen(&mut tx, input, employee.legal_entity_id).await?;
    let start =
        crate::run_payout::start_of(module, &mut tx, caller, &employee, loan_type, input).await?;
    let mut preview = policy::evaluate(&mut tx, &employee, input, &planned, module.today()).await?;
    preview.payout = start.choice;
    // HR asking for him sees bands without the payroll right (T-0233b).
    let sees = consent::PayView::of(&mut tx, caller)
        .await?
        .sees(&mut tx, caller, employee.id)
        .await?;
    if !sees {
        preview.hide_pay();
    }
    tx.commit().await?;
    Ok(preview)
}

/// Serializes requests of one employee (transaction-scoped advisory lock).
pub(crate) async fn lock_employee(tx: &mut TenantTx, employee_id: Uuid) -> Result<(), AppError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('loans.employee:' || $1::text, 0))")
        .bind(employee_id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock employee loans"))?;
    Ok(())
}

/// 400 for the amount / instalment limits, 409 NOT_ELIGIBLE for any other FAIL line. `by_amount`: the request says what a month
/// takes, so more months than allowed is a monthly amount that is too small.
fn refuse_ineligible(preview: &LoanPreview, by_amount: bool) -> Result<(), AppError> {
    let fails: Vec<EligibilityCode> = preview
        .checks
        .iter()
        .filter(|c| c.outcome == CheckOutcome::Fail)
        .map(|c| c.code)
        .collect();
    let mut fields = Vec::new();
    for code in &fails {
        match code {
            EligibilityCode::MinAmount => fields.push(field_error("principal", "BELOW_MIN")),
            EligibilityCode::MaxAmount | EligibilityCode::MaxWageMultiple => {
                fields.push(field_error("principal", "ABOVE_MAX"));
            }
            EligibilityCode::MaxInstallments if by_amount => {
                fields.push(field_error("monthly_amount", "TOO_SMALL"));
            }
            EligibilityCode::MaxInstallments => {
                fields.push(field_error("installment_count", "ABOVE_MAX"));
            }
            _ => {}
        }
    }
    let others: Vec<_> = fails
        .iter()
        .filter(|c| {
            !matches!(
                c,
                EligibilityCode::MinAmount
                    | EligibilityCode::MaxAmount
                    | EligibilityCode::MaxWageMultiple
                    | EligibilityCode::MaxInstallments
            )
        })
        .map(|c| field_error("eligibility", c.code()))
        .collect();
    if !others.is_empty() {
        return Err(AppError {
            code: kernel::ErrorCode::Conflict,
            message: "The employee is not eligible for this loan.".to_owned(),
            details: others,
        });
    }
    if !fields.is_empty() {
        fields.dedup();
        return Err(AppError::validation(fields));
    }
    Ok(())
}

/// The first month and the schedule of a valid input (field errors otherwise).
fn check_input(input: &LoanInput, today: NaiveDate) -> Result<(NaiveDate, Vec<Planned>), AppError> {
    let mut problems = Vec::new();
    let principal = input.principal.halalas();
    if !(MIN_PRINCIPAL..=MAX_PRINCIPAL).contains(&principal) {
        problems.push(field_error("principal", "OUT_OF_RANGE"));
    }
    match (input.installment_count, input.monthly_amount) {
        (Some(count), None) => {
            if !(1..=MAX_INSTALLMENTS).contains(&count) {
                problems.push(field_error("installment_count", "OUT_OF_RANGE"));
            } else if principal < i64::from(count) {
                problems.push(field_error("installment_count", "TOO_MANY_FOR_PRINCIPAL"));
            }
        }
        (None, Some(monthly)) => {
            let monthly = monthly.halalas();
            if !(1..=MAX_PRINCIPAL).contains(&monthly) {
                problems.push(field_error("monthly_amount", "OUT_OF_RANGE"));
            } else if principal > monthly.saturating_mul(i64::from(MAX_INSTALLMENTS)) {
                problems.push(field_error("monthly_amount", "TOO_SMALL"));
            }
        }
        _ => problems.push(field_error("installment_count", "ONE_OF")),
    }
    let first = parse_month(&input.first_month);
    match first {
        None => problems.push(field_error("first_month", "INVALID_FORMAT")),
        Some(first) if first < month_start(today) => {
            problems.push(field_error("first_month", "IN_THE_PAST"));
        }
        Some(_) => {}
    }
    for (field, text, longest) in [
        ("note", &input.note, MAX_NOTE),
        ("guarantor_names", &input.guarantor_names, MAX_TEXT),
    ] {
        if text
            .as_deref()
            .is_some_and(|text| text.trim().chars().count() > longest)
        {
            problems.push(field_error(field, "TOO_LONG"));
        }
    }
    if i64::try_from(input.file_ids.len()).unwrap_or(i64::MAX) > files::MAX_FILES_PER_RECORD {
        problems.push(field_error("file_ids", "TOO_MANY"));
    }
    match first {
        Some(first) if problems.is_empty() => {
            let planned = match (input.installment_count, input.monthly_amount) {
                (_, Some(monthly)) => plan_by_amount(principal, monthly.halalas(), first),
                (count, None) => plan(principal, count.unwrap_or(0), first),
            };
            Ok((first, planned))
        }
        _ => Err(AppError::validation(problems)),
    }
}

/// The employee the request is for, with the permission checked.
pub(crate) async fn resolve_employee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Option<Uuid>,
) -> Result<EmployeeFacts, AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    match employee_id {
        Some(id) if Some(id) != own => {
            require_on_employee(tx, caller, LOAN_REQUEST_ON_BEHALF, id).await
        }
        _ => {
            caller.grants(tx, LOAN_REQUEST).await?;
            let own = own.ok_or_else(|| invalid("employee_id", "NOT_LINKED"))?;
            people::directory::employee_facts(tx, own)
                .await?
                .ok_or_else(AppError::internal)
        }
    }
}

// --- read ---------------------------------------------------------------------------------------

/// Needs `loans.loan.read` on the loan's employee. 404 unknown (or out of scope after the
/// any-scope check).
pub async fn get(module: &Loans, caller: &Caller<'_>, id: Uuid) -> Result<Loan, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_READ).await?;
    let mut loan = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, LOAN_READ, loan.employee_id).await?;
    fill_exit(&mut tx, std::slice::from_mut(&mut loan)).await?;
    fill_for_reader(module, &mut tx, caller, std::slice::from_mut(&mut loan)).await?;
    consent::fill(
        &mut tx,
        caller,
        std::slice::from_mut(&mut loan),
        module.today(),
    )
    .await?;
    tx.commit().await?;
    Ok(loan)
}

/// With `employee_id`: needs `loans.loan.read` on that employee; without it: company-wide read
/// (scope ALL). Newest first.
pub async fn list(
    module: &Loans,
    caller: &Caller<'_>,
    filter: LoanFilter,
    page: &PageRequest,
) -> Result<LoanPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employees = scope_filter(&mut tx, caller, &filter).await?;
    let (after_at, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        "SELECT ",
        loan_columns!(),
        " FROM loans WHERE tenant_id = $1 \
           AND ($2::uuid IS NULL OR employee_id = $2) AND ($3::text IS NULL OR status = $3) \
           AND ($4::timestamptz IS NULL OR (created_at, id) < ($4, $5)) \
           AND ($7::text IS NULL OR ",
        stage_sql!(""),
        " = $7) AND ($8::text IS NULL OR kind = $8) AND ($9::date IS NULL OR first_month = $9) \
           AND ($10::uuid[] IS NULL OR employee_id = ANY($10)) AND ($11::uuid IS NULL OR loan_type_id = $11) \
         ORDER BY created_at DESC, id DESC LIMIT $6"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.employee_id)
    .bind(filter.status.map(LoanStatus::db_value))
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .bind(filter.stage.map(LoanStage::db_value))
    .bind(filter.kind.map(LoanKind::db_value))
    .bind(filter.first_month)
    .bind(employees.as_deref())
    .bind(filter.loan_type_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list loans"))?;
    let mut items = Vec::with_capacity(rows.len());
    let ids: Vec<Uuid> = rows
        .iter()
        .map(|row| row.try_get("id"))
        .collect::<Result<_, _>>()
        .map_err(query_failed("decode loan"))?;
    let mut schedules = installments_of(&mut tx, &ids).await?;
    for row in &rows {
        let id: Uuid = row.try_get("id").map_err(query_failed("decode loan"))?;
        items.push(
            to_loan(row, schedules.remove(&id).unwrap_or_default())
                .map_err(query_failed("decode loan"))?,
        );
    }
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => PageInfo::more(format!(
                "{}_{}",
                last.created_at.as_datetime().timestamp_micros(),
                last.id.simple()
            ))
            .map_err(|_| AppError::internal())?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    show_corrections(&mut tx, &mut items).await?;
    fill_skipped(&mut tx, &mut items).await?;
    types::fill(&mut tx, &mut items).await?;
    fill_for_reader(module, &mut tx, caller, &mut items).await?;
    crate::paper::count_files(&mut tx, &mut items).await?;
    fill_exit(&mut tx, &mut items).await?;
    consent::fill(&mut tx, caller, &mut items, module.today()).await?;
    tx.commit().await?;
    Ok(LoanPage { items, page })
}

/// The permission check of a list / summary and the employees the entity / unit filters leave
/// (`None` = no such filter).
async fn scope_filter(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    filter: &LoanFilter,
) -> Result<Option<Vec<Uuid>>, AppError> {
    match filter.employee_id {
        Some(employee) => {
            require_on_employee(tx, caller, LOAN_READ, employee).await?;
        }
        None => caller.require(tx, LOAN_READ).await?,
    }
    if filter.legal_entity_id.is_none() && filter.org_unit_id.is_none() {
        return Ok(None);
    }
    let facts =
        people::directory::facts_of(tx, None, filter.legal_entity_id, filter.org_unit_id).await?;
    Ok(Some(facts.into_keys().collect()))
}

/// Totals over EVERY loan matching `filter` (not one page), same permission as [`list`].
pub async fn summary(
    module: &Loans,
    caller: &Caller<'_>,
    filter: LoanFilter,
) -> Result<LoanSummary, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employees = scope_filter(&mut tx, caller, &filter).await?;
    type Row = (
        Uuid,
        Uuid,
        String,
        i64,
        i64,
        i64,
        i64,
        bool,
        Option<NaiveDate>,
        i64,
    );
    // Per loan: id, employee, stage, principal, repaid, outstanding, due this month, carried,
    // the last open month, forgiven.
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT l.id, l.employee_id, ",
        stage_sql!("l."),
        " AS stage, l.principal, \
           COALESCE(SUM(i.amount) FILTER (WHERE i.status IN ('DEDUCTED', 'SETTLED')), 0)::bigint, \
           COALESCE(SUM(i.amount) FILTER (WHERE i.status = 'SCHEDULED' AND l.status = 'ACTIVE'), 0)::bigint, \
           COALESCE(SUM(i.amount) FILTER (WHERE i.status = 'SCHEDULED' AND l.status = 'ACTIVE' \
               AND i.due_month = date_trunc('month', now() AT TIME ZONE 'Asia/Riyadh')::date), 0)::bigint, \
           COALESCE(bool_or(i.status = 'SCHEDULED' AND i.payroll_run_id IS NULL AND l.status = 'ACTIVE' \
               AND NOT (l.payout_required AND l.disbursed_on IS NULL) \
               AND i.due_month < date_trunc('month', now() AT TIME ZONE 'Asia/Riyadh')::date), false), \
           MAX(i.due_month) FILTER (WHERE i.status = 'SCHEDULED' AND l.status = 'ACTIVE'), \
           COALESCE(SUM(i.amount) FILTER (WHERE i.status = 'FORGIVEN'), 0)::bigint \
         FROM loans l LEFT JOIN loan_installments i ON i.tenant_id = l.tenant_id AND i.loan_id = l.id \
         WHERE l.tenant_id = $1 AND ($2::uuid IS NULL OR l.employee_id = $2) AND ($3::text IS NULL OR l.status = $3) \
           AND ($4::text IS NULL OR ",
        stage_sql!("l."),
        " = $4) AND ($5::text IS NULL OR l.kind = $5) AND ($6::date IS NULL OR l.first_month = $6) \
           AND ($7::uuid[] IS NULL OR l.employee_id = ANY($7)) AND ($8::uuid IS NULL OR l.loan_type_id = $8) \
         GROUP BY l.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.employee_id)
    .bind(filter.status.map(LoanStatus::db_value))
    .bind(filter.stage.map(LoanStage::db_value))
    .bind(filter.kind.map(LoanKind::db_value))
    .bind(filter.first_month)
    .bind(employees.as_deref())
    .bind(filter.loan_type_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("loan summary"))?;
    let people: Vec<Uuid> = rows.iter().map(|r| r.1).collect();
    let facts = people::directory::facts_of(&mut tx, Some(&people), None, None).await?;
    tx.commit().await?;
    let mut out = LoanSummary {
        count: 0,
        principal_total: Money::ZERO,
        repaid_total: Money::ZERO,
        forgiven_total: Money::ZERO,
        outstanding_total: Money::ZERO,
        this_month_total: Money::ZERO,
        awaiting_payout: 0,
        awaiting_payout_total: None,
        carried: 0,
        ends_after_exit: 0,
    };
    let (mut principal, mut repaid, mut outstanding, mut this_month) = (0_i64, 0_i64, 0_i64, 0_i64);
    let (mut to_pay_out, mut forgiven) = (0_i64, 0_i64);
    for (_, employee, stage, p, r, o, m, carried, last_open, f) in rows {
        out.count += 1;
        principal += p;
        repaid += r;
        forgiven += f;
        if stage == LoanStage::AwaitingPayout.db_value() {
            // Nothing is owed or deducted before the payment (T-0193).
            out.awaiting_payout += 1;
            to_pay_out += o;
        } else {
            outstanding += o;
            this_month += m;
        }
        if carried {
            out.carried += 1;
        }
        let end = facts.get(&employee).and_then(|f| f.end_date);
        if after_exit(last_open, end) {
            out.ends_after_exit += 1;
        }
    }
    out.principal_total = Money::from_halalas(principal);
    out.repaid_total = Money::from_halalas(repaid);
    out.forgiven_total = Money::from_halalas(forgiven);
    out.outstanding_total = Money::from_halalas(outstanding);
    out.this_month_total = Money::from_halalas(this_month);
    out.awaiting_payout_total = (out.awaiting_payout > 0).then(|| Money::from_halalas(to_pay_out));
    Ok(out)
}

/// An open installment month after the end-of-service month.
pub(crate) fn after_exit(last_open: Option<NaiveDate>, end: Option<NaiveDate>) -> bool {
    matches!((last_open, end), (Some(last), Some(end)) if last > month_start(end))
}

/// Fills `ends_after_exit` from the employees' end dates.
pub(crate) async fn fill_exit(tx: &mut TenantTx, loans: &mut [Loan]) -> Result<(), AppError> {
    let ids: Vec<Uuid> = loans.iter().map(|l| l.employee_id).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let facts = people::directory::facts_of(tx, Some(&ids), None, None).await?;
    for loan in loans {
        let last_open = loan
            .installments
            .iter()
            .filter(|i| i.status == InstallmentStatus::Scheduled)
            .filter_map(|i| parse_month(&i.due_month))
            .max();
        let end = facts.get(&loan.employee_id).and_then(|f| f.end_date);
        loan.ends_after_exit = loan.status == LoanStatus::Active && after_exit(last_open, end);
    }
    Ok(())
}

fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let at = DateTime::from_timestamp_micros(micros.parse().map_err(|_| bad())?).ok_or_else(bad)?;
    Ok((at, Uuid::try_parse(id).map_err(|_| bad())?))
}

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<Loan>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        loan_columns!(),
        " FROM loans WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find loan"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let mut schedules = installments_of(tx, &[id]).await?;
    let mut loan = to_loan(&row, schedules.remove(&id).unwrap_or_default())
        .map_err(query_failed("decode loan"))?;
    show_corrections(tx, std::slice::from_mut(&mut loan)).await?;
    fill_skipped(tx, std::slice::from_mut(&mut loan)).await?;
    types::fill(tx, std::slice::from_mut(&mut loan)).await?;
    crate::paper::count_files(tx, std::slice::from_mut(&mut loan)).await?;
    Ok(Some(loan))
}

/// Puts the corrections of the payout record (T-0196) on the loans that have some.
async fn show_corrections(tx: &mut TenantTx, loans: &mut [Loan]) -> Result<(), AppError> {
    type Row = (
        Uuid,
        NaiveDate,
        String,
        Option<String>,
        String,
        DateTime<Utc>,
    );
    let paid_out: Vec<Uuid> = loans
        .iter()
        .filter(|loan| loan.disbursement.is_some())
        .map(|loan| loan.id)
        .collect();
    if paid_out.is_empty() {
        return Ok(());
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT loan_id, paid_on, method, reference, reason, created_at FROM loan_disbursement_corrections \
         WHERE tenant_id = $1 AND loan_id = ANY($2) ORDER BY loan_id, seq",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&paid_out)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list payout corrections"))?;
    for (loan_id, paid_on, method, reference, reason, at) in rows {
        let Some(payout) = loans
            .iter_mut()
            .find(|loan| loan.id == loan_id)
            .and_then(|loan| loan.disbursement.as_mut())
        else {
            continue;
        };
        payout.correct(LoanPayoutCorrection {
            paid_on: CivilDate::from_naive(paid_on),
            method: PayoutMethod::from_db(&method).ok_or_else(AppError::internal)?,
            reference,
            reason,
            corrected_at: Timestamp::from_datetime(at),
        });
    }
    Ok(())
}

/// An installment row as read, before the loan's stage is known.
struct InstallmentRow {
    installment: LoanInstallment,
    eos: bool,
    /// An early payment settled it, as it stood or as the row of its money.
    by_payment: bool,
    rescheduled: bool,
    postponed: bool,
    due: NaiveDate,
}

/// `early_payment`: a row an early payment wrote, settled in the transaction that wrote it ([`crate::lifecycle::settle`]).
/// An installment the payment settled as it stood is older than its settlement.
async fn installments_of(
    tx: &mut TenantTx,
    loans: &[Uuid],
) -> Result<HashMap<Uuid, Vec<InstallmentRow>>, AppError> {
    let rows = sqlx::query(
        "SELECT loan_id, seq, due_month, amount, status, payroll_run_id, closed_at, schedule_version, \
                postponed_from_month, added_by_skip_id, cancel_reason, eos_settlement_id IS NOT NULL AS by_eos, \
                payment_id IS NOT NULL AS by_payment, \
                (payment_id IS NOT NULL AND created_at = closed_at) AS early_payment \
         FROM loan_installments WHERE tenant_id = $1 AND loan_id = ANY($2) ORDER BY loan_id, due_month, seq",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loans)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list installments"))?;
    let mut out: HashMap<Uuid, Vec<InstallmentRow>> = HashMap::new();
    for row in &rows {
        let decode = || -> Result<(Uuid, InstallmentRow), sqlx::Error> {
            let status: String = row.try_get("status")?;
            let due: NaiveDate = row.try_get("due_month")?;
            let closed: Option<DateTime<Utc>> = row.try_get("closed_at")?;
            let postponed: Option<NaiveDate> = row.try_get("postponed_from_month")?;
            let cancel: Option<String> = row.try_get("cancel_reason")?;
            let status = InstallmentStatus::from_db(&status)
                .ok_or_else(|| sqlx::Error::Decode("unknown installment status".into()))?;
            Ok((
                row.try_get("loan_id")?,
                InstallmentRow {
                    installment: LoanInstallment {
                        seq: row.try_get("seq")?,
                        due_month: format_month(due),
                        amount: Money::from_halalas(row.try_get("amount")?),
                        status,
                        payroll_run_id: row.try_get("payroll_run_id")?,
                        closed_at: closed.map(Timestamp::from_datetime),
                        state: InstallmentState::Scheduled,
                        schedule_version: row.try_get("schedule_version")?,
                        postponed_from_month: postponed.map(format_month),
                        added_by_skip_id: row.try_get("added_by_skip_id")?,
                        early_payment: row.try_get("early_payment")?,
                    },
                    eos: row.try_get("by_eos")?,
                    by_payment: row.try_get("by_payment")?,
                    rescheduled: cancel.as_deref() == Some("RESCHEDULED"),
                    postponed: postponed.is_some(),
                    due,
                },
            ))
        };
        let (loan, installment) = decode().map_err(query_failed("decode installment"))?;
        out.entry(loan).or_default().push(installment);
    }
    Ok(out)
}

/// The state the schedule shows (spec 13 §1).
fn state_of(row: &InstallmentRow, stage: LoanStage, current_month: NaiveDate) -> InstallmentState {
    let i = &row.installment;
    match i.status {
        InstallmentStatus::Scheduled if i.payroll_run_id.is_some() => InstallmentState::InRun,
        InstallmentStatus::Scheduled if stage == LoanStage::Repaying && row.due < current_month => {
            InstallmentState::Carried
        }
        InstallmentStatus::Scheduled if row.postponed => InstallmentState::Postponed,
        InstallmentStatus::Scheduled => InstallmentState::Scheduled,
        InstallmentStatus::Deducted => InstallmentState::Deducted,
        InstallmentStatus::Settled if row.eos => InstallmentState::SettledEos,
        InstallmentStatus::Settled => InstallmentState::SettledEarly,
        InstallmentStatus::Forgiven => InstallmentState::Forgiven,
        InstallmentStatus::Cancelled if row.rescheduled => InstallmentState::Rescheduled,
        InstallmentStatus::Cancelled => InstallmentState::Cancelled,
    }
}

/// Without corrections, papers, skipped months and the type: [`load`] and [`list`] fill them.
fn to_loan(row: &sqlx::postgres::PgRow, rows: Vec<InstallmentRow>) -> Result<Loan, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    let status: String = row.try_get("status")?;
    let status =
        LoanStatus::from_db(&status).ok_or_else(|| sqlx::Error::Decode("unknown status".into()))?;
    let via: Option<String> = row.try_get("completed_via")?;
    let via = via.as_deref().and_then(CompletedVia::from_db);
    let first: NaiveDate = row.try_get("first_month")?;
    let current_month: NaiveDate = row.try_get("current_month")?;
    let at = |column: &str| -> Result<Option<Timestamp>, sqlx::Error> {
        let value: Option<DateTime<Utc>> = row.try_get(column)?;
        Ok(value.map(Timestamp::from_datetime))
    };
    let created: DateTime<Utc> = row.try_get("created_at")?;
    let payout_required: bool = row.try_get("payout_required")?;
    let way: String = row.try_get("payout_way")?;
    let due_on: Option<NaiveDate> = row.try_get("payout_due_on")?;
    let due_on = due_on.filter(|_| way == LoanPayoutWay::Outside.db_value());
    let disbursed_on: Option<NaiveDate> = row.try_get("disbursed_on")?;
    let stage = LoanStage::of(status, via, payout_required, disbursed_on.is_some());
    let disbursement = match disbursed_on {
        Some(paid_on) => {
            let method: String = row.try_get("disbursement_method")?;
            let recorded: DateTime<Utc> = row.try_get("disbursement_recorded_at")?;
            Some(LoanDisbursement {
                paid_on: CivilDate::from_naive(paid_on),
                method: PayoutMethod::from_db(&method)
                    .ok_or_else(|| sqlx::Error::Decode("unknown method".into()))?,
                reference: row.try_get("disbursement_ref")?,
                note: row.try_get("disbursement_note")?,
                recorded_at: Timestamp::from_datetime(recorded),
                first_entry: None,
                corrections: Vec::new(),
            })
        }
        None => None,
    };
    let installments: Vec<LoanInstallment> = rows
        .iter()
        .map(|r| LoanInstallment {
            state: state_of(r, stage, current_month),
            ..r.installment.clone()
        })
        .collect();
    let sum = |keep: &dyn Fn(&LoanInstallment) -> bool| -> i64 {
        installments
            .iter()
            .filter(|i| keep(i))
            .map(|i| i.amount.halalas())
            .sum()
    };
    let months: Vec<String> = schedule_rows(&installments, false)
        .into_iter()
        .map(|i| i.due_month.clone())
        .collect();
    let repaid = sum(&|i| {
        matches!(
            i.status,
            InstallmentStatus::Deducted | InstallmentStatus::Settled
        )
    });
    let forgiven = sum(&|i| i.status == InstallmentStatus::Forgiven);
    let active = status == LoanStatus::Active;
    let open = if active {
        sum(&|i| i.status == InstallmentStatus::Scheduled)
    } else {
        0
    };
    // Nothing is owed before the payment (T-0193).
    let awaiting_payout = stage == LoanStage::AwaitingPayout;
    let outstanding = if awaiting_payout { 0 } else { open };
    let in_payroll = if active {
        sum(&|i| i.status == InstallmentStatus::Scheduled && i.payroll_run_id.is_some())
    } else {
        0
    };
    let next_installment = if active {
        installments
            .iter()
            .filter(|i| i.status == InstallmentStatus::Scheduled)
            .min_by(|a, b| (&a.due_month, a.seq).cmp(&(&b.due_month, b.seq)))
            .map(|i| LoanNextInstallment {
                due_month: i.due_month.clone(),
                amount: i.amount,
            })
    } else {
        None
    };
    Ok(Loan {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        kind: LoanKind::from_db(&kind).ok_or_else(|| sqlx::Error::Decode("unknown kind".into()))?,
        loan_type: None,
        principal: Money::from_halalas(row.try_get("principal")?),
        installment_count: row.try_get("installment_count")?,
        first_month: format_month(first),
        status,
        completed_via: via,
        approval_request_id: row.try_get("approval_request_id")?,
        repaid: Money::from_halalas(repaid),
        forgiven: Money::from_halalas(forgiven),
        open_after_forgiving: (forgiven > 0).then(|| Money::from_halalas(outstanding)),
        outstanding: Money::from_halalas(outstanding),
        awaiting_payout_amount: awaiting_payout.then(|| Money::from_halalas(open)),
        note: row.try_get("note")?,
        guarantor_names: row.try_get("guarantor_names")?,
        additions: Vec::new(),
        monthly_amount: monthly_amount(&installments),
        first_deduction_month: first_deduction_month(&rows),
        last_deduction_month: months.iter().max().cloned(),
        installments,
        decided_at: at("decided_at")?,
        completed_at: at("completed_at")?,
        created_at: Timestamp::from_datetime(created),
        stage,
        disbursement,
        skipped_months: Vec::new(),
        last_month_change: None,
        repeated: false,
        payout_way: LoanPayoutWay::from_db(&way)
            .ok_or_else(|| sqlx::Error::Decode("unknown payout way".into()))?,
        payout_ways: Vec::new(),
        payout_run_id: row.try_get("payout_run_id")?,
        payout_due_on: due_on.map(CivilDate::from_naive),
        schedule_version: row.try_get("schedule_version")?,
        in_payroll: Money::from_halalas(in_payroll),
        next_installment,
        ends_after_exit: false,
        consent_at: at("consent_at")?,
        consent_check: None,
        file_count: 0,
        unusable_file_count: 0,
        request_file_count: 0,
        unusable_request_file_count: 0,
        payout_required,
    })
}

// --- early settlement (today's shape) -----------------------------------------------------------

/// Today's early settlement (no body): see [`crate::lifecycle::settle`].
pub async fn settle_early(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<EarlySettlement, AppError> {
    crate::lifecycle::settle(module, caller, meta, id, None).await
}

/// The loan, row-locked for the rest of the transaction (404 unknown).
pub(crate) async fn lock(tx: &mut TenantTx, id: Uuid) -> Result<Loan, AppError> {
    sqlx::query("SELECT id FROM loans WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock loan"))?;
    load(tx, id).await?.ok_or_else(AppError::not_found)
}

/// Settles the SCHEDULED installments of paid-out ACTIVE `loans` that no payroll run holds;
/// returns the settled amount. `eos` = the end-of-service settlement that settles them; `payment`
/// = the early payment that settles them. A loan whose payment is not recorded is left alone (no
/// deduction before payment, T-0154).
pub(crate) async fn settle_free_installments(
    tx: &mut TenantTx,
    loans: &[Uuid],
    eos: Option<Uuid>,
    payment: Option<Uuid>,
) -> Result<i64, AppError> {
    let settled: Option<i64> = sqlx::query_scalar(
        "WITH s AS (UPDATE loan_installments i SET status = 'SETTLED', closed_at = now(), eos_settlement_id = $3, \
                payment_id = $4 \
         FROM loans l WHERE i.tenant_id = $1 AND i.loan_id = ANY($2) AND i.status = 'SCHEDULED' \
           AND i.payroll_run_id IS NULL AND l.tenant_id = i.tenant_id AND l.id = i.loan_id AND l.status = 'ACTIVE' \
           AND NOT (l.payout_required AND l.disbursed_on IS NULL) \
         RETURNING i.amount) SELECT SUM(amount)::bigint FROM s",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loans)
    .bind(eos)
    .bind(payment)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("settle installments"))?;
    Ok(settled.unwrap_or(0))
}

/// Marks the ACTIVE loans among `loans` without any SCHEDULED installment COMPLETED (by `via`, or FORGIVEN when a part of it was
/// forgiven before), notifies their employees (LOAN_COMPLETED, LOAN_FORGIVEN) and publishes `loan.completed`.
pub(crate) async fn complete_if_done(
    tx: &mut TenantTx,
    loans: &[Uuid],
    via: CompletedVia,
) -> Result<(), AppError> {
    let done: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
        "UPDATE loans l SET status = 'COMPLETED', completed_at = now(), completed_via = CASE WHEN EXISTS ( \
             SELECT 1 FROM loan_installments f WHERE f.tenant_id = l.tenant_id AND f.loan_id = l.id \
               AND f.status = 'FORGIVEN') THEN 'FORGIVEN' ELSE $3 END \
         WHERE l.tenant_id = $1 AND l.id = ANY($2) AND l.status = 'ACTIVE' AND NOT EXISTS ( \
             SELECT 1 FROM loan_installments i WHERE i.tenant_id = l.tenant_id AND i.loan_id = l.id \
               AND i.status = 'SCHEDULED') RETURNING l.id, l.employee_id, l.completed_via = 'FORGIVEN'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loans)
    .bind(via.db_value())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("complete loans"))?;
    crate::notices::completed(tx, &done).await
}

/// 409 unless the loan is repaying (ACTIVE and paid out).
pub(crate) fn require_repaying(loan: &Loan) -> Result<(), AppError> {
    match loan.stage {
        LoanStage::Repaying => Ok(()),
        LoanStage::AwaitingPayout => Err(conflict(
            "The loan's payment is not recorded yet.",
            "status",
            "NOT_DISBURSED",
        )),
        _ => Err(conflict(
            "Only a loan being repaid can be changed.",
            "status",
            "NOT_ACTIVE",
        )),
    }
}

/// The manage permission on the loan's employee, never on one's own loan.
pub(crate) async fn require_manage(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    loan: &Loan,
) -> Result<EmployeeFacts, AppError> {
    let facts = require_on_employee(tx, caller, LOAN_MANAGE, loan.employee_id).await?;
    crate::forbid_own_loan(tx, caller, loan.employee_id).await?;
    Ok(facts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> LoanInput {
        LoanInput {
            employee_id: None,
            kind: LoanKind::Loan,
            loan_type_id: None,
            principal: Money::from_halalas(1_000_000),
            installment_count: Some(10),
            monthly_amount: None,
            first_month: "2026-12".to_owned(),
            note: None,
            guarantor_names: None,
            consent: None,
            payout_way: None,
            payout_due_on: None,
            file_ids: Vec::new(),
            idempotency_key: None,
        }
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 12).unwrap()
    }

    #[test]
    fn months_parse() {
        assert_eq!(parse_month("2026-12"), NaiveDate::from_ymd_opt(2026, 12, 1));
        assert_eq!(parse_month("2026-13"), None);
        assert_eq!(parse_month("26-12"), None);
        assert_eq!(parse_month("2026-1"), None);
    }

    #[test]
    fn input_checks() {
        let (first_month, planned) = check_input(&input(), today()).unwrap();
        assert_eq!(Some(first_month), NaiveDate::from_ymd_opt(2026, 12, 1));
        assert_eq!(planned.len(), 10);
        let mut bad = input();
        bad.principal = Money::from_halalas(5);
        bad.installment_count = Some(0);
        bad.first_month = "2026-11".to_owned();
        let fields: Vec<_> = check_input(&bad, today())
            .unwrap_err()
            .details
            .into_iter()
            .map(|d| (d.field, d.code))
            .collect();
        assert_eq!(
            fields,
            vec![
                ("principal".to_owned(), "OUT_OF_RANGE".to_owned()),
                ("installment_count".to_owned(), "OUT_OF_RANGE".to_owned()),
                ("first_month".to_owned(), "IN_THE_PAST".to_owned()),
            ]
        );
        let mut many = input();
        many.principal = Money::from_halalas(100);
        many.installment_count = Some(120);
        assert!(check_input(&many, today()).is_err());
    }

    #[test]
    fn a_monthly_amount_takes_the_place_of_the_number_of_months() {
        let code = |input: &LoanInput| {
            let error = check_input(input, today()).unwrap_err();
            (
                error.details[0].field.clone(),
                error.details[0].code.clone(),
            )
        };
        let mut wanted = input();
        wanted.principal = Money::from_halalas(100_000);
        wanted.monthly_amount = Some(Money::from_halalas(30_000));
        assert_eq!(code(&wanted), ("installment_count".into(), "ONE_OF".into()));
        wanted.installment_count = None;
        let (_, planned) = check_input(&wanted, today()).unwrap();
        let amounts: Vec<i64> = planned.iter().map(|row| row.amount).collect();
        assert_eq!(amounts, [30_000, 30_000, 30_000, 10_000]);
        wanted.monthly_amount = Some(Money::from_halalas(800));
        assert_eq!(code(&wanted), ("monthly_amount".into(), "TOO_SMALL".into()));
        wanted.monthly_amount = Some(Money::from_halalas(0));
        assert_eq!(
            code(&wanted),
            ("monthly_amount".into(), "OUT_OF_RANGE".into())
        );
        wanted.monthly_amount = None;
        assert_eq!(code(&wanted), ("installment_count".into(), "ONE_OF".into()));
    }

    /// Month of 2027, status, settled by a payment, the early payment's own row, and the minute it was closed.
    fn row_of(
        (month, status, by_payment, early_payment, closed): (
            u32,
            InstallmentStatus,
            bool,
            bool,
            u32,
        ),
    ) -> InstallmentRow {
        let at = NaiveDate::from_ymd_opt(2027, 1, 20)
            .and_then(|day| day.and_hms_opt(9, closed, 0))
            .unwrap()
            .and_utc();
        InstallmentRow {
            installment: LoanInstallment {
                seq: 1,
                due_month: format!("2027-{month:02}"),
                amount: Money::from_halalas(10_000),
                status,
                payroll_run_id: None,
                closed_at: (closed > 0).then(|| Timestamp::from_datetime(at)),
                state: InstallmentState::Scheduled,
                schedule_version: 1,
                postponed_from_month: None,
                added_by_skip_id: None,
                early_payment,
            },
            eos: false,
            by_payment,
            rescheduled: status == InstallmentStatus::Cancelled,
            postponed: false,
            due: NaiveDate::from_ymd_opt(2027, month, 1).unwrap(),
        }
    }

    #[test]
    fn the_first_month_of_a_loan_that_was_forgiven() {
        use InstallmentStatus::{Cancelled, Deducted, Forgiven, Scheduled, Settled};
        let first = |rows: &[(u32, InstallmentStatus, bool, bool, u32)]| {
            let rows: Vec<InstallmentRow> = rows.iter().copied().map(row_of).collect();
            first_deduction_month(&rows).unwrap()
        };
        let (free, paid) = (false, true);
        let kept = |month, status, at| (month, status, free, false, at);
        // The payment settled April as it stood, the rest was forgiven.
        let whole = [
            kept(2, Forgiven, 2),
            kept(3, Forgiven, 2),
            (4, Settled, paid, false, 1),
        ];
        assert_eq!(first(&whole), "2027-02");
        // It wrote a new plan that begins later than the months it replaced.
        let replanned = [
            kept(2, Cancelled, 1),
            kept(3, Cancelled, 1),
            (3, Settled, paid, true, 1),
            kept(3, Forgiven, 2),
        ];
        assert_eq!(first(&replanned), "2027-02");
        // A second payment replaced the plan of the first one.
        let twice = [
            kept(2, Cancelled, 1),
            (3, Settled, paid, true, 1),
            kept(3, Cancelled, 2),
            (4, Settled, paid, true, 2),
            kept(4, Forgiven, 3),
        ];
        assert_eq!(first(&twice), "2027-02");
        // February was skipped, without and after a payment.
        let skipped = [
            kept(2, Cancelled, 1),
            kept(3, Forgiven, 2),
            kept(4, Forgiven, 2),
        ];
        assert_eq!(first(&skipped), "2027-03");
        let paid_then_skipped = [
            kept(2, Cancelled, 1),
            (2, Settled, paid, true, 1),
            kept(2, Cancelled, 2),
            kept(3, Forgiven, 3),
        ];
        assert_eq!(first(&paid_then_skipped), "2027-03");
        // Moved to May, without and after a payment that had settled April.
        let moved = [
            kept(2, Cancelled, 1),
            kept(3, Cancelled, 1),
            kept(5, Forgiven, 2),
        ];
        assert_eq!(first(&moved), "2027-05");
        let paid_then_moved = [
            (4, Settled, paid, false, 1),
            kept(2, Cancelled, 2),
            kept(5, Forgiven, 3),
        ];
        assert_eq!(first(&paid_then_moved), "2027-05");
        // A month took something, or is still open: as before.
        let open = [kept(2, Forgiven, 1), kept(3, Scheduled, 0)];
        assert_eq!(first(&open), "2027-03");
        let deducted = [kept(3, Deducted, 1), kept(4, Forgiven, 2)];
        assert_eq!(first(&deducted), "2027-03");
        let repaying = [
            kept(2, Cancelled, 1),
            kept(3, Deducted, 2),
            kept(4, Scheduled, 0),
        ];
        assert_eq!(first(&repaying), "2027-03");
        // Nothing was forgiven: repaid by the payroll, or by one payment.
        let repaid = [kept(2, Deducted, 1), kept(3, Deducted, 2)];
        assert_eq!(first(&repaid), "2027-02");
        let at_once = [(2, Settled, paid, false, 1), (3, Settled, paid, false, 1)];
        assert_eq!(first(&at_once), "2027-02");
    }

    #[test]
    fn line_codes() {
        assert_eq!(LoanKind::Loan.line_code(), "LOAN_INSTALLMENT");
        assert_eq!(LoanKind::Advance.line_code(), "ADVANCE_RECOVERY");
    }

    #[test]
    fn stages_follow_status_and_payment() {
        use LoanStage as S;
        use LoanStatus as L;
        assert_eq!(S::of(L::Pending, None, true, false), S::AwaitingApproval);
        assert_eq!(S::of(L::Active, None, true, false), S::AwaitingPayout);
        assert_eq!(S::of(L::Active, None, true, true), S::Repaying);
        // A loan from before 0036 needs no payment record: it is repaying as before.
        assert_eq!(S::of(L::Active, None, false, false), S::Repaying);
        assert_eq!(S::of(L::Completed, None, true, true), S::Repaid);
        let forgiven = Some(CompletedVia::Forgiven);
        assert_eq!(S::of(L::Completed, forgiven, true, true), S::Forgiven);
        let payroll = Some(CompletedVia::Payroll);
        assert_eq!(S::of(L::Completed, payroll, true, true), S::Repaid);
        assert_eq!(S::of(L::Cancelled, None, true, false), S::Cancelled);
    }

    #[test]
    fn exit_flag_compares_months() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day);
        assert!(!after_exit(d(2027, 3, 1), d(2027, 3, 15)));
        assert!(after_exit(d(2027, 4, 1), d(2027, 3, 15)));
        assert!(!after_exit(None, d(2027, 3, 15)));
        assert!(!after_exit(d(2027, 4, 1), None));
    }
}
