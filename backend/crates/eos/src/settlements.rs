//! End-of-service settlements (card T-0122): DRAFT (calculated, recalculated as often as needed) →
//! PENDING_APPROVAL (sent to the approvals engine, request type `eos_settlement`, recalculated in
//! the same transaction) → CONFIRMED (a human decision, applied by [`crate::decision`], which also
//! settles the outstanding loans) — or back to DRAFT on rejection / cancellation; a DRAFT can be
//! CANCELLED. The database enforces the state machine and freezes the amounts once submitted
//! (migration 0021 trigger); one open settlement per employee (unique index).
//!
//! T-0152 slice 2 (migration 0118): a settlement tied to an exit case carries the notice money of
//! the case (Art. 76: `NOTICE_PAY` owed to the worker, `NOTICE_OWED` his debt), a settlement of type
//! ART_77_UNLAWFUL the compensation (Art. 77), calculated by [`crate::exit_lines`]. The worker's debt
//! is deducted only after HR confirmed it, and a settlement with both the Art. 76 pay and the Art. 77
//! compensation is sent only after HR confirmed that ([`resolve_exit_lines_of`]). A confirmation
//! holds for the amounts it was given for: a recalculation that moves them takes it back. The
//! payment of a CONFIRMED settlement is recorded in [`crate::settlement_payments`].

use access::Caller;
use approvals::requests::SubmitInput;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Money, PageInfo, Timestamp};
use loans::loans::PayoutMethod;
use payroll::last_salary::{KeptSalaryMonth, SettlementSalaryMonth};
use payroll::late_joiners::OwedEarlierMonth;
use payroll::late_unpaid_leave::LateUnpaidLeaveSum;
use payroll::open_differences::OpenDifferenceSum;
use payroll::settlement_differences::SettlementDifferenceLine;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::decision::LOAN_PAYOUT_IN_PAYROLL;
use crate::earlier_months::{self, AnsweredEarlierMonth, Step, refuse_owed};
use crate::exit_lines::{self, CompensationBasis, CompensationTerm, SettlementExit};
use crate::formula_rules::{self, SettlementFormulaKind, SettlementFormulaUse, StatedFormula};
use crate::last_salary;
use crate::leavers;
use crate::open_attendance::{
    self, SettlementUnpaidTickets, SettlementUnpaidTrips, UnconfirmedSheet,
};
use crate::open_leaves::{self, SettlementOpenLeave};
use crate::rule_versions::{self, EosRulesUse, rules_on};
use crate::rules::{
    EosInput, EosLine, EosLineKind, EosRuleBelowLaw, EosRules, QuantityUnit, TerminationType,
    calculate as calculate_award,
};
use crate::settlement_amounts::{self, ByHand, SettlementEdit, SettlementEntry, refuse_own};
use crate::settlement_differences;
use crate::settlement_formulas;
use crate::settlement_makers::NO_FREE_APPROVER;
use crate::settlement_payments::{self, SettlementPayment, SettlementPaymentReversal};
use crate::settlement_remarks::SettlementRemark;
use crate::settlement_sheets::{self, SettlementSheet};
use crate::wage::{SettlementWagePart, last_wages};
use crate::{
    APPROVAL_TYPE_CODE, Eos, RULE_MANAGE, SETTLEMENT_MANAGE, SETTLEMENT_READ, conflict,
    ensure_setup, field_error, invalid, query_failed,
};

pub const SETTLEMENT_CREATED: Action = Action::new("eos.settlement.create");
pub const SETTLEMENT_RECALCULATED: Action = Action::new("eos.settlement.recalculate");
pub const SETTLEMENT_SUBMITTED: Action = Action::new("eos.settlement.submit");
pub const SETTLEMENT_CANCELLED: Action = Action::new("eos.settlement.cancel");
pub const SETTLEMENT_CUSTODY_RESOLVED: Action = Action::new("eos.settlement.custody_resolve");
pub const SETTLEMENT_EXIT_LINES_RESOLVED: Action = Action::new("eos.settlement.exit_lines_resolve");
pub const RULES_VERSION_CREATED: Action = Action::new("eos.rule.version_create");
const MAX_NOTE: usize = 500;
const MIN_OVERRIDE_REASON: usize = 10;
const MAX_OVERRIDE_REASON: usize = 1000;
const MAX_CHARGES: usize = 100;
const MAX_CHARGE: i64 = 100_000_000_000;
/// Un-returned custody that is neither charged nor waived: the settlement cannot be sent.
pub const CUSTODY_OUTSTANDING: &str = "CUSTODY_OUTSTANDING";
/// Un-returned custody waived with an override reason.
pub const CUSTODY_WAIVED: &str = "CUSTODY_WAIVED";
/// The worker owes for the notice he did not keep and HR has not confirmed the set-off: it is shown
/// (`exit.notice_owed_calculated`) and NOT deducted (T-0152, Q-E1).
pub const NOTICE_OWED_NOT_DEDUCTED: &str = "NOTICE_OWED_NOT_DEDUCTED";
/// A recalculation or a change of the exit case took back the deduction HR had confirmed (its amount
/// changed). Stays until HR says again, on the exit lines, whether to deduct (T-0116 q917-6).
pub const NOTICE_CONFIRMATION_TAKEN_BACK: &str = "NOTICE_CONFIRMATION_TAKEN_BACK";
/// Both the Art. 76 notice pay and the Art. 77 compensation are on the settlement: it is sent only
/// after HR confirmed that (T-0152, Q18).
pub const NOTICE_AND_COMPENSATION_BOTH: &str = "NOTICE_AND_COMPENSATION_BOTH";
/// 409 on recalculate: the last working day and the reason of a settlement that belongs to an exit case are
/// changed on the case (which moves the settlement), never on the settlement alone: its notice money comes from
/// the case.
pub const TERMS_FROM_EXIT_CASE: &str = "TERMS_FROM_EXIT_CASE";
/// 409 on submit: something HR confirmed on the exit lines no longer holds for the amounts of today. Nothing is
/// sent; HR recalculates, sees the new amounts and confirms again. The same while a notice deduction that was
/// taken back earlier waits for HR's answer ([`NOTICE_CONFIRMATION_TAKEN_BACK`]).
pub const CONFIRMATION_OUTDATED: &str = "CONFIRMATION_OUTDATED";

/// Warning: the wage of the last working day is another one than the settlement was calculated with.
pub const WAGE_CHANGED: &str = "WAGE_CHANGED";
/// Warning, and 409 `wage` at the sending: a formula of his wage cannot be worked out for him, so nobody is settled on a guess.
pub const FORMULA_STOPPED: &str = "FORMULA_STOPPED";
/// No contract covers the last working day: the wage is not known, and the settlement is not sent.
pub const NO_CONTRACT: &str = "NO_CONTRACT";
/// Warning, and 409 `rules` at the sending: a value in the rules version of his last working day, saved before versions were
/// checked, is below the legal minimum ([`Settlement::rules_below_law`], T-0290).
pub const RULES_BELOW_LAW: &str = "RULES_BELOW_LAW";
/// A formula of his pay group gives him less than the rules: the rules pay ([`Settlement::formulas`], T-0290 S-B).
pub const GROUP_FORMULA_RAISED: &str = "GROUP_FORMULA_RAISED";
/// A formula of his pay group cannot be worked out for him: the rules pay.
pub const GROUP_FORMULA_STOPPED: &str = "GROUP_FORMULA_STOPPED";
/// Warning on one that is read and not confirmed yet: the rules version it was calculated with was corrected since (T-0290). A
/// draft takes the correction at its next calculation; one already sent keeps its amounts, and its approver knows: rejected or withdrawn it is a draft again.
pub const RULES_CORRECTED: &str = "RULES_CORRECTED";

macro_rules! settlement_columns {
    () => {
        "id, employee_id, termination_type, last_working_day, status, service_days, wage_base, award_amount, \
         leave_encashment, loan_deduction, net_amount, calculation, warnings, approval_request_id, note, \
         calculated_at, submitted_at, confirmed_at, created_at, custody_deduction, custody_override_reason, \
         notice_pay, notice_owed, compensation, notice_owed_confirmed, notice_and_compensation_confirmed, \
         contract_compensation, exit_case_id, additions_total, deductions_total, attendance_to_pay, \
         attendance_to_take, salary_to_pay, salary_to_take"
    };
}
pub(crate) use settlement_columns;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementStatus {
    /// Calculated; can be recalculated, sent for confirmation or cancelled.
    Draft,
    /// Sent to the approvals engine (frozen).
    PendingApproval,
    /// Confirmed by a person; outstanding loans settled.
    Confirmed,
    Cancelled,
}

impl SettlementStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            SettlementStatus::Draft => "DRAFT",
            SettlementStatus::PendingApproval => "PENDING_APPROVAL",
            SettlementStatus::Confirmed => "CONFIRMED",
            SettlementStatus::Cancelled => "CANCELLED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "DRAFT" => Some(SettlementStatus::Draft),
            "PENDING_APPROVAL" => Some(SettlementStatus::PendingApproval),
            "CONFIRMED" => Some(SettlementStatus::Confirmed),
            "CANCELLED" => Some(SettlementStatus::Cancelled),
            _ => None,
        }
    }
}

/// Completed service, calendar years / months / days (hire date … last working day).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ServicePeriod {
    pub years: i32,
    pub months: i32,
    pub days: i32,
}

/// What the settlement row keeps of its calculation (jsonb `calculation`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Calculation {
    lines: Vec<EosLine>,
    full_award: i64,
    fraction: (i64, i64),
    leave_wage: i64,
    leave_days_x100: i64,
    /// The days the encashment was paid on, in 1/36500 of a day: `leave_wage × this / (36500 × the rules' leave
    /// days per month)`, rounded once, is the leave line (T-0152 S2). Absent in rows calculated before: those
    /// were paid on `leave_days_x100`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    leave_days_exact: Option<i64>,
    loans_in_payroll: i64,
    rules_effective_from: NaiveDate,
    /// That version, or the correction of it that was in force (0160). Absent in rows calculated before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rules_version_id: Option<Uuid>,
    /// What of that version is below the law (T-0290). Absent when nothing is, and in rows calculated before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rules_below_law: Vec<EosRuleBelowLaw>,
    service: ServicePeriod,
    /// The un-returned custody when calculated (T-0125; absent in older rows).
    #[serde(default)]
    custody: Vec<CustodyItem>,
    /// What the settlement read of its exit case when calculated (T-0152; absent without a case
    /// and in older rows).
    #[serde(default)]
    exit: Option<SettlementExit>,
    /// What the wage was made of (T-0280 S4a). Absent in rows calculated before: they left out the allowances beyond the
    /// contract.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wage_parts: Option<Vec<SettlementWagePart>>,
    /// The calculated award and leave amount while somebody set another one (T-0290 S-G). Absent: the paid one is calculated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    award_calculated: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    leave_calculated: Option<i64>,
    /// The law's Art. 77 compensation, for the type that has one. Absent in rows calculated before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    compensation_calculated: Option<i64>,
    /// What the formulas of his pay group did (T-0290 S-B). Absent when it stated none, and in rows calculated before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    formulas: Vec<SettlementFormulaUse>,
    /// His attendance differences (T-0290). Absent in rows calculated before the settlement took them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attendance: Option<Vec<SettlementDifferenceLine>>,
    /// The months of his last salary (T-0290 S-F1). Absent in rows calculated before the settlement paid it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    salary: Option<Vec<KeptSalaryMonth>>,
}

/// One un-returned custody item of the employee on the settlement (T-0125).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustodyItem {
    /// The custody assignment (`/v1/custody/assignments/{id}`).
    pub assignment_id: Uuid,
    pub asset_id: Uuid,
    pub asset_code: String,
    /// `LAPTOP`, `VEHICLE` …
    pub category: String,
    pub assigned_on: CivilDate,
    /// The asset's book value (0 when unknown): a hint for HR, never charged automatically.
    pub book_value: Money,
    /// The value HR charges the employee for it (a settlement deduction); null = not charged.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub charge: Option<Money>,
}

/// One custody item charged to the employee.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyCharge {
    /// An un-returned assignment of the settlement's employee.
    pub assignment_id: Uuid,
    /// Halalas, 1 – 100 000 000 000.
    pub amount: Money,
}

/// How HR resolves the un-returned custody of a draft settlement. Replaces the previous resolution.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementCustodyInput {
    /// Items deducted from the settlement at the value HR enters (at most 100).
    #[serde(default)]
    pub charges: Vec<CustodyCharge>,
    /// Required to send the settlement while an item is neither returned nor charged: why it may be
    /// waived (10–1000 characters). Audited.
    pub override_reason: Option<String>,
}

/// A settlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Settlement {
    pub id: Uuid,
    pub employee_id: Uuid,
    /// The employee's number and names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee: Option<EmployeeRef>,
    pub termination_type: TerminationType,
    pub last_working_day: CivilDate,
    pub status: SettlementStatus,
    /// Hire date … last working day, inclusive.
    pub service_days: i32,
    pub service: ServicePeriod,
    /// Monthly wage the award is based on: the rules' `wage_components` of the last contract and every recurring
    /// allowance of the employee valid on the last working day.
    pub wage_base: Money,
    /// What the wage is made of, as calculated. Absent when calculated before the allowances beyond the contract
    /// counted; a draft gets it with its next calculation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wage_parts: Option<Vec<SettlementWagePart>>,
    /// The Art. 84 award before any reduction.
    pub full_award: Money,
    /// The fraction applied ("1/1", "1/3", "0/1", …).
    pub award_fraction: String,
    /// The award that is paid: `award_calculated`, or the amount of `award_edit`.
    pub award_amount: Money,
    /// What the rules of the company give, or the formula of his pay group when that is more. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub award_calculated: Money,
    /// Somebody set another amount for the award (`PUT …/amounts`). Absent: nobody did. Show both amounts beside each other.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub award_edit: Option<SettlementEdit>,
    /// Unused annual leave on the last working day, hundredths of a day, as the balance shows it. The leave encashment is paid on these days before they are cut to a hundredth (the leave line can be a few halalas above days x rate) and rounded once, on the money.
    pub leave_days_x100: i64,
    /// The pay of the leave balance that is paid: `leave_calculated`, or the amount of `leave_edit`.
    pub leave_encashment: Money,
    /// The days the encashment was paid on, as calculated (`Calculation::leave_days_exact`).
    #[serde(skip)]
    pub(crate) leave_days_exact: Option<i64>,
    /// Calculated from the leave balance, by the rules or by the formula of his pay group when that is more. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub leave_calculated: Money,
    /// As `award_edit`, for the leave balance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leave_edit: Option<SettlementEdit>,
    /// Outstanding loans deducted by this settlement.
    pub loan_deduction: Money,
    /// Installments a calculated payroll run already holds (deducted by that run, not here).
    pub loans_in_payroll: Money,
    /// Information only (spec 13 §7, T-0163): the part of `loan_deduction` the settlement covers
    /// (award + leave encashment − custody deduction, at least 0). Changes no amount.
    pub loan_covered: Money,
    /// Information only (spec 13 §7, T-0163): the loan balance the settlement does not cover
    /// (`loan_deduction` − `loan_covered`; > 0 exactly when the net is negative because of loans).
    /// Recovery is outside the system; confirmation stays manual.
    pub loan_uncovered: Money,
    /// The un-returned custody of the employee (oldest first) and what HR charges for each.
    pub custody: Vec<CustodyItem>,
    /// Sum of the custody charges, deducted by this settlement.
    pub custody_deduction: Money,
    /// Why un-returned, uncharged custody is waived (set by HR, audited); null = not waived.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub custody_override_reason: Option<String>,
    /// Art. 76: the pay for the notice the employer did not give (line NOTICE_PAY; T-0152). Always
    /// sent since migration 0118; 0 without an exit case.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub notice_pay: Money,
    /// Art. 76: what the worker owes for the notice he did not keep, DEDUCTED (line NOTICE_OWED):
    /// `exit.notice_owed_calculated` once `notice_owed_confirmed`, else 0. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub notice_owed: Money,
    /// HR confirmed that the worker's notice debt is set off against his dues
    /// (`PUT …/exit-lines`). Taken back when a recalculation changes the debt. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub notice_owed_confirmed: bool,
    /// Art. 77: the compensation for a termination without a valid reason (line
    /// ART_77_COMPENSATION), type ART_77_UNLAWFUL only: `contract_compensation` when HR typed it,
    /// else 15 days' wage per year of service (indefinite contract) or the wage of the rest of the
    /// term (fixed term), at least two months' wage; or the formula of his pay group when that is more. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub compensation: Money,
    /// The compensation the contract fixes, typed by HR; absent = the law's amount is calculated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract_compensation: Option<Money>,
    /// The law's compensation (Art. 77), also while `contract_compensation` or a higher formula of his pay group is paid instead. Absent for every other type, and while a
    /// settlement calculated by an earlier release pays the contract's amount.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compensation_calculated: Option<Money>,
    /// HR confirmed that both the Art. 76 notice pay and the Art. 77 compensation are due (warning
    /// NOTICE_AND_COMPENSATION_BOTH; needed to send it). Taken back when a recalculation changes
    /// either amount. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub notice_and_compensation_confirmed: bool,
    /// What the settlement read of its exit case when calculated: who owed the notice, the days,
    /// the wage of the notice lines. Absent for a settlement without an exit case.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit: Option<SettlementExit>,
    /// Art. 88: the last day to pay the dues (`exit.due_by`). Absent without an exit case: the
    /// deadline depends on who ended it, and only the case records that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_by: Option<CivilDate>,
    /// The recorded payment (`POST …/payment`); absent while it is not paid, also after the payment
    /// was reversed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment: Option<SettlementPayment>,
    /// Payment records that were wrong and were taken back (`POST …/payment/reversal`), oldest first.
    /// None of them counts as paid. Always sent since migration 0123.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub payment_reversals: Vec<SettlementPaymentReversal>,
    /// The ways the company may record this payment in: BANK_TRANSFER, and CASH while it recorded its exemption from paying
    /// wages through a bank. Offer no other one. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub payment_methods: Vec<PayoutMethod>,
    /// Additions and deductions somebody added by hand (`POST …/entries`), in the order they were added. They are not in `lines`.
    /// Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub entries: Vec<SettlementEntry>,
    /// Remarks of HR (`POST …/remarks`), in the order they were written. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub remarks: Vec<SettlementRemark>,
    /// The review of his last days (`GET …/attendance-sheet`). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub attendance_sheet: SettlementSheet,
    /// Months since he joined whose payroll run was locked without him and that nothing has paid (warning EARLIER_MONTH_OWED), oldest
    /// first. Answer each with `PUT …/earlier-months/{month}`. Filled by the settlement and its document until it is paid, and
    /// in the answers of sending it and of that operation; empty in the list and in the answers of other changes. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub owed_months: Vec<OwedEarlierMonth>,
    /// The months that were answered in this settlement, oldest first, and those a cancelled one of his answered. Filled where `owed_months` is. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub answered_months: Vec<AnsweredEarlierMonth>,
    /// Changed days of closed months that no payroll run has, once no later run covers him, as calculated; the oldest day first. Only those with
    /// the state TAKEN are in the net: show each with its day, cause and amount before it is sent. Choose with
    /// `PUT …/attendance-differences/{difference_id}`. Once sent they no longer change. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub attendance_lines: Vec<SettlementDifferenceLine>,
    /// Sum of the TAKEN `attendance_lines` in his favour, paid by this settlement (line ATTENDANCE_TO_PAY). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub attendance_to_pay: Money,
    /// Sum of the TAKEN `attendance_lines` against him as an amount of 0 or more, deducted by this settlement (line ATTENDANCE_TO_TAKE). As for
    /// loans and custody, neither a consent nor the limit of half a wage is asked for. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub attendance_to_take: Money,
    /// Changed attendance days of his that no run has and that `attendance_lines` neither take nor leave out, and what they are worth now
    /// (warning ATTENDANCE_DIFFERENCES_OPEN): those without an amount or an answer, and those that became known after the calculation
    /// (recalculate the draft). Those the company does not take back are not in it. Filled by the settlement and its document in every state,
    /// also once it is paid, and in the answer of sending it; null when there is none. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub attendance_differences: Option<OpenDifferenceSum>,
    /// Locked payslips of his that took another unpaid leave than is right today and that nobody answered (warning LATE_UNPAID_LEAVE,
    /// T-0294): `/v1/payroll/late-unpaid-leave`. Not in `net_amount`: a correction of the payslip brings it here. Filled where
    /// `attendance_differences` is; null when there is none. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub late_unpaid_leave: Option<LateUnpaidLeaveSum>,
    /// Monthly sheets that are still open although a run was sent without them (warning PAID_WITHOUT_SHEET), oldest first. What they will say
    /// about him is not known yet. Filled where `attendance_differences` is. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub unconfirmed_sheets: Vec<UnconfirmedSheet>,
    /// Approved business trips of his that no payroll run has or will have, each with its days, and their sum. As soon as one of `salary_months`
    /// counts: every one that began up to the last working day, also one that the open run of such a month carries, for the months never pay a
    /// trip. They are in no amount of this
    /// settlement until somebody takes them into it (`POST …/requests`): each is an addition of its own then, no longer here, and no run takes
    /// it until that addition is deleted or the settlement cancelled. Warning BUSINESS_TRIPS_UNPAID while there is one. The item of business
    /// trips (ADD_READY_BUSINESS_TRIP) typed by hand still stands for every trip that began up to the last working day: no run takes them,
    /// and the warning is silent only when it is exactly their sum. Null when there is none. Filled where `attendance_differences` is. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub unpaid_trips: Option<SettlementUnpaidTrips>,
    /// The same for his approved flight tickets and their item (ADD_READY_FLIGHT_TICKET, warning FLIGHT_TICKETS_UNPAID). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub unpaid_tickets: Option<SettlementUnpaidTickets>,
    /// Leave requests and changes of approved leaves of his that are not final yet and that this settlement counts (warning LEAVE_WAITING), by
    /// their first day: those with a day up to the last working day, and every one with an earned balance. It is not sent while there is one: 409
    /// `open_leaves`. Filled by the settlement and its document until it is cancelled, and in the answer of creating, recalculating and sending
    /// it; elsewhere, as in the list, empty. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub open_leaves: Vec<SettlementOpenLeave>,
    /// The salary up to the last working day (T-0290), oldest month first: each month no sent or locked payroll run has paid, calculated as a run
    /// of his pay group calculates it, with its penalties, custody charges and court holds under the same limits. Frozen once the
    /// settlement is sent: from then on no payroll run pays these months or takes what stands here. Empty when his pay group never had a
    /// payroll run, and for a settlement calculated before this existed. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub salary_months: Vec<SettlementSalaryMonth>,
    /// Sum of the `amount` above zero of the `salary_months` with `counts`, paid by this settlement. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub salary_to_pay: Money,
    /// Sum of the `amount` below zero of the `salary_months` with `counts`, as a positive number, taken by this settlement. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub salary_to_take: Money,
    /// `salary_months` with the records behind them.
    #[serde(skip)]
    pub(crate) salary_kept: Vec<KeptSalaryMonth>,
    /// Sum of the ADDITION `entries` that are paid by this settlement. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub additions_total: Money,
    /// Sum of the ADDITION `entries` that are paid by hand outside it (`payment_way` OUTSIDE_RUN): in no other amount here. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub additions_outside_total: Money,
    /// Sum of the DEDUCTION `entries`, deducted by this settlement. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub deductions_total: Money,
    /// award + leave encashment + notice pay + compensation + additions + attendance to pay + `salary_to_pay` − loan deduction − custody
    /// deduction − notice owed − deductions − attendance to take − `salary_to_take` (may be negative: the employee owes the rest; see `loan_uncovered`).
    pub net_amount: Money,
    /// The exit case the settlement belongs to (the column; `exit` is what was calculated from it).
    #[serde(skip)]
    pub(crate) exit_case_id: Option<Uuid>,
    /// The calculated lines. AWARD_BY_FORMULA and LEAVE_BY_FORMULA are what a formula of his pay group gives above the lines of the
    /// rules (`formulas`). With an edited amount AWARD_EDITED / LEAVE_EDITED (EARNING or DEDUCTION) carry the difference to the
    /// calculated one. The lines and `entries` together are the net,
    /// without the entries that are paid outside.
    pub lines: Vec<EosLine>,
    /// The rules version used.
    pub rules_effective_from: CivilDate,
    /// That version in `GET /v1/eos/rules`, or the correction of it that was used. Not sent when it was calculated before versions
    /// could be corrected: the version of that day was used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rules_version_id: Option<Uuid>,
    /// The values in that version below the legal minimum, each with its article, as calculated (warning RULES_BELOW_LAW,
    /// T-0290). Not sent when none is. One calculated before the check and not confirmed yet says it when it is read, not in the
    /// list; it stops no approval and changes no amount.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rules_below_law: Vec<EosRuleBelowLaw>,
    /// The formulas of his pay group that were in force on the last working day, and what each gave him, as calculated: at most one
    /// for the award, the leave balance and the compensation. Each `raised` or with a `problem` is said to whoever reads or decides it.
    /// Not sent when his group stated none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub formulas: Vec<SettlementFormulaUse>,
    /// LOAN_PAYOUT_IN_PAYROLL (a salary that is not paid yet pays him a loan; blocks sending, T-0279 S5),
    /// NO_CONTRACT (blocks sending), RULES_BELOW_LAW (`rules_below_law`: blocks sending until a lawful rules version applies
    /// to the last working day, then recalculate; one that starts on that very day is corrected), RULES_CORRECTED (the version
    /// used was corrected after the calculation: a draft takes the correction at its next calculation; one already sent keeps its
    /// amounts, and to take the correction its approval is rejected or withdrawn: it is a draft then, to be calculated again; said by the settlement and its document until it is confirmed, not in the list), NET_NEGATIVE, LOANS_IN_PAYROLL, RULES_NEED_VERIFICATION, NO_ANNUAL_LEAVE_TYPE,
    /// BUSINESS_TRIPS_UNPAID (`unpaid_trips`: approved trips that no run pays any more and this settlement does not either; it stops nothing; not in the list), BUSINESS_TRIPS_NO_AMOUNT (an approved trip has no amount, so nobody pays it until HR types it on the trip; it stops nothing; not in the list), BUSINESS_TRIP_BY_HAND (an addition typed by hand is the item of business trips while a run
    /// that is not locked, or was locked after it was added, carries a trip of his, or those additions are more than his unpaid trips; or
    /// that item was typed into the run of one of `salary_months` that counts, while a trip is unpaid: see that he is not paid twice. A run that was never locked can be
    /// neither sent nor locked with it, 409 `run` INPUTS_CHANGED with SETTLED_BY_HAND, and lets it go when it is calculated again; one that
    /// was locked before keeps it. It stops nothing here; not in the list),
    /// FLIGHT_TICKETS_UNPAID (`unpaid_tickets`) and FLIGHT_TICKET_BY_HAND: the same two for approved flight tickets and their item,
    /// CUSTODY_OUTSTANDING (blocks sending), CUSTODY_WAIVED, LOANS_CHANGED, CUSTODY_CHANGED,
    /// ATTENDANCE_DIFFERENCES_OPEN (`attendance_differences`: changed attendance days that neither a run nor this settlement has; they are not in
    /// `net_amount`; it stops nothing; read on its own or as a document, this is the state of now, also after the payment),
    /// LATE_UNPAID_LEAVE (`late_unpaid_leave`: an unpaid leave his salaries do not show, or show and should not; its amounts say what is still
    /// open, 0 where the salary took the day as an absence already; it stops nothing),
    /// ATTENDANCE_CHOICE_OUTDATED (a day changed after somebody chose about its difference: blocks sending until he chooses again, line CHANGED),
    /// ATTENDANCE_OVERTIME_BY_HAND (a TAKEN line has `by_hand`, or a NOT_TAKEN_BACK one has it in his favour: HR settles that part by hand),
    /// ATTENDANCE_DIFFERENCES_CHANGED (one of `attendance_lines` was worth something else when it was approved, so it went back to DRAFT: read
    /// the lines and send it again), PAID_WITHOUT_SHEET (`unconfirmed_sheets`: a monthly
    /// sheet of his is open although his run was sent without it; what it will say is not known; it stops nothing; not in the list), NOTICE_OWED_NOT_DEDUCTED (the worker's notice debt waits for HR's
    /// confirmation), NOTICE_CONFIRMATION_TAKEN_BACK (HR had confirmed that deduction and its amount
    /// changed: blocks sending while a debt is left, until HR deducts it or not on the exit lines),
    /// NOTICE_AND_COMPENSATION_BOTH (blocks sending until HR confirmed it), PAID_BEFORE_LAST_DAY (the
    /// recorded payment is dated before the last working day), FORMULA_STOPPED (a formula of his wage cannot be worked out
    /// for him: the amount entered stands in for it, blocks sending), WAGE_CHANGED (not confirmed yet, and the wage of
    /// the last working day is not the one it was calculated with: recalculate. Once sent only an amount entered in the contract or the
    /// allowances counts, not a formula changed since; its approval then sends it back to DRAFT), EDIT_OUTDATED (an amount set by
    /// hand was made for another calculated amount: blocks sending until an amount is saved again), ENTRY_IN_OPEN_RUN (the same
    /// addition or deduction also stands for him in a payroll run that is not locked, as an entry or as a monthly amount of his: he
    /// would get or lose it twice. Worked out anew when the settlement or its document is read, until it is confirmed; in the list as
    /// of its calculation), NO_FREE_APPROVER (it waits for its approval, and everybody it waits for had a hand in its amounts: hand
    /// the step to another person, or the account owner decides it; also in the answer of the sending, not in the list),
    /// GROUP_FORMULA_RAISED (a formula of his pay group gives him less than the rules of the company: he is paid by the rules),
    /// GROUP_FORMULA_STOPPED (one cannot be worked out for him: the rules pay). Neither stops anything; see `formulas`.
    /// ATTENDANCE_SHEET_MISSING (days up to the last working day were not reviewed), ATTENDANCE_SHEET_CHANGED (they are not as they were
    /// when they were confirmed): each blocks sending while the company asks for the sheet (`final_needs_sheet`); once it was sent it
    /// is only said, the second one until it is paid. NO_SHEET_REVIEWER (the sheet waits, and nobody but the leaver can confirm
    /// it: hand it to somebody). These three are said by the settlement and its document, not in the list,
    /// ATTENDANCE_LEFT_OUT (`attendance_sheet.left_out`: the sheet was dismissed, so these days are neither added nor deducted),
    /// ATTENDANCE_OVERTIME_UNPAID (`attendance_sheet.overtime_unpaid_minutes`: overtime of his is in no amount here, so the receipt must
    /// not say that he received everything). Both stop nothing and are said by the settlement and its document in every state, also
    /// once it is paid,
    /// EARLIER_MONTH_OWED (`owed_months`: blocks sending while nobody decided about one of them, and confirming and paying while one
    /// is left; said where `owed_months` is filled, and by one that came back to DRAFT because of it), EARLIER_MONTH_PAID_LESS (an
    /// addition is lower than what a payroll run was to pay for the months it pays: `answered_months`, `run_amount`; said there too),
    /// SALARY_IN_SENT_RUN (`salary_months`, RUN_NOT_LOCKED: that run pays the month, this settlement does not), SALARY_NOT_CALCULATED (a month
    /// that is not left out has a `problem`: blocks sending), SALARY_SENT_RUN_TOO_LONG (`salary_months`, SENT_RUN_TOO_LONG: nothing is
    /// paid yet, the run can be returned), SALARY_PAID_TOO_LONG (`salary_months`, PAID_TOO_LONG: nothing is taken back by
    /// itself; enter it as a deduction), SALARY_CHANGED (a month was worth something else when it was approved, so it went back to DRAFT:
    /// recalculate; the same code refuses the sending), SALARY_PART_BY_HAND (`outside_amount` of a month this settlement pays: HR pays it by
    /// hand, for no run lists it any more), SALARY_DEDUCTIONS_LEFT (`kept_back` of such a month: penalties or custody charges stay open, and no
    /// later run takes them), SALARY_BANK_FILE_EXPORTED (`bank_file_exported`). All of them as of the last calculation or decision.
    /// SALARY_RUN_CLOSED (the payroll run of one of `salary_months` that counts was sent or locked after this settlement was sent, so the month was
    /// not calculated again: check whether his salary, leave or attendance of that month changed since; it stops nothing. Said by the settlement
    /// and its document while it waits for approval, kept once it is confirmed; in the list only then).
    /// LEAVE_WAITING (`open_leaves`: a leave is not final yet. Decide or withdraw it first: it blocks sending. The approval of a settlement
    /// sends it back to DRAFT then; in the list only after that, until the next calculation), LEAVE_BALANCE_CHANGED (not confirmed yet, and his annual leave balance
    /// on the last working day is not the one it was calculated with, for example because it was corrected by hand: recalculate. Its
    /// approval sends it back to DRAFT then; in the list only after that).
    pub warnings: Vec<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    pub calculated_at: Timestamp,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub submitted_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub confirmed_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementPage {
    pub items: Vec<Settlement>,
    pub page: PageInfo,
    /// How many settlements the filter finds, on every page.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub total: i64,
}

/// What HR says about the exit lines of a draft settlement. Replaces what was said before.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementExitLinesInput {
    /// Deduct what the worker owes for the notice he did not keep (Art. 76,
    /// `exit.notice_owed_calculated`) from his dues. 400 NOTHING_OWED when he owes nothing.
    pub deduct_notice_owed: bool,
    /// Both the notice pay (Art. 76) and the compensation (Art. 77) are due on this settlement.
    /// 400 NOT_BOTH_LINES when it does not carry both.
    pub confirm_notice_and_compensation: bool,
    /// The compensation the contract fixes (Art. 77), halalas 1 – 100 000 000 000 (OUT_OF_RANGE);
    /// null or absent = the law's amount is calculated. Type ART_77_UNLAWFUL only (NOT_FOR_TYPE).
    pub contract_compensation: Option<Money>,
    /// The worker's notice debt HR saw (`exit.notice_owed_calculated`, 0 without one). With it, 409
    /// `seen_notice_owed` AMOUNTS_CHANGED when it is not the amount of today; nothing is stored.
    /// Absent = not checked (as the two below).
    pub seen_notice_owed: Option<Money>,
    /// The `notice_pay` HR saw: 409 `seen_notice_pay` AMOUNTS_CHANGED.
    pub seen_notice_pay: Option<Money>,
    /// The `compensation` HR saw, before the amount this request types: 409 `seen_compensation`
    /// AMOUNTS_CHANGED.
    pub seen_compensation: Option<Money>,
}

/// What HR said about the exit lines, as a calculation reads it.
#[derive(Debug, Clone, Copy, Default)]
struct ExitSaid {
    deduct_notice_owed: bool,
    notice_and_compensation: bool,
    contract_compensation: Option<i64>,
    /// The deduction was taken back before and HR has not answered since. The stored warning is what
    /// remembers it.
    notice_taken_back: bool,
    /// The amounts the confirmations were given for. `Some` on a recalculation: a confirmation
    /// holds only while its amounts are the same. `None`: HR confirms what is calculated now.
    confirmed_for: Option<ConfirmedFor>,
}

#[derive(Debug, Clone, Copy)]
struct ConfirmedFor {
    notice_owed_calculated: i64,
    notice_pay: i64,
    compensation: i64,
}

/// What HR said on `settlement`, held to the amounts it shows.
fn said_on(settlement: &Settlement) -> ExitSaid {
    ExitSaid {
        deduct_notice_owed: settlement.notice_owed_confirmed,
        notice_and_compensation: settlement.notice_and_compensation_confirmed,
        contract_compensation: settlement.contract_compensation.map(Money::halalas),
        notice_taken_back: settlement
            .warnings
            .iter()
            .any(|w| w == NOTICE_CONFIRMATION_TAKEN_BACK),
        confirmed_for: Some(ConfirmedFor {
            notice_owed_calculated: settlement
                .exit
                .map_or(0, |exit| exit.notice_owed_calculated.halalas()),
            notice_pay: settlement.notice_pay.halalas(),
            compensation: settlement.compensation.halalas(),
        }),
    }
}

/// A new settlement draft.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementInput {
    pub employee_id: Uuid,
    pub termination_type: TerminationType,
    /// On or after the hire date.
    pub last_working_day: CivilDate,
    /// Up to 500 characters.
    pub note: Option<String>,
}

/// Recalculate a draft, optionally with new terms.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RecalculateInput {
    pub termination_type: Option<TerminationType>,
    pub last_working_day: Option<CivilDate>,
}

/// The employee block of the settlement document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DocumentEmployee {
    pub employee_code: String,
    pub full_name_ar: String,
    pub full_name_en: String,
    pub hire_date: CivilDate,
}

/// The legal entity block of the settlement document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DocumentEntity {
    pub name_ar: String,
    pub name_en: String,
}

/// Everything the web needs to render (and print to PDF) the settlement: the settlement, who it is
/// for and the employer. Rendering stays in the client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementDocument {
    pub settlement: Settlement,
    pub employee: DocumentEmployee,
    pub legal_entity: DocumentEntity,
    /// True until the settlement is CONFIRMED: print it as a draft.
    pub is_draft: bool,
    pub generated_on: CivilDate,
}

/// One rules version, or a correction of one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EosRulesVersion {
    pub id: Uuid,
    pub effective_from: CivilDate,
    pub rules: EosRules,
    /// Seeded values: verify with counsel before production use.
    pub needs_verification: bool,
    /// What in `rules` gives the employee less than the Labour Law; empty = nothing. Only a version saved before these
    /// limits were checked has any: it stays as it was saved and in force until a correction or a later version.
    pub below_law: Vec<EosRuleBelowLaw>,
    /// The values in `rules` that give more than the Labour Law asks for, named as in `below_law`; empty = none. A correction that
    /// lowers one of them takes something the company had given: say so before it is saved, beside `used_by`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub above_law: Vec<String>,
    pub created_at: Timestamp,
    /// A correction: what it replaced, a version or an earlier correction of the same day.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaces_id: Option<Uuid>,
    /// The correction that replaced this one. Not sent for what is in force from its day, and only that can be corrected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced_by_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correction_reason: Option<String>,
    /// Who wrote the correction. Not sent for a version, nor for a user without an employee record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_by: Option<EmployeeRef>,
    /// The settlements calculated with it, to show before it is corrected. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub used_by: EosRulesUse,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EosRulesList {
    /// By day, oldest first; corrections follow the version of their day in the order they were written.
    pub items: Vec<EosRulesVersion>,
}

/// A new rules version, or with `replaces_id` a correction of one.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EosRulesInput {
    /// For a correction the day of the version it corrects.
    pub effective_from: CivilDate,
    /// The whole rules, for a correction too.
    pub rules: EosRules,
    /// The version or correction this one replaces, the newest of its day.
    pub replaces_id: Option<Uuid>,
    /// 10 to 500 characters; required with `replaces_id` and only then.
    pub correction_reason: Option<String>,
}

// --- calculation --------------------------------------------------------------------------------

/// A calculated settlement before it is stored.
struct Computed {
    service_days: i64,
    wage_base: i64,
    award: i64,
    leave_encashment: i64,
    loan_deduction: i64,
    custody_deduction: i64,
    /// The charges that still apply (items returned since are dropped).
    custody_charges: Vec<CustodyCharge>,
    notice_pay: i64,
    notice_owed: i64,
    notice_owed_confirmed: bool,
    compensation: i64,
    /// Kept only for the type it belongs to.
    contract_compensation: Option<i64>,
    notice_and_compensation_confirmed: bool,
    additions: i64,
    deductions: i64,
    /// (to pay, to take).
    attendance: (i64, i64),
    /// (to pay, to take).
    salary: (i64, i64),
    net: i64,
    calculation: Calculation,
    warnings: Vec<&'static str>,
}

/// The custody part of a settlement (pure; T-0125): the items with their charges, the charges that
/// still apply, the deduction, and the warning when uncharged items remain.
pub(crate) fn resolve_custody(
    outstanding: &[custody::clearance::OutstandingItem],
    charges: &[CustodyCharge],
    waived: bool,
) -> (
    Vec<CustodyItem>,
    Vec<CustodyCharge>,
    i64,
    Option<&'static str>,
) {
    let mut kept = Vec::new();
    let items: Vec<CustodyItem> = outstanding
        .iter()
        .map(|item| {
            let charge = charges
                .iter()
                .find(|c| c.assignment_id == item.assignment_id);
            kept.extend(charge.copied());
            CustodyItem {
                assignment_id: item.assignment_id,
                asset_id: item.asset_id,
                asset_code: item.asset_code.clone(),
                category: item.category.to_owned(),
                assigned_on: CivilDate::from_naive(item.assigned_on),
                book_value: Money::from_halalas(item.value),
                charge: charge.map(|c| c.amount),
            }
        })
        .collect();
    let deduction = kept.iter().map(|c| c.amount.halalas()).sum();
    let unresolved = items.iter().any(|i| i.charge.is_none());
    let warning = match (unresolved, waived) {
        (false, _) => None,
        (true, false) => Some(CUSTODY_OUTSTANDING),
        (true, true) => Some(CUSTODY_WAIVED),
    };
    (items, kept, deduction, warning)
}

/// Calendar years / months / days from `from` to `to` (inclusive).
pub fn service_period(from: NaiveDate, to: NaiveDate) -> ServicePeriod {
    let Some(end) = to.succ_opt() else {
        return ServicePeriod {
            years: 0,
            months: 0,
            days: 0,
        };
    };
    if end <= from {
        return ServicePeriod {
            years: 0,
            months: 0,
            days: 0,
        };
    }
    let mut months = (end.year() - from.year()) * 12 + end.month() as i32 - from.month() as i32;
    let anchor = |m: i32| from.checked_add_months(Months::new(u32::try_from(m).unwrap_or(0)));
    while months > 0 && anchor(months).is_none_or(|a| a > end) {
        months -= 1;
    }
    let days = anchor(months).map_or(0, |a| (end - a).num_days());
    ServicePeriod {
        years: months / 12,
        months: months % 12,
        days: i32::try_from(days).unwrap_or(0),
    }
}

/// The formulas that the pay group of `person` (employee, his legal entity of that day) states on `last_day`.
async fn formulas_of(
    tx: &mut TenantTx,
    person: (Uuid, Uuid),
    last_day: NaiveDate,
) -> Result<BTreeMap<SettlementFormulaKind, StatedFormula>, AppError> {
    if !settlement_formulas::any_stated(tx).await? {
        return Ok(BTreeMap::new());
    }
    let groups: Vec<Uuid> = payroll::pay_groups::of_people_on(tx, last_day, &[person])
        .await?
        .into_values()
        .collect();
    Ok(settlement_formulas::stated_on(tx, &groups, last_day)
        .await?
        .into_iter()
        .map(|((_, kind), stated)| (kind, stated))
        .collect())
}

/// The settlement of `employee_id` ending on `last_day` (no permission check, no write).
async fn compute(
    tx: &mut TenantTx,
    employee_id: Uuid,
    (termination, last_day): (TerminationType, NaiveDate),
    (charges, waived): (&[CustodyCharge], bool),
    (exit_case_id, said): (Option<Uuid>, ExitSaid),
    by_hand: &ByHand,
    (mut attendance, salary, left_out): (
        Vec<SettlementDifferenceLine>,
        Vec<KeptSalaryMonth>,
        Vec<NaiveDate>,
    ),
) -> Result<Computed, AppError> {
    let facts = people::directory::employee_facts(tx, employee_id)
        .await?
        .ok_or_else(|| invalid("employee_id", "NOT_FOUND"))?;
    if last_day < facts.hire_date {
        return Err(invalid("last_working_day", "BEFORE_HIRE_DATE"));
    }
    ensure_setup(tx).await?;
    let rule_versions::InForce {
        id: rules_version_id,
        from: rules_from,
        rules,
        needs_verification,
        ..
    } = rules_on(tx, last_day).await?;
    let rules_below_law = rules.below_legal_minimum();
    let mut warnings = Vec::new();
    if !rules_below_law.is_empty() {
        warnings.push(RULES_BELOW_LAW);
    }
    let last = last_wages(tx, facts.legal_entity_id, last_day, Some(employee_id))
        .await?
        .remove(&employee_id);
    if last.is_none() {
        warnings.push(NO_CONTRACT);
    }
    let last = last.unwrap_or_default();
    if last.stopped() {
        warnings.push(FORMULA_STOPPED);
    }
    let wage = last.wage;
    // Both counts of the same balance: hundredths to show, exact days to pay (T-0152 S2).
    let leave = leave::payroll::annual_days(tx, employee_id, last_day).await?;
    if leave.is_none() {
        warnings.push("NO_ANNUAL_LEAVE_TYPE");
    }
    let of_salary_runs = payroll::last_salary::runs_of(&salary);
    let owed = loans::settlement::outstanding_of(tx, employee_id, &of_salary_runs).await?;
    if owed.in_payroll > 0 {
        warnings.push("LOANS_IN_PAYROLL");
    }
    if loans::run_payout::on_unpaid_payslip(tx, employee_id).await? {
        warnings.push(LOAN_PAYOUT_IN_PAYROLL);
    }
    // He may never be in a run again, so what neither a run nor these lines have is said here (T-0231).
    let left_out = settlement_sheets::left_out_in(&salary, &left_out);
    settlement_differences::drop_left_out(&mut attendance, &left_out);
    warnings.extend(settlement_differences::warnings_of(&attendance));
    warnings.extend(last_salary::warnings_of(&salary));
    let handled = settlement_differences::handled(&attendance);
    let answered = payroll::open_differences::InSettlement {
        handled: &handled,
        left_out: &left_out,
        ..Default::default()
    };
    if payroll::open_differences::waits_beside(tx, employee_id, answered).await? {
        warnings.push(open_attendance::DIFFERENCES_OPEN);
    }
    let service_days = (last_day - facts.hire_date).num_days() + 1;
    let input = EosInput {
        service_days,
        termination,
        wage,
        leave_available_x100: leave.map_or(0, |days| days.x100),
        leave_available_exact: leave.map(|days| days.exact),
        loan_outstanding: owed.free,
    };
    let result = calculate_award(&rules, &input);
    // Un-returned custody (T-0125): charged items are deducted; the rest blocks sending unless HR
    // waived it with a reason.
    let outstanding = custody::clearance::outstanding_of(tx, employee_id).await?;
    let (custody, custody_charges, custody_deduction, custody_warning) =
        resolve_custody(&outstanding, charges, waived);
    warnings.extend(custody_warning);
    let unlawful = termination == TerminationType::Art77Unlawful;
    // The contract that covers the last working day (the one the wage above comes from), never a later one.
    let contract = if exit_case_id.is_some() || unlawful {
        exit_lines::contract_on(tx, employee_id, last_day).await?
    } else {
        None
    };
    // `Some(end)` = a fixed term (no notice, R-NT-05; Art. 77(2) pays the rest of it).
    let fixed_term = contract.filter(|c| c.fixed_term).map(|c| c.end_date);
    let term_days =
        fixed_term.map(|end| end.map_or(0, |end| exit_lines::remaining_term_days(last_day, end)));
    // The formulas of his pay group on his last working day (T-0290 S-B): never less than the rules give him.
    let entity = people::entities::entity_on(tx, &facts, last_day).await?;
    let stated = formulas_of(tx, (employee_id, entity), last_day).await?;
    let person = formula_rules::Person {
        termination,
        basic: wage.basic,
        service_days,
        leave_exact: input.leave_exact(),
        term_days,
        days_per_year: rules.days_per_year,
        stated: &|kind| stated.get(&kind),
    };
    let (award_formula, leave_formula) = person.of_result(&rules, &result);
    let mut lines = result.lines;
    let mut by_formula = |used: Option<&SettlementFormulaUse>, by_rules: i64, code: &str| {
        let calculated = used.map_or(by_rules, |used| used.calculated.halalas());
        if calculated > by_rules {
            lines.push(EosLine {
                code: code.to_owned(),
                kind: EosLineKind::Earning,
                amount: calculated - by_rules,
                quantity: None,
                unit: None,
                rate: None,
                wage_base: None,
            });
        }
        calculated
    };
    let award = by_formula(award_formula.as_ref(), result.award, "AWARD_BY_FORMULA");
    let leave_pay = by_formula(
        leave_formula.as_ref(),
        result.leave_encashment,
        "LEAVE_BY_FORMULA",
    );
    // What somebody set by hand (T-0290 S-G); the calculated amounts stay in `calculation`.
    let applied = by_hand.apply(award, leave_pay);
    warnings.extend(applied.warnings);
    lines.extend(applied.lines);
    if custody_deduction > 0 {
        lines.push(EosLine {
            code: "CUSTODY_CHARGE".to_owned(),
            kind: EosLineKind::Deduction,
            amount: custody_deduction,
            quantity: Some(i64::try_from(custody_charges.len()).unwrap_or(i64::MAX)),
            unit: None,
            rate: None,
            wage_base: None,
        });
    }
    // The exit lines (T-0152 S2): the notice money of the case, the Art. 77 compensation of the type.
    let case = match exit_case_id {
        Some(case_id) => exit_lines::facts_of(tx, case_id).await?,
        None => None,
    };
    let exit_wage = wage.of(&exit_lines::EXIT_WAGE_COMPONENTS);
    let notice = case
        .as_ref()
        .map(|facts| exit_lines::notice_money(facts, fixed_term.is_some(), exit_wage, last_day));
    let notice_pay = notice.map_or(0, |n| n.notice_pay);
    let owed_calculated = notice.map_or(0, |n| n.exit.notice_owed_calculated.halalas());
    let contract_compensation = said.contract_compensation.filter(|_| unlawful);
    let compensated = unlawful.then(|| {
        let term = match term_days {
            Some(remaining_days) => CompensationTerm::Fixed { remaining_days },
            None => CompensationTerm::Indefinite {
                service_days,
                days_per_year: rules.days_per_year,
            },
        };
        let of = |typed| exit_lines::compensation(exit_wage, term, typed);
        (of(contract_compensation), of(None).amount)
    });
    let compensation_calculated = compensated.map(|(_, by_law)| by_law);
    let compensation_formula = compensation_calculated
        .and_then(|by_law| person.use_of(SettlementFormulaKind::Art77, exit_wage, by_law));
    let compensated = compensated.map(|(paid, by_law)| match &compensation_formula {
        // The amount of his contract stands before the formula.
        Some(used) if contract_compensation.is_none() && used.calculated.halalas() > by_law => {
            exit_lines::Compensation {
                amount: used.calculated.halalas(),
                basis: CompensationBasis::GroupFormula,
                days: None,
            }
        }
        _ => paid,
    });
    let formulas: Vec<SettlementFormulaUse> = [award_formula, leave_formula, compensation_formula]
        .into_iter()
        .flatten()
        .collect();
    let typed = contract_compensation.is_some();
    let mut said_of = formulas.iter().filter(|used| used.counts(typed));
    for (code, yes) in [
        (
            GROUP_FORMULA_RAISED,
            said_of.clone().any(|used| used.raised),
        ),
        (
            GROUP_FORMULA_STOPPED,
            said_of.any(|used| used.problem.is_some()),
        ),
    ] {
        if yes {
            warnings.push(code);
        }
    }
    let compensation = compensated.map_or(0, |c| c.amount);
    // A confirmation holds for the amounts HR saw (`confirmed_for`), never for new ones.
    let notice_owed_confirmed = said.deduct_notice_owed
        && owed_calculated > 0
        && said
            .confirmed_for
            .is_none_or(|c| c.notice_owed_calculated == owed_calculated);
    // Said again on every calculation until HR answers; `confirmed_for: None` is that answer.
    let notice_confirmation_taken_back = said.confirmed_for.is_some()
        && !notice_owed_confirmed
        && (said.deduct_notice_owed || said.notice_taken_back);
    let both_lines = notice_pay > 0 && compensation > 0;
    let notice_and_compensation_confirmed = said.notice_and_compensation
        && both_lines
        && said
            .confirmed_for
            .is_none_or(|c| (c.notice_pay, c.compensation) == (notice_pay, compensation));
    let notice_owed = if notice_owed_confirmed {
        owed_calculated
    } else {
        0
    };
    let shortfall = notice.map(|n| i64::from(n.exit.notice_shortfall_days));
    let notice_line = |code: &str, kind, amount| EosLine {
        code: code.to_owned(),
        kind,
        amount,
        quantity: shortfall,
        unit: Some(QuantityUnit::Days),
        rate: Some(format!("1/{}", exit_lines::WAGE_DAYS_PER_MONTH)),
        wage_base: Some(exit_wage),
    };
    if notice_pay > 0 {
        lines.push(notice_line("NOTICE_PAY", EosLineKind::Earning, notice_pay));
    }
    if let Some(c) = compensated.filter(|c| c.amount > 0) {
        lines.push(EosLine {
            code: "ART_77_COMPENSATION".to_owned(),
            kind: EosLineKind::Earning,
            amount: c.amount,
            quantity: c.days,
            unit: c.days.map(|_| QuantityUnit::Days),
            rate: Some(c.basis.code().to_owned()),
            wage_base: (c.basis != CompensationBasis::ContractAmount).then_some(exit_wage),
        });
    }
    if notice_owed > 0 {
        lines.push(notice_line(
            "NOTICE_OWED",
            EosLineKind::Deduction,
            notice_owed,
        ));
    }
    if owed_calculated > 0 && !notice_owed_confirmed {
        warnings.push(NOTICE_OWED_NOT_DEDUCTED);
    }
    if notice_confirmation_taken_back {
        warnings.push(NOTICE_CONFIRMATION_TAKEN_BACK);
    }
    if both_lines {
        warnings.push(NOTICE_AND_COMPENSATION_BOTH);
    }
    let (to_pay, to_take) = payroll::settlement_differences::sums(&attendance);
    lines.extend(settlement_differences::net_lines((to_pay, to_take)));
    let of_salary = payroll::last_salary::sums(&salary);
    lines.extend(last_salary::net_lines(of_salary));
    // `result.net` has what the rules give: the formulas and the amounts set by hand are on top of it.
    let by_hand_more = applied.award - result.award + applied.leave - result.leave_encashment
        + by_hand.additions
        - by_hand.deductions;
    let attendance_more = to_pay - to_take;
    let net = result.net - custody_deduction + notice_pay + compensation - notice_owed
        + by_hand_more
        + attendance_more
        + of_salary.0
        - of_salary.1;
    if net < 0 {
        warnings.push("NET_NEGATIVE");
    }
    if needs_verification {
        warnings.push("RULES_NEED_VERIFICATION");
    }
    Ok(Computed {
        service_days,
        wage_base: result.wage_base,
        award: applied.award,
        leave_encashment: applied.leave,
        loan_deduction: result.loan_deduction,
        custody_deduction,
        custody_charges,
        notice_pay,
        notice_owed,
        notice_owed_confirmed,
        compensation,
        contract_compensation,
        notice_and_compensation_confirmed,
        net,
        calculation: Calculation {
            lines,
            full_award: result.full_award,
            fraction: result.fraction,
            leave_wage: result.leave_wage,
            leave_days_x100: leave.map_or(0, |days| days.x100).max(0),
            leave_days_exact: leave.map(|days| days.exact.max(0)),
            loans_in_payroll: owed.in_payroll,
            rules_effective_from: rules_from,
            rules_version_id: Some(rules_version_id),
            rules_below_law,
            service: service_period(facts.hire_date, last_day),
            custody,
            exit: notice.map(|n| n.exit),
            wage_parts: Some(last.parts(&rules)),
            award_calculated: (applied.award != award).then_some(award),
            leave_calculated: (applied.leave != leave_pay).then_some(leave_pay),
            compensation_calculated,
            formulas,
            attendance: Some(attendance),
            salary: Some(salary),
        },
        attendance: (to_pay, to_take),
        salary: of_salary,
        additions: by_hand.additions,
        deductions: by_hand.deductions,
        warnings,
    })
}

/// Is the wage of the last working day another one than this settlement was calculated with (T-0280 S4a)? So a settlement
/// from before the allowances beyond the contract counted is never confirmed with the lower wage.
///
/// Once sent it keeps the formulas it was calculated with (ADR-0018, point 7): only another amount entered in the contract or
/// the allowances counts then.
pub(crate) async fn wage_changed(tx: &mut TenantTx, s: &Settlement) -> Result<bool, AppError> {
    let facts = people::directory::employee_facts(tx, s.employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let last_day = s.last_working_day.as_naive();
    let last = last_wages(tx, facts.legal_entity_id, last_day, Some(s.employee_id))
        .await?
        .remove(&s.employee_id);
    let sent = s.status != SettlementStatus::Draft;
    // No contract covers the day: not a wage of 0.
    let Some(last) = last else {
        return Ok(sent || s.wage_base.halalas() > 0);
    };
    // Once sent, with the rules it was calculated with: another version or a correction since is no other wage.
    let of_then = if sent {
        rule_versions::used(tx, s).await?
    } else {
        None
    };
    let rules = match of_then {
        Some((rules, _)) => rules,
        None => rules_on(tx, last_day).await?.rules,
    };
    Ok(match &s.wage_parts {
        // By code, in whatever order and in however many parts an older release kept them.
        Some(then) if sent => {
            let entered = |parts: &[SettlementWagePart]| {
                let mut of = BTreeMap::<String, i64>::new();
                for part in parts.iter().filter(|p| p.entered.halalas() > 0) {
                    *of.entry(part.code.clone()).or_default() += part.entered.halalas();
                }
                of
            };
            entered(then) != entered(&last.parts(&rules))
        }
        Some(then) => {
            let amounts = |parts: &[SettlementWagePart]| {
                let mut of = BTreeMap::<String, (i64, bool)>::new();
                for part in parts {
                    let one = of.entry(part.code.clone()).or_default();
                    one.0 += part.amount.halalas();
                    one.1 |= part.formula_stopped;
                }
                of
            };
            amounts(then) != amounts(&last.parts(&rules))
        }
        None => {
            // No parts kept: every wage it was paid on, of the award, the leave balance and the exit lines.
            let exit = last.wage.of(&exit_lines::EXIT_WAGE_COMPONENTS);
            let leave = last.wage.of(&rules.leave_wage_components);
            last.stopped()
                || last.wage.of(&rules.wage_components) != s.wage_base.halalas()
                || s.exit.is_some_and(|then| then.wage_base.halalas() != exit)
                || s.lines.iter().any(|line| {
                    let now = match line.code.as_str() {
                        "LEAVE_ENCASHMENT" => leave,
                        "NOTICE_PAY" | "ART_77_COMPENSATION" => exit,
                        _ => return false,
                    };
                    line.wage_base.is_some_and(|then| then != now)
                })
        }
    })
}

/// Says on a settlement that is read and not confirmed yet whether one of its entries stands in an open run NOW: runs are made and
/// locked after it was calculated.
async fn say_open_run(tx: &mut TenantTx, s: &mut Settlement) -> Result<(), AppError> {
    let open = matches!(
        s.status,
        SettlementStatus::Draft | SettlementStatus::PendingApproval
    );
    if !open {
        return Ok(());
    }
    let items: Vec<_> = s
        .entries
        .iter()
        .map(|entry| (entry.kind, entry.code.as_str()))
        .collect();
    let last_day = s.last_working_day.as_naive();
    let twice = payroll::for_settlement::in_open_runs(tx, s.employee_id, last_day, &items).await?;
    s.warnings
        .retain(|w| w != settlement_amounts::ENTRY_IN_OPEN_RUN);
    if twice {
        s.warnings
            .push(settlement_amounts::ENTRY_IN_OPEN_RUN.to_owned());
    }
    Ok(())
}

/// Says on a settlement that waits for its approval that everybody it waits for had a hand in its amounts.
async fn say_no_free_approver(
    module: &Eos,
    tx: &mut TenantTx,
    s: &mut Settlement,
) -> Result<(), AppError> {
    let Some(request) = s
        .approval_request_id
        .filter(|_| s.status == SettlementStatus::PendingApproval)
    else {
        return Ok(());
    };
    if approvals::stand_in::nobody_may_approve(&module.approvals, tx, request).await? {
        s.warnings.push(NO_FREE_APPROVER.to_owned());
    }
    Ok(())
}

/// Says [`WAGE_CHANGED`] on a settlement that is read and not confirmed yet.
async fn say_wage_changed(tx: &mut TenantTx, s: &mut Settlement) -> Result<(), AppError> {
    let open = matches!(
        s.status,
        SettlementStatus::Draft | SettlementStatus::PendingApproval
    );
    if open && !s.warnings.iter().any(|w| w == WAGE_CHANGED) && wage_changed(tx, s).await? {
        s.warnings.push(WAGE_CHANGED.to_owned());
    }
    Ok(())
}

/// Says on a settlement that is read and not confirmed yet what became of the rules it was calculated with: [`RULES_CORRECTED`],
/// and [`RULES_BELOW_LAW`] when it was calculated before versions were checked (q1059-5). It stops nothing and changes no amount.
async fn say_rules(tx: &mut TenantTx, s: &mut Settlement) -> Result<(), AppError> {
    let open = matches!(
        s.status,
        SettlementStatus::Draft | SettlementStatus::PendingApproval
    );
    if !open {
        return Ok(());
    }
    let Some((rules, corrected)) = rule_versions::used(tx, s).await? else {
        return Ok(());
    };
    if corrected {
        s.warnings.push(RULES_CORRECTED.to_owned());
    }
    if s.rules_below_law.is_empty() {
        s.rules_below_law = rules.below_legal_minimum();
        if !s.rules_below_law.is_empty() && !s.warnings.iter().any(|w| w == RULES_BELOW_LAW) {
            s.warnings.push(RULES_BELOW_LAW.to_owned());
        }
    }
    Ok(())
}

// --- create / recalculate -----------------------------------------------------------------------

/// Needs `eos.settlement.manage`. 400 unknown employee / last day before hire; 409 OPEN_SETTLEMENT
/// when the employee already has an open settlement; 400 `employee_id` OWN_SETTLEMENT. Audited (amounts only).
pub async fn create(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &SettlementInput,
) -> Result<Settlement, AppError> {
    let note = check_note(input.note.as_deref())?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    refuse_own(&mut tx, caller, input.employee_id, "employee_id").await?;
    let mut created = create_in(
        module,
        &mut tx,
        input.employee_id,
        input.termination_type,
        input.last_working_day.as_naive(),
        note,
        Some(caller.principal.membership_id),
    )
    .await?;
    open_leaves::say(&mut tx, &mut created).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SETTLEMENT_CREATED,
            entity_type: "eos_settlement",
            entity_id: Some(created.id),
            before: None,
            after: Some(amounts(&created)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

fn check_note(note: Option<&str>) -> Result<Option<&str>, AppError> {
    let note = note.map(str::trim).filter(|n| !n.is_empty());
    if note.is_some_and(|n| n.chars().count() > MAX_NOTE) {
        return Err(invalid("note", "TOO_LONG"));
    }
    Ok(note)
}

pub(crate) fn amounts(s: &Settlement) -> serde_json::Value {
    json!({
        "employee_id": s.employee_id, "termination_type": s.termination_type,
        "last_working_day": s.last_working_day, "status": s.status, "service_days": s.service_days,
        "award_amount": s.award_amount, "leave_encashment": s.leave_encashment,
        "loan_deduction": s.loan_deduction, "custody_deduction": s.custody_deduction,
        "notice_pay": s.notice_pay, "notice_owed": s.notice_owed, "compensation": s.compensation,
        "award_calculated": s.award_calculated, "leave_calculated": s.leave_calculated,
        "additions_total": s.additions_total, "deductions_total": s.deductions_total,
        "attendance_to_pay": s.attendance_to_pay, "attendance_to_take": s.attendance_to_take,
        "salary_to_pay": s.salary_to_pay, "salary_to_take": s.salary_to_take,
        "net_amount": s.net_amount,
    })
}

/// Calculates and stores a DRAFT in the caller's transaction, WITHOUT permission check or audit
/// (the API service and the demo seed call it).
pub async fn create_in(
    module: &Eos,
    tx: &mut TenantTx,
    employee_id: Uuid,
    termination: TerminationType,
    last_day: NaiveDate,
    note: Option<&str>,
    created_by: Option<Uuid>,
) -> Result<Settlement, AppError> {
    create_for(
        module,
        tx,
        employee_id,
        (termination, last_day),
        note,
        created_by,
        None,
    )
    .await
}

/// The DRAFT of an exit case (T-0152): as [`create_in`], tied to the case from its first
/// calculation, so it carries the notice money of the case.
pub(crate) async fn create_for_case_in(
    module: &Eos,
    tx: &mut TenantTx,
    employee_id: Uuid,
    termination: TerminationType,
    last_day: NaiveDate,
    created_by: Option<Uuid>,
    case_id: Uuid,
) -> Result<Settlement, AppError> {
    create_for(
        module,
        tx,
        employee_id,
        (termination, last_day),
        None,
        created_by,
        Some(case_id),
    )
    .await
}

async fn create_for(
    module: &Eos,
    tx: &mut TenantTx,
    employee_id: Uuid,
    (termination, last_day): (TerminationType, NaiveDate),
    note: Option<&str>,
    created_by: Option<Uuid>,
    exit_case_id: Option<Uuid>,
) -> Result<Settlement, AppError> {
    let attendance = payroll::settlement_differences::lines(tx, employee_id, None).await?;
    let (salary, _) = last_salary::months_of(module, tx, (employee_id, last_day), None).await?;
    let computed = compute(
        tx,
        employee_id,
        (termination, last_day),
        (&[], false),
        (exit_case_id, ExitSaid::default()),
        &ByHand::default(),
        (attendance, salary, Vec::new()),
    )
    .await?;
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM eos_settlements WHERE tenant_id = $1 AND employee_id = $2 \
         AND status <> 'CANCELLED')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check open settlement"))?;
    if open {
        return Err(open_settlement());
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
         wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation, warnings, \
         created_by_membership_id, note, custody_deduction, notice_pay, compensation, exit_case_id, \
         attendance_to_pay, attendance_to_take, salary_to_pay, salary_to_take) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22) \
         ON CONFLICT (tenant_id, employee_id) WHERE status <> 'CANCELLED' DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(termination.db_value())
    .bind(last_day)
    .bind(i32::try_from(computed.service_days).map_err(|_| AppError::internal())?)
    .bind(computed.wage_base)
    .bind(computed.award)
    .bind(computed.leave_encashment)
    .bind(computed.loan_deduction)
    .bind(computed.net)
    .bind(serde_json::to_value(&computed.calculation).map_err(|_| AppError::internal())?)
    .bind(warning_texts(&computed.warnings))
    .bind(created_by)
    .bind(note)
    .bind(computed.custody_deduction)
    .bind(computed.notice_pay)
    .bind(computed.compensation)
    .bind(exit_case_id)
    .bind(computed.attendance.0)
    .bind(computed.attendance.1)
    .bind(computed.salary.0)
    .bind(computed.salary.1)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("insert settlement"))?;
    let id = id.ok_or_else(open_settlement)?;
    let mut created = load(tx, id).await?.ok_or_else(AppError::internal)?;
    settlement_sheets::ask_by_system(module, tx, &mut created, created_by).await?;
    Ok(created)
}

fn open_settlement() -> AppError {
    conflict(
        "The employee already has an open end-of-service settlement.",
        "employee_id",
        "OPEN_SETTLEMENT",
    )
}

fn warning_texts(warnings: &[&str]) -> Vec<String> {
    warnings.iter().map(|w| (*w).to_owned()).collect()
}

/// Needs `eos.settlement.manage`. 404 unknown; 409 NOT_DRAFT. Recalculates with today's data (and
/// the new terms, when given). The system asks for the attendance sheet when the company wants one and no decision fits. Audited.
pub async fn recalculate(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &RecalculateInput,
) -> Result<Settlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    let before = lock_draft(&mut tx, id).await?;
    refuse_own(&mut tx, caller, before.employee_id, "settlement_id").await?;
    let termination = input.termination_type.unwrap_or(before.termination_type);
    let last_day = input.last_working_day.unwrap_or(before.last_working_day);
    if before.exit_case_id.is_some() {
        // The notice days are the case's: other terms here would leave its notice money on a different exit.
        for (field, changed) in [
            ("last_working_day", last_day != before.last_working_day),
            ("termination_type", termination != before.termination_type),
        ] {
            if changed {
                return Err(conflict(
                    "This settlement belongs to an exit case: change the last working day or the reason on the case.",
                    field,
                    TERMS_FROM_EXIT_CASE,
                ));
            }
        }
    }
    let mut after =
        recalculate_in(module, &mut tx, &before, termination, last_day.as_naive()).await?;
    let me = caller.principal.membership_id;
    settlement_sheets::ask_by_system(module, &mut tx, &mut after, Some(me)).await?;
    open_leaves::say(&mut tx, &mut after).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SETTLEMENT_RECALCULATED,
            entity_type: "eos_settlement",
            entity_id: Some(id),
            before: Some(amounts(&before)),
            after: Some(amounts(&after)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

pub(crate) async fn recalculate_in(
    module: &Eos,
    tx: &mut TenantTx,
    current: &Settlement,
    termination: TerminationType,
    last_day: NaiveDate,
) -> Result<Settlement, AppError> {
    let charges = charges_of(current);
    recalculate_with(
        module,
        tx,
        current,
        (termination, last_day),
        &charges,
        current.custody_override_reason.as_deref(),
        said_on(current),
    )
    .await
}

/// The charges a settlement carries (from its custody items).
fn charges_of(settlement: &Settlement) -> Vec<CustodyCharge> {
    settlement
        .custody
        .iter()
        .filter_map(|item| {
            item.charge.map(|amount| CustodyCharge {
                assignment_id: item.assignment_id,
                amount,
            })
        })
        .collect()
}

async fn recalculate_with(
    module: &Eos,
    tx: &mut TenantTx,
    current: &Settlement,
    (termination, last_day): (TerminationType, NaiveDate),
    charges: &[CustodyCharge],
    override_reason: Option<&str>,
    said: ExitSaid,
) -> Result<Settlement, AppError> {
    let by_hand =
        settlement_amounts::by_hand_of(tx, current.id, current.employee_id, last_day).await?;
    let attendance =
        payroll::settlement_differences::lines(tx, current.employee_id, Some(current.id)).await?;
    let whose = (current.employee_id, last_day);
    let (salary, sheet) = last_salary::months_of(module, tx, whose, Some(current)).await?;
    let computed = compute(
        tx,
        current.employee_id,
        (termination, last_day),
        (charges, override_reason.is_some()),
        (current.exit_case_id, said),
        &by_hand,
        (attendance, salary, sheet.days_left_out()),
    )
    .await?;
    sqlx::query(
        "UPDATE eos_settlements SET termination_type = $3, last_working_day = $4, service_days = $5, wage_base = $6, \
         award_amount = $7, leave_encashment = $8, loan_deduction = $9, net_amount = $10, calculation = $11, \
         warnings = $12, custody_deduction = $13, custody_charges = $14, custody_override_reason = $15, \
         notice_pay = $16, notice_owed = $17, compensation = $18, notice_owed_confirmed = $19, \
         notice_and_compensation_confirmed = $20, contract_compensation = $21, \
         additions_total = $22, deductions_total = $23, attendance_to_pay = $24, attendance_to_take = $25, \
         salary_to_pay = $26, salary_to_take = $27, \
         calculated_at = now() WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(current.id)
    .bind(termination.db_value())
    .bind(last_day)
    .bind(i32::try_from(computed.service_days).map_err(|_| AppError::internal())?)
    .bind(computed.wage_base)
    .bind(computed.award)
    .bind(computed.leave_encashment)
    .bind(computed.loan_deduction)
    .bind(computed.net)
    .bind(serde_json::to_value(&computed.calculation).map_err(|_| AppError::internal())?)
    .bind(warning_texts(&computed.warnings))
    .bind(computed.custody_deduction)
    .bind(serde_json::to_value(&computed.custody_charges).map_err(|_| AppError::internal())?)
    .bind(override_reason)
    .bind(computed.notice_pay)
    .bind(computed.notice_owed)
    .bind(computed.compensation)
    .bind(computed.notice_owed_confirmed)
    .bind(computed.notice_and_compensation_confirmed)
    .bind(computed.contract_compensation)
    .bind(computed.additions)
    .bind(computed.deductions)
    .bind(computed.attendance.0)
    .bind(computed.attendance.1)
    .bind(computed.salary.0)
    .bind(computed.salary.1)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("update settlement"))?;
    load(tx, current.id).await?.ok_or_else(AppError::internal)
}

/// The settlement row-locked (404).
pub(crate) async fn lock(tx: &mut TenantTx, id: Uuid) -> Result<Settlement, AppError> {
    sqlx::query("SELECT id FROM eos_settlements WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock settlement"))?;
    load(tx, id).await?.ok_or_else(AppError::not_found)
}

/// [`lock`], 409 NOT_DRAFT unless DRAFT.
pub(crate) async fn lock_draft(tx: &mut TenantTx, id: Uuid) -> Result<Settlement, AppError> {
    let current = lock(tx, id).await?;
    if current.status != SettlementStatus::Draft {
        return Err(conflict(
            "Only a draft settlement can change.",
            "status",
            "NOT_DRAFT",
        ));
    }
    Ok(current)
}

// --- for the exit case (T-0152) -----------------------------------------------------------------

/// The employee's open (not cancelled) settlement, row-locked: its id, status and exit case.
pub(crate) async fn lock_open_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Option<(Uuid, SettlementStatus, Option<Uuid>)>, AppError> {
    let row: Option<(Uuid, String, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, status, exit_case_id FROM eos_settlements WHERE tenant_id = $1 AND employee_id = $2 \
         AND status <> 'CANCELLED' FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock open settlement"))?;
    row.map(|(id, status, case)| {
        SettlementStatus::from_db(&status)
            .map(|status| (id, status, case))
            .ok_or_else(AppError::internal)
    })
    .transpose()
}

/// The settlement of an exit case, as the case reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OfCase {
    pub id: Uuid,
    pub status: SettlementStatus,
    net: i64,
    /// A payment of it was recorded and not undone.
    paid: bool,
}

impl OfCase {
    /// The company owes nothing by it any more: confirmed, and paid, with nothing to pay, or he owes. `exit_list` says the same in SQL.
    pub(crate) fn nothing_to_pay(&self) -> bool {
        self.status == SettlementStatus::Confirmed && (self.paid || self.net <= 0)
    }

    /// What the employee owes the company by a CONFIRMED settlement whose net is below 0, as a positive amount.
    pub(crate) fn owed_by_employee(&self) -> Option<Money> {
        (self.status == SettlementStatus::Confirmed && self.net < 0)
            .then(|| Money::from_halalas(self.net.saturating_neg()))
    }
}

/// The settlement an exit case made (the open one first, else the latest).
pub(crate) async fn of_exit_case(
    tx: &mut TenantTx,
    case_id: Uuid,
) -> Result<Option<OfCase>, AppError> {
    let row: Option<(Uuid, String, i64, bool)> = sqlx::query_as(concat!(
        "SELECT s.id, s.status, s.net_amount, ",
        crate::settlement_list::paid!(),
        " FROM eos_settlements AS s WHERE s.tenant_id = $1 AND s.exit_case_id = $2 \
         ORDER BY (s.status <> 'CANCELLED') DESC, s.created_at DESC, s.id DESC LIMIT 1"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read settlement of exit case"))?;
    row.map(|(id, status, net, paid)| {
        SettlementStatus::from_db(&status)
            .map(|status| OfCase {
                id,
                status,
                net,
                paid,
            })
            .ok_or_else(AppError::internal)
    })
    .transpose()
}

/// Ties a DRAFT settlement to the exit case that made or adopted it.
pub(crate) async fn link_exit_case(
    tx: &mut TenantTx,
    settlement_id: Uuid,
    case_id: Uuid,
) -> Result<(), AppError> {
    sqlx::query("UPDATE eos_settlements SET exit_case_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(settlement_id)
        .bind(case_id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("link settlement to exit case"))?;
    Ok(())
}

/// Cancels a DRAFT settlement in the caller's transaction (the exit case was cancelled).
pub(crate) async fn cancel_draft_in(tx: &mut TenantTx, id: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE eos_settlements SET status = 'CANCELLED' WHERE tenant_id = $1 AND id = $2 AND status = 'DRAFT'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("cancel settlement of exit case"))?;
    Ok(())
}

// --- submit / cancel ----------------------------------------------------------------------------

/// Needs `eos.settlement.manage` (and the approvals submit-on-behalf permission). 409 NOT_DRAFT.
/// Recalculates, then moves the settlement to PENDING_APPROVAL and submits the approvals request
/// (`eos_settlement`, subject = the employee, entity = the settlement) in ONE transaction. Audited.
/// 409 `open_leaves` while a leave it counts is open: [`open_leaves::NOT_APPLIED`], [`open_leaves::WAITING`].
pub async fn submit(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<Settlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    let before = lock_draft(&mut tx, id).await?;
    refuse_own(&mut tx, caller, before.employee_id, "settlement_id").await?;
    // No leave of his is sent, approved or changed until this is committed (T-0153 q1190-3). First of all: it never waits.
    leavers::hold_against_leave(&mut tx, before.employee_id).await?;
    open_leaves::refuse_open(&mut tx, &before).await?;
    // From here on no run and no sheet settles one of his attendance differences (T-0290). Before any loan is locked, as whoever locks a run
    // does (q1142-5).
    payroll::settlement_differences::hold(&mut tx, before.employee_id, true).await?;
    // And no run is calculated, sent or locked while his last salary is read and claimed.
    let last_day = before.last_working_day.as_naive();
    payroll::last_salary::hold(&mut tx, before.employee_id, last_day).await?;
    // No run pays him a loan from now on (T-0279 S5); one that a sent or locked run carries stops the sending below.
    loans::run_payout::leaves(
        &mut tx,
        &payroll::time_locks::LockedMonths,
        (&Actor::from_principal(&caller.principal), meta),
        before.employee_id,
    )
    .await?;
    let fresh = recalculate_in(
        module,
        &mut tx,
        &before,
        before.termination_type,
        before.last_working_day.as_naive(),
    )
    .await?;
    if fresh.warnings.iter().any(|w| w == CUSTODY_OUTSTANDING) {
        return Err(conflict(
            "The employee has un-returned custody: charge each item to the settlement or record an override reason.",
            "custody",
            CUSTODY_OUTSTANDING,
        ));
    }
    if fresh.warnings.iter().any(|w| w == NO_CONTRACT) {
        return Err(conflict(
            "No contract covers his last working day, so his last wage is not known: enter the contract, then recalculate.",
            "wage",
            NO_CONTRACT,
        ));
    }
    if fresh.warnings.iter().any(|w| w == FORMULA_STOPPED) {
        return Err(conflict(
            "A formula of his pay cannot be worked out for him, so his last wage is not known: correct the formula or the data it needs, then recalculate.",
            "wage",
            FORMULA_STOPPED,
        ));
    }
    if !fresh.rules_below_law.is_empty() {
        return Err(AppError {
            message: format!(
                "{} {}",
                below_the_law_text(&fresh.rules_below_law),
                way_out_text(
                    fresh.rules_effective_from.as_naive(),
                    before.last_working_day.as_naive(),
                ),
            ),
            ..conflict("", "rules", RULES_BELOW_LAW)
        });
    }
    if fresh.warnings.iter().any(|w| w == LOAN_PAYOUT_IN_PAYROLL) {
        return Err(conflict(
            "A payroll run pays a loan to the employee and that salary is not paid yet: record its payment, or calculate the run again without the loan, first.",
            "loans",
            LOAN_PAYOUT_IN_PAYROLL,
        ));
    }
    refuse_owed(&mut tx, fresh.employee_id, Step::Send).await?;
    // What HR confirmed holds for the amounts HR saw. When the recalculation above took a confirmation back,
    // nothing is sent (and, as for every refusal here, nothing of the recalculation is stored): HR recalculates
    // or sets the exit lines again, sees the amounts of today and confirms them.
    // The same while a deduction taken back earlier waits for HR's answer. Without a debt there is
    // nothing left to answer.
    settlement_amounts::refuse_outdated(&fresh)?;
    settlement_differences::refuse_unseen(&before, &fresh)?;
    last_salary::refuse_unready(&before, &fresh)?;
    let waits = fresh
        .warnings
        .iter()
        .any(|w| w == NOTICE_CONFIRMATION_TAKEN_BACK)
        && fresh
            .exit
            .is_some_and(|exit| exit.notice_owed_calculated.halalas() > 0);
    if waits
        || (before.notice_owed_confirmed && !fresh.notice_owed_confirmed)
        || (before.notice_and_compensation_confirmed && !fresh.notice_and_compensation_confirmed)
    {
        return Err(conflict(
            "The amounts changed since they were confirmed: recalculate the settlement and confirm its exit lines again.",
            "exit_lines",
            CONFIRMATION_OUTDATED,
        ));
    }
    if exit_lines::NOTICE_AND_COMPENSATION_NEED_HR_CONFIRMATION
        && fresh.notice_pay.halalas() > 0
        && fresh.compensation.halalas() > 0
        && !fresh.notice_and_compensation_confirmed
    {
        return Err(conflict(
            "The settlement carries both the notice pay and the compensation: confirm that both are due first.",
            "exit_lines",
            NOTICE_AND_COMPENSATION_BOTH,
        ));
    }
    settlement_sheets::refuse_without(module, &mut tx, &fresh).await?;
    let mut facts = settlement_amounts::facts_of(&fresh);
    for (name, value) in earlier_months::facts_of(&mut tx, &fresh).await? {
        facts.insert(name.to_owned(), json!(value));
    }
    facts.insert(
        "termination_type".to_owned(),
        json!(fresh.termination_type.db_value()),
    );
    facts.insert("service_days".to_owned(), json!(fresh.service_days));
    facts.insert("net_amount".to_owned(), json!(fresh.net_amount.halalas()));
    let approval = approvals::requests::submit_in(
        &module.approvals,
        &mut tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: APPROVAL_TYPE_CODE.to_owned(),
            subject_ref: Some(fresh.employee_id),
            entity_ref: Some(id),
            facts: Some(serde_json::Value::Object(facts)),
        },
    )
    .await?;
    // While it is a DRAFT: the rows of a sent settlement never change.
    payroll::settlement_differences::claim(
        &mut tx,
        caller.principal.membership_id,
        (id, fresh.employee_id),
        &fresh.attendance_lines,
    )
    .await?;
    payroll::last_salary::claim(&mut tx, (id, fresh.employee_id), &fresh.salary_kept).await?;
    sqlx::query(
        "UPDATE eos_settlements SET status = 'PENDING_APPROVAL', approval_request_id = $3, submitted_at = now() \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(approval.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("submit settlement"))?;
    let mut after = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    say_no_free_approver(module, &mut tx, &mut after).await?;
    earlier_months::say(&mut tx, &mut after).await?;
    open_attendance::say(module, &mut tx, &mut after).await?;
    open_leaves::say(&mut tx, &mut after).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SETTLEMENT_SUBMITTED,
            entity_type: "eos_settlement",
            entity_id: Some(id),
            before: Some(json!({ "status": before.status })),
            after: Some(json!({
                "status": after.status, "approval_request_id": approval.id, "net_amount": after.net_amount,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Needs `eos.settlement.manage`. 409 NOT_DRAFT. Audited.
pub async fn cancel(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<Settlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    let before = lock_draft(&mut tx, id).await?;
    refuse_own(&mut tx, caller, before.employee_id, "settlement_id").await?;
    sqlx::query("UPDATE eos_settlements SET status = 'CANCELLED' WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("cancel settlement"))?;
    earlier_months::released(&mut tx, caller, meta, (id, None)).await?;
    let after = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SETTLEMENT_CANCELLED,
            entity_type: "eos_settlement",
            entity_id: Some(id),
            before: Some(json!({ "status": before.status })),
            after: Some(json!({ "status": after.status })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

// --- custody (T-0125) ---------------------------------------------------------------------------

/// The trimmed override reason of a valid input; 400 for a bad shape (pure).
fn check_custody_input(input: &SettlementCustodyInput) -> Result<Option<&str>, AppError> {
    let mut problems = Vec::new();
    if input.charges.len() > MAX_CHARGES {
        problems.push(field_error("charges", "TOO_MANY"));
    }
    for (i, charge) in input.charges.iter().enumerate() {
        if !(1..=MAX_CHARGE).contains(&charge.amount.halalas()) {
            problems.push(field_error(format!("charges[{i}].amount"), "OUT_OF_RANGE"));
        }
        if input.charges[..i]
            .iter()
            .any(|c| c.assignment_id == charge.assignment_id)
        {
            problems.push(field_error(
                format!("charges[{i}].assignment_id"),
                "DUPLICATE",
            ));
        }
    }
    let reason = input
        .override_reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    if let Some(r) = reason {
        let length = r.chars().count();
        if length < MIN_OVERRIDE_REASON {
            problems.push(field_error("override_reason", "TOO_SHORT"));
        } else if length > MAX_OVERRIDE_REASON {
            problems.push(field_error("override_reason", "TOO_LONG"));
        }
    }
    if problems.is_empty() {
        Ok(reason)
    } else {
        Err(AppError::validation(problems))
    }
}

/// Needs `eos.settlement.manage`. 404 unknown; 409 NOT_DRAFT; 400 bad input or a charge for an
/// assignment that is not an un-returned item of the employee (NOT_OUTSTANDING). Replaces the
/// custody charges and the override reason, then recalculates. Audited (the charges and the
/// reason: the reason is the accountability record of the waiver).
pub async fn resolve_custody_of(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &SettlementCustodyInput,
) -> Result<Settlement, AppError> {
    let reason = check_custody_input(input)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    let before = lock_draft(&mut tx, id).await?;
    refuse_own(&mut tx, caller, before.employee_id, "settlement_id").await?;
    let outstanding = custody::clearance::outstanding_of(&mut tx, before.employee_id).await?;
    let unknown: Vec<_> = input
        .charges
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            !outstanding
                .iter()
                .any(|o| o.assignment_id == c.assignment_id)
        })
        .map(|(i, _)| field_error(format!("charges[{i}].assignment_id"), "NOT_OUTSTANDING"))
        .collect();
    if !unknown.is_empty() {
        return Err(AppError::validation(unknown));
    }
    let after = recalculate_with(
        module,
        &mut tx,
        &before,
        (before.termination_type, before.last_working_day.as_naive()),
        &input.charges,
        reason,
        said_on(&before),
    )
    .await?;
    let resolution = |s: &Settlement| {
        json!({
            "charges": charges_of(s), "custody_deduction": s.custody_deduction,
            "override_reason": s.custody_override_reason, "net_amount": s.net_amount,
        })
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SETTLEMENT_CUSTODY_RESOLVED,
            entity_type: "eos_settlement",
            entity_id: Some(id),
            before: Some(resolution(&before)),
            after: Some(resolution(&after)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

// --- exit lines (T-0152 S2) ---------------------------------------------------------------------

/// 409 on the exit lines: an amount HR saw is not the amount of today (T-0116 q917-10).
pub const AMOUNTS_CHANGED: &str = "AMOUNTS_CHANGED";

/// The seen amounts of `input` that are not current. The amounts of today are those of `after`; the
/// compensation follows what this very request types, so it is also held to the stored one.
fn amounts_changed(
    input: &SettlementExitLinesInput,
    before: &Settlement,
    after: &Settlement,
) -> Vec<&'static str> {
    let owed = after
        .exit
        .map_or(Money::from_halalas(0), |e| e.notice_owed_calculated);
    let retyped = before.contract_compensation != after.contract_compensation;
    let differs = |seen: Option<Money>, now: Money| seen.is_some_and(|seen| seen != now);
    let mut changed = Vec::new();
    if differs(input.seen_notice_owed, owed) {
        changed.push("seen_notice_owed");
    }
    if differs(input.seen_notice_pay, after.notice_pay) {
        changed.push("seen_notice_pay");
    }
    if differs(input.seen_compensation, before.compensation)
        || (!retyped && differs(input.seen_compensation, after.compensation))
    {
        changed.push("seen_compensation");
    }
    changed
}

/// Needs `eos.settlement.manage`. 404 unknown; 409 NOT_DRAFT, `seen_…` AMOUNTS_CHANGED (nothing is
/// stored); 400 `contract_compensation`
/// OUT_OF_RANGE / NOT_FOR_TYPE, `deduct_notice_owed` NOTHING_OWED, `confirm_notice_and_compensation`
/// NOT_BOTH_LINES. Replaces what HR said about the exit lines, then recalculates: the confirmations
/// are given for the amounts of this answer. Audited (amounts and the two confirmations).
pub async fn resolve_exit_lines_of(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &SettlementExitLinesInput,
) -> Result<Settlement, AppError> {
    let typed = input.contract_compensation.map(Money::halalas);
    if typed.is_some_and(|amount| !(1..=exit_lines::MAX_CONTRACT_COMPENSATION).contains(&amount)) {
        return Err(invalid("contract_compensation", "OUT_OF_RANGE"));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    let before = lock_draft(&mut tx, id).await?;
    refuse_own(&mut tx, caller, before.employee_id, "settlement_id").await?;
    if typed.is_some() && before.termination_type != TerminationType::Art77Unlawful {
        return Err(invalid("contract_compensation", "NOT_FOR_TYPE"));
    }
    let charges = charges_of(&before);
    let after = recalculate_with(
        module,
        &mut tx,
        &before,
        (before.termination_type, before.last_working_day.as_naive()),
        &charges,
        before.custody_override_reason.as_deref(),
        ExitSaid {
            deduct_notice_owed: input.deduct_notice_owed,
            notice_and_compensation: input.confirm_notice_and_compensation,
            contract_compensation: typed,
            notice_taken_back: false,
            confirmed_for: None,
        },
    )
    .await?;
    let changed = amounts_changed(input, &before, &after);
    if !changed.is_empty() {
        let mut error = conflict(
            "The amounts changed since they were read: recalculate the settlement and check them again.",
            changed[0],
            AMOUNTS_CHANGED,
        );
        for field in &changed[1..] {
            error.details.push(field_error(*field, AMOUNTS_CHANGED));
        }
        return Err(error);
    }
    let mut problems = Vec::new();
    if input.deduct_notice_owed && !after.notice_owed_confirmed {
        problems.push(field_error("deduct_notice_owed", "NOTHING_OWED"));
    }
    if input.confirm_notice_and_compensation && !after.notice_and_compensation_confirmed {
        problems.push(field_error(
            "confirm_notice_and_compensation",
            "NOT_BOTH_LINES",
        ));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    settlement_amounts::note_compensation(&mut tx, caller, &before, &after).await?;
    let said = |s: &Settlement| {
        json!({
            "notice_pay": s.notice_pay, "notice_owed": s.notice_owed,
            "notice_owed_confirmed": s.notice_owed_confirmed, "compensation": s.compensation,
            "contract_compensation": s.contract_compensation,
            "notice_and_compensation_confirmed": s.notice_and_compensation_confirmed,
            "net_amount": s.net_amount,
        })
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SETTLEMENT_EXIT_LINES_RESOLVED,
            entity_type: "eos_settlement",
            entity_id: Some(id),
            before: Some(said(&before)),
            after: Some(said(&after)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// The custody a settlement row was frozen with, charged or waived (the decision job compares it with
/// the custody outstanding at approval and closes it).
pub(crate) fn frozen_custody(
    calculation: serde_json::Value,
) -> Option<Vec<custody::exit::ExitItem>> {
    let calculation: Calculation = serde_json::from_value(calculation).ok()?;
    Some(
        calculation
            .custody
            .iter()
            .map(|item| custody::exit::ExitItem {
                assignment_id: item.assignment_id,
                charged: item.charge.is_some(),
            })
            .collect(),
    )
}

// --- read ---------------------------------------------------------------------------------------

/// Needs `eos.settlement.read`. 404 unknown.
pub async fn get(module: &Eos, caller: &Caller<'_>, id: Uuid) -> Result<Settlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_READ).await?;
    let mut found = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    say_wage_changed(&mut tx, &mut found).await?;
    say_open_run(&mut tx, &mut found).await?;
    last_salary::say_run_closed(&mut tx, &mut found).await?;
    say_no_free_approver(module, &mut tx, &mut found).await?;
    say_rules(&mut tx, &mut found).await?;
    settlement_sheets::say(module, &mut tx, &mut found).await?;
    earlier_months::say(&mut tx, &mut found).await?;
    open_attendance::say(module, &mut tx, &mut found).await?;
    open_leaves::say(&mut tx, &mut found).await?;
    tx.commit().await?;
    Ok(found)
}

/// Needs `eos.settlement.read`. 404 unknown. The data of the printable settlement (names of the
/// employee and the employer included; never logged).
pub async fn document(
    module: &Eos,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<SettlementDocument, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_READ).await?;
    let mut settlement = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    say_wage_changed(&mut tx, &mut settlement).await?;
    say_open_run(&mut tx, &mut settlement).await?;
    last_salary::say_run_closed(&mut tx, &mut settlement).await?;
    say_no_free_approver(module, &mut tx, &mut settlement).await?;
    say_rules(&mut tx, &mut settlement).await?;
    settlement_sheets::say(module, &mut tx, &mut settlement).await?;
    earlier_months::say(&mut tx, &mut settlement).await?;
    open_attendance::say(module, &mut tx, &mut settlement).await?;
    open_leaves::say(&mut tx, &mut settlement).await?;
    let facts = people::directory::employee_facts(&mut tx, settlement.employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let employee = people::insights::employee_refs(&mut tx, &[settlement.employee_id])
        .await?
        .into_iter()
        .next()
        .ok_or_else(AppError::internal)?;
    // His employer on the last working day, also when he moved since.
    let last_day = settlement.last_working_day.as_naive();
    let employer = people::entities::entity_on(&mut tx, &facts, last_day).await?;
    let entity = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .find(|(entity, _, _)| *entity == employer)
        .map(|(_, name_ar, name_en)| DocumentEntity { name_ar, name_en })
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(SettlementDocument {
        is_draft: settlement.status != SettlementStatus::Confirmed,
        settlement,
        employee: DocumentEmployee {
            employee_code: employee.employee_code,
            full_name_ar: employee.full_name_ar,
            full_name_en: employee.full_name_en,
            hire_date: CivilDate::from_naive(facts.hire_date),
        },
        legal_entity: entity,
        generated_on: CivilDate::from_naive(module.today()),
    })
}

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<Settlement>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        settlement_columns!(),
        " FROM eos_settlements WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find settlement"))?;
    let mut found = row
        .as_ref()
        .map(to_settlement)
        .transpose()
        .map_err(query_failed("decode settlement"))?;
    if let Some(settlement) = found.as_mut() {
        let one = std::slice::from_mut(settlement);
        settlement_payments::fill(tx, one).await?;
        settlement_amounts::fill(tx, one).await?;
        settlement_sheets::fill(tx, one).await?;
        settlement_differences::fill(tx, one).await?;
    }
    Ok(found)
}

pub(crate) fn to_settlement(row: &sqlx::postgres::PgRow) -> Result<Settlement, sqlx::Error> {
    let decode = |what: &str| sqlx::Error::Decode(what.to_owned().into());
    let termination: String = row.try_get("termination_type")?;
    let status: String = row.try_get("status")?;
    let calculation: serde_json::Value = row.try_get("calculation")?;
    let calculation: Calculation =
        serde_json::from_value(calculation).map_err(|_| decode("calculation"))?;
    let last: NaiveDate = row.try_get("last_working_day")?;
    let at = |column: &str| -> Result<Option<Timestamp>, sqlx::Error> {
        let value: Option<DateTime<Utc>> = row.try_get(column)?;
        Ok(value.map(Timestamp::from_datetime))
    };
    let money = |column: &str| -> Result<Money, sqlx::Error> {
        Ok(Money::from_halalas(row.try_get(column)?))
    };
    let calculated: DateTime<Utc> = row.try_get("calculated_at")?;
    let created: DateTime<Utc> = row.try_get("created_at")?;
    let loan_deduction = money("loan_deduction")?;
    let net_amount = money("net_amount")?;
    let (loan_covered, loan_uncovered) = loan_cover(loan_deduction, net_amount);
    let award_amount = money("award_amount")?;
    let leave_encashment = money("leave_encashment")?;
    let compensation = money("compensation")?;
    let contract_compensation = row
        .try_get::<Option<i64>, _>("contract_compensation")?
        .map(Money::from_halalas);
    let unlawful = termination == TerminationType::Art77Unlawful.db_value();
    let salary_kept = calculation.salary.unwrap_or_default();
    Ok(Settlement {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        employee: None,
        termination_type: TerminationType::from_db(&termination)
            .ok_or_else(|| decode("termination type"))?,
        last_working_day: CivilDate::from_naive(last),
        status: SettlementStatus::from_db(&status).ok_or_else(|| decode("status"))?,
        service_days: row.try_get("service_days")?,
        service: calculation.service,
        wage_base: money("wage_base")?,
        wage_parts: calculation.wage_parts,
        full_award: Money::from_halalas(calculation.full_award),
        award_fraction: format!("{}/{}", calculation.fraction.0, calculation.fraction.1),
        award_amount,
        award_calculated: calculation
            .award_calculated
            .map_or(award_amount, Money::from_halalas),
        award_edit: None,
        leave_days_x100: calculation.leave_days_x100,
        leave_days_exact: calculation.leave_days_exact,
        leave_encashment,
        leave_calculated: calculation
            .leave_calculated
            .map_or(leave_encashment, Money::from_halalas),
        leave_edit: None,
        loan_deduction,
        loans_in_payroll: Money::from_halalas(calculation.loans_in_payroll),
        loan_covered,
        loan_uncovered,
        custody: calculation.custody,
        custody_deduction: money("custody_deduction")?,
        custody_override_reason: row.try_get("custody_override_reason")?,
        notice_pay: money("notice_pay")?,
        notice_owed: money("notice_owed")?,
        notice_owed_confirmed: row.try_get("notice_owed_confirmed")?,
        compensation,
        contract_compensation,
        compensation_calculated: calculation
            .compensation_calculated
            .map(Money::from_halalas)
            // An older row: what it pays is the law's amount unless the contract's was typed.
            .or((unlawful && contract_compensation.is_none()).then_some(compensation)),
        notice_and_compensation_confirmed: row.try_get("notice_and_compensation_confirmed")?,
        exit: calculation.exit,
        due_by: calculation.exit.map(|exit| exit.due_by),
        payment: None,
        payment_reversals: Vec::new(),
        payment_methods: Vec::new(),
        entries: Vec::new(),
        remarks: Vec::new(),
        attendance_sheet: SettlementSheet::default(),
        owed_months: Vec::new(),
        answered_months: Vec::new(),
        attendance_lines: calculation.attendance.unwrap_or_default(),
        salary_months: salary_kept.iter().map(|one| one.month.clone()).collect(),
        salary_to_pay: money("salary_to_pay")?,
        salary_to_take: money("salary_to_take")?,
        salary_kept,
        attendance_to_pay: money("attendance_to_pay")?,
        attendance_to_take: money("attendance_to_take")?,
        attendance_differences: None,
        late_unpaid_leave: None,
        unconfirmed_sheets: Vec::new(),
        unpaid_trips: None,
        unpaid_tickets: None,
        open_leaves: Vec::new(),
        additions_total: money("additions_total")?,
        // Summed when the entries are read.
        additions_outside_total: Money::from_halalas(0),
        deductions_total: money("deductions_total")?,
        net_amount,
        exit_case_id: row.try_get("exit_case_id")?,
        lines: calculation.lines,
        rules_effective_from: CivilDate::from_naive(calculation.rules_effective_from),
        rules_version_id: calculation.rules_version_id,
        rules_below_law: calculation.rules_below_law,
        formulas: calculation.formulas,
        warnings: row.try_get("warnings")?,
        approval_request_id: row.try_get("approval_request_id")?,
        note: row.try_get("note")?,
        calculated_at: Timestamp::from_datetime(calculated),
        submitted_at: at("submitted_at")?,
        confirmed_at: at("confirmed_at")?,
        created_at: Timestamp::from_datetime(created),
    })
}

/// (covered, uncovered) part of the loan deduction (spec 13 §7, T-0163). The net is
/// `available − loan_deduction`, so the uncovered part is the negative net, capped at the loan
/// deduction (custody charges that alone exceed the settlement are not a loan balance).
/// Information only: no amount of the settlement changes.
fn loan_cover(loan_deduction: Money, net_amount: Money) -> (Money, Money) {
    let loans = loan_deduction.halalas().max(0);
    let uncovered = net_amount.halalas().min(0).saturating_neg().min(loans);
    (
        Money::from_halalas(loans - uncovered),
        Money::from_halalas(uncovered),
    )
}

// --- rules --------------------------------------------------------------------------------------

/// Needs `eos.settlement.read`. Every version, oldest first (seeds the defaults on first use).
pub async fn list_rules(module: &Eos, caller: &Caller<'_>) -> Result<EosRulesList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_READ).await?;
    ensure_setup(&mut tx).await?;
    let items = rule_versions::all(&mut tx).await?;
    tx.commit().await?;
    Ok(EosRulesList { items })
}

/// Every value of `below` with its article.
fn below_the_law_text(below: &[EosRuleBelowLaw]) -> String {
    let named: Vec<String> = below
        .iter()
        .map(|b| format!("rules.{} (Art. {})", b.field, b.article))
        .collect();
    format!(
        "Values in the rules version below the legal minimum (Saudi Labour Law): {}.",
        named.join(", ")
    )
}

/// What HR can do about a version below the legal minimum that starts on `version` and applies to `last_day`. The version in
/// force is the latest one starting on or before that day (the oldest one when all start later); two never start on one day, but one
/// is corrected for its own day.
fn way_out_text(version: NaiveDate, last_day: NaiveDate) -> String {
    match version.cmp(&last_day) {
        std::cmp::Ordering::Less => format!(
            "Add a rules version that starts after {version} and on or before {last_day}, his last working day, then recalculate."
        ),
        std::cmp::Ordering::Equal => format!(
            "That version starts on {version}, his last working day itself: correct that version for the same day, then recalculate. Do \
             not change the last working day for this."
        ),
        std::cmp::Ordering::Greater => format!(
            "No rules version starts on or before {last_day}, his last working day; the one used starts on {version}. Add a rules \
             version that starts on or before {last_day}, then recalculate."
        ),
    }
}

/// 400 BELOW_LEGAL_MINIMUM at every value of `below`, its article in the text (T-0290).
fn below_the_law(below: &[EosRuleBelowLaw]) -> AppError {
    let details = below
        .iter()
        .map(|b| field_error(format!("rules.{}", b.field), "BELOW_LEGAL_MINIMUM"))
        .collect();
    AppError {
        message: below_the_law_text(below),
        ..AppError::validation(details)
    }
}

/// Needs `eos.rule.manage`. 400 invalid rules, or BELOW_LEGAL_MINIMUM when they give less than the law; 409 DUPLICATE when a version already starts on
/// that date. With `replaces_id` it corrects that version for its own day, with a reason: 400 `correction_reason`, `replaces_id`
/// NOT_FOUND or `effective_from` DAY_MISMATCH; 409 `replaces_id` REPLACED when it was corrected already.
/// A version written by a person is not flagged for verification, unless it left out a termination type (completed with the law's policy, T-0152). Audited.
pub async fn create_rules_version(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &EosRulesInput,
) -> Result<EosRulesVersion, AppError> {
    let correction =
        rule_versions::correction(input.replaces_id, input.correction_reason.as_deref())?;
    // T-0152: a client that does not know every termination type yet sends fewer; the law's policy
    // completes them and the version stays flagged for verification.
    let mut rules = input.rules.clone();
    let completed = !rules.complete_awards().is_empty();
    let problems = rules.problems();
    if !problems.is_empty() {
        return Err(AppError::validation(
            problems
                .into_iter()
                .map(|(field, code)| field_error(field, code))
                .collect(),
        ));
    }
    let below = rules.below_legal_minimum();
    if !below.is_empty() {
        return Err(below_the_law(&below));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    let rules = serde_json::to_value(&rules).map_err(|_| AppError::internal())?;
    let from = input.effective_from.as_naive();
    let id = match correction {
        Some(what) => {
            let by = caller.principal.membership_id;
            rule_versions::correct(&mut tx, by, what, from, &rules, completed).await?
        }
        None => insert_version(&mut tx, from, &rules, completed).await?,
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RULES_VERSION_CREATED,
            entity_type: "eos_rules",
            entity_id: Some(id),
            before: None,
            // The reason of a correction is free text: it stays in its own row.
            after: Some(json!({
                "effective_from": input.effective_from, "rules": rules, "replaces_id": input.replaces_id,
            })),
        },
    )
    .await?;
    let created = rule_versions::all(&mut tx)
        .await?
        .into_iter()
        .find(|v| v.id == id)
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(created)
}

async fn insert_version(
    tx: &mut TenantTx,
    from: NaiveDate,
    rules: &serde_json::Value,
    needs_verification: bool,
) -> Result<Uuid, AppError> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO eos_rules (tenant_id, effective_from, rules, needs_verification) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (tenant_id, effective_from) DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(rules)
    .bind(needs_verification)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("insert eos rules"))?;
    id.ok_or_else(|| {
        conflict(
            "A rules version already starts on that date.",
            "effective_from",
            "DUPLICATE",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_out_of_a_version_below_the_law_follows_the_two_days() {
        let day = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        let later = way_out_text(day(1, 1), day(5, 31));
        assert!(later.contains("after 2026-01-01 and on or before 2026-05-31"));
        // Two versions never start on one day: that one is corrected.
        let same = way_out_text(day(5, 31), day(5, 31));
        assert!(same.contains("correct that version for the same day"));
        assert!(same.contains("Do not change the last working day"));
        assert!(!same.contains("Add a rules version"));
        let oldest = way_out_text(day(6, 1), day(5, 31));
        assert!(oldest.contains("starts on or before 2026-05-31, then recalculate"));
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn service_periods() {
        let p = |a, b| {
            let s = service_period(a, b);
            (s.years, s.months, s.days)
        };
        assert_eq!(p(d(2020, 1, 1), d(2026, 12, 31)), (7, 0, 0));
        assert_eq!(p(d(2020, 1, 15), d(2026, 3, 20)), (6, 2, 6));
        assert_eq!(p(d(2026, 1, 10), d(2026, 2, 9)), (0, 1, 0));
        assert_eq!(p(d(2026, 1, 10), d(2026, 2, 8)), (0, 0, 30));
        assert_eq!(p(d(2026, 5, 1), d(2026, 5, 1)), (0, 0, 1));
        assert_eq!(p(d(2026, 5, 2), d(2026, 5, 1)), (0, 0, 0));
    }

    fn item(n: u128, value: i64) -> custody::clearance::OutstandingItem {
        custody::clearance::OutstandingItem {
            assignment_id: Uuid::from_u128(n),
            asset_id: Uuid::from_u128(100 + n),
            asset_code: format!("A-{n}"),
            category: "LAPTOP",
            assigned_on: d(2025, 1, 1),
            value,
        }
    }

    fn charge(n: u128, amount: i64) -> CustodyCharge {
        CustodyCharge {
            assignment_id: Uuid::from_u128(n),
            amount: Money::from_halalas(amount),
        }
    }

    #[test]
    fn no_custody_needs_nothing() {
        let (items, kept, deduction, warning) = resolve_custody(&[], &[], false);
        assert!(items.is_empty() && kept.is_empty());
        assert_eq!((deduction, warning), (0, None));
    }

    #[test]
    fn uncharged_custody_blocks_unless_waived() {
        let outstanding = [item(1, 350_000), item(2, 0)];
        let (items, _, deduction, warning) = resolve_custody(&outstanding, &[], false);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].book_value, Money::from_halalas(350_000));
        assert_eq!(items[0].charge, None);
        assert_eq!((deduction, warning), (0, Some(CUSTODY_OUTSTANDING)));
        let (_, _, _, warning) = resolve_custody(&outstanding, &[], true);
        assert_eq!(warning, Some(CUSTODY_WAIVED));
    }

    #[test]
    fn charges_are_deducted_and_stale_charges_dropped() {
        let outstanding = [item(1, 350_000), item(2, 0)];
        // Item 3 was returned since: its charge no longer applies.
        let charges = [charge(1, 200_000), charge(2, 5_000), charge(3, 99)];
        let (items, kept, deduction, warning) = resolve_custody(&outstanding, &charges, false);
        assert_eq!(deduction, 205_000);
        assert_eq!(kept, vec![charge(1, 200_000), charge(2, 5_000)]);
        assert_eq!(items[1].charge, Some(Money::from_halalas(5_000)));
        assert_eq!(warning, None);
        // A partly charged list still blocks.
        let (_, _, deduction, warning) = resolve_custody(&outstanding, &charges[..1], false);
        assert_eq!((deduction, warning), (200_000, Some(CUSTODY_OUTSTANDING)));
    }

    #[test]
    fn custody_input_is_validated() {
        let ok = SettlementCustodyInput {
            charges: vec![charge(1, 100)],
            override_reason: Some(
                "  Laptop lost in the field, written off by the CFO  ".to_owned(),
            ),
        };
        assert_eq!(
            check_custody_input(&ok).unwrap(),
            Some("Laptop lost in the field, written off by the CFO")
        );
        let empty_reason = SettlementCustodyInput {
            charges: vec![],
            override_reason: Some("   ".to_owned()),
        };
        assert_eq!(check_custody_input(&empty_reason).unwrap(), None);
        let bad = SettlementCustodyInput {
            charges: vec![charge(1, 0), charge(1, 5), charge(2, MAX_CHARGE + 1)],
            override_reason: Some("short".to_owned()),
        };
        let error = check_custody_input(&bad).unwrap_err();
        let found: Vec<_> = error
            .details
            .iter()
            .map(|d| (d.field.as_str(), d.code.as_str()))
            .collect();
        assert_eq!(
            found,
            vec![
                ("charges[0].amount", "OUT_OF_RANGE"),
                ("charges[1].assignment_id", "DUPLICATE"),
                ("charges[2].amount", "OUT_OF_RANGE"),
                ("override_reason", "TOO_SHORT"),
            ]
        );
        let long = SettlementCustodyInput {
            charges: vec![],
            override_reason: Some("x".repeat(MAX_OVERRIDE_REASON + 1)),
        };
        assert!(check_custody_input(&long).is_err());
        let many = SettlementCustodyInput {
            charges: (0..=MAX_CHARGES as u128).map(|n| charge(n, 1)).collect(),
            override_reason: None,
        };
        assert_eq!(
            check_custody_input(&many).unwrap_err().details[0].code,
            "TOO_MANY"
        );
    }

    #[test]
    fn older_calculations_without_custody_still_decode() {
        let old = json!({
            "lines": [], "full_award": 0, "fraction": [1, 1], "leave_wage": 0, "leave_days_x100": 0,
            "loans_in_payroll": 0, "rules_effective_from": "2005-01-01",
            "service": {"years": 1, "months": 0, "days": 0},
        });
        assert_eq!(frozen_custody(old), Some(vec![]));
    }

    /// T-0163 (spec 13 §7): covered + uncovered = the loan deduction, to the halala.
    #[test]
    fn loan_balance_is_split_into_covered_and_uncovered() {
        let split = |loans: i64, net: i64| {
            let (covered, uncovered) =
                loan_cover(Money::from_halalas(loans), Money::from_halalas(net));
            (covered.halalas(), uncovered.halalas())
        };
        // Nothing owed.
        assert_eq!(split(0, 120_000), (0, 0));
        assert_eq!(
            split(0, -50_000),
            (0, 0),
            "custody alone is not a loan balance"
        );
        // Covered in full (net ≥ 0).
        assert_eq!(split(300_000, 0), (300_000, 0));
        assert_eq!(split(300_000, 1), (300_000, 0));
        // Net −1,000.01: that much of the loan is not covered.
        assert_eq!(split(300_000, -100_001), (199_999, 100_001));
        // Net below −loans (custody too): the whole loan is uncovered, never more.
        assert_eq!(split(300_000, -450_000), (0, 300_000));
    }

    #[test]
    fn statuses_round_trip() {
        for s in [
            SettlementStatus::Draft,
            SettlementStatus::PendingApproval,
            SettlementStatus::Confirmed,
            SettlementStatus::Cancelled,
        ] {
            assert_eq!(SettlementStatus::from_db(s.db_value()), Some(s));
        }
        for t in TerminationType::ALL {
            assert_eq!(TerminationType::from_db(t.db_value()), Some(t));
        }
    }
}
