//! The monthly payroll run of one legal entity (card T-0121):
//! DRAFT → CALCULATED (re-calculate as often as needed) → REVIEWED (= sent to the approvals engine,
//! request type `payroll_run`, in the same transaction) → APPROVED (the approver's decision, applied
//! by [`crate::decision`]) → LOCKED (a manual click by someone holding `payroll.run.lock`).
//! A rejected, returned or cancelled approval brings the run back to CALCULATED. The database enforces the
//! state machine and freezes the payslips and entries of a reviewed run (migration 0020 triggers).
//!
//! One-off entries (additions, deductions, overtime minutes, days more or less) belong to the run and
//! change only while it is DRAFT or CALCULATED. Changing one after the calculation raises
//! `needs_recalculation`: the run cannot be sent for approval until it is calculated again (T-0168;
//! second layer: the status trigger of migration 0037). A calculated run whose overtime was priced with
//! another company rule shows it too ([`crate::overtime`], T-0218). Every other input (loans, contracts,
//! leave, punches, penalties, GOSI rates) is checked when the run is sent and when it is locked
//! ([`crate::inputs`], T-0217, T-0219).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use access::Caller;
use approvals::requests::{RequestStatus, SubmitInput};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, FieldError, Money, PageInfo, PageRequest, Timestamp};
use people::pay_changes::PayAmounts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::attendance_month::{self, Basis, Entered, RunMonth};
use crate::calc::{
    self, Calculated, DaysBefore, EarlierPay, EmployeeMonth, LineKind, PaidLeaveDifference,
    PayBefore, PayLine, SalaryChangeInMonth, SickReduction, calculate, deduction_budget,
    manual_deductions, monthly_penalty_cap,
};
use crate::columns::OutsideSum;
use crate::company_names::{self, EntryLegalWarning};
use crate::deduction_limit::{self, Consents, PayslipDeductionLimit, hold_differences};
use crate::entry_files::{ENTRY_OWNER_TYPE, count_files};
use crate::entry_names::{self, EntryItem, KnownName};
use crate::entry_switches::EntrySwitches;
use crate::entry_ways::{EntryPaymentWay, OutsideRunAmount, Ways, sheet_overtime_way};
use crate::gosi::GosiRegime;
use crate::group_rights::{GroupRight, groups_with, on_run};
use crate::payslips::{
    CarriedLine, CarryReason, PayslipFacts, PayslipLoanType, PayslipSource, PayslipSourceKind,
};
use crate::work_days::Employment;
use crate::{
    APPROVAL_TYPE_CODE, Payroll, conflict, ensure_setup, field_error, invalid, query_failed,
};
use discipline::payroll::CapReason;
use loans::loans::LoanKind;
use loans::types::LoanTypeRef;

pub const RUN_CREATED: Action = Action::new("payroll.run.create");
pub const RUN_CALCULATED: Action = Action::new("payroll.run.calculate");
pub const RUN_REVIEWED: Action = Action::new("payroll.run.review");
/// Sending was refused: the pay would be different now (T-0217).
pub const RUN_OUT_OF_DATE: Action = Action::new("payroll.run.out_of_date");
pub const RUN_LOCKED: Action = Action::new("payroll.run.lock");
/// The run went back to CALCULATED: a refused lock (T-0219) or a returned approval (T-0185).
pub const RUN_REOPENED: Action = Action::new("payroll.run.reopen");
/// The `reason` code of a reopening that the return of its approval caused.
pub(crate) const APPROVAL_RETURNED: &str = "APPROVAL_RETURNED";
pub const ENTRY_CREATED: Action = Action::new("payroll.entry.create");
pub const ENTRY_UPDATED: Action = Action::new("payroll.entry.update");
pub const ENTRY_DELETED: Action = Action::new("payroll.entry.delete");

/// Where an entry was added, changed or deleted: `source` in the entry's audit row (T-0244 S3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntrySource {
    /// A cell of the run table.
    TableCell,
    /// The run's list of entries (also a client that names no place).
    EntryList,
    /// One entry for several employees ([`add_entries`]).
    Bulk,
    /// An Excel file ([`crate::entry_import::save`]).
    Excel,
}

/// The place on the screen that a single entry was changed from, as the client names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntryScreen {
    /// A cell of the run table.
    TableCell,
    /// The run's list of entries.
    #[default]
    EntryList,
}

impl From<EntryScreen> for EntrySource {
    fn from(screen: EntryScreen) -> Self {
        match screen {
            EntryScreen::TableCell => EntrySource::TableCell,
            EntryScreen::EntryList => EntrySource::EntryList,
        }
    }
}

const MAX_AMOUNT: i64 = 100_000_000_000;
/// Days of one entry: no month is longer.
const MAX_DAYS: i32 = 31;

macro_rules! run_columns {
    () => {
        "id, legal_entity_id, period_start, period_end, status, skipped_at, skip_reason, approval_request_id, employee_count, \
         gross_total, deduction_total, net_total, employer_contribution_total, warning_count, \
         needs_recalculation, calculated_at, \
         reviewed_at, approved_at, locked_at, created_at, reopen_count, reopened_at, wps_exported_at, is_trial, pay_group_id, \
         day_basis, proration, worked_days, joiner_difference, paid_leave_difference, salary_change_in_month, \
         attendance_source, pay_date, payslips_shared_from, window_from, window_to, attendance_accepted_check"
    };
}

macro_rules! entry_columns {
    () => {
        "id, run_id, employee_id, kind, code, name_ar, name_en, amount, overtime_minutes, days, note, created_at, \
         version, consent_on, payment_way"
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RunStatus {
    Draft,
    Calculated,
    /// Sent for approval (frozen).
    Reviewed,
    Approved,
    Locked,
    /// The month was skipped: no salary run for it (T-0244 S5). Back to DRAFT only while no later run exists.
    Skipped,
}

impl RunStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            RunStatus::Draft => "DRAFT",
            RunStatus::Calculated => "CALCULATED",
            RunStatus::Reviewed => "REVIEWED",
            RunStatus::Approved => "APPROVED",
            RunStatus::Locked => "LOCKED",
            RunStatus::Skipped => "SKIPPED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "DRAFT" => Some(RunStatus::Draft),
            "CALCULATED" => Some(RunStatus::Calculated),
            "REVIEWED" => Some(RunStatus::Reviewed),
            "APPROVED" => Some(RunStatus::Approved),
            "LOCKED" => Some(RunStatus::Locked),
            "SKIPPED" => Some(RunStatus::Skipped),
            _ => None,
        }
    }

    /// Entries and payslips may still change.
    pub const fn is_open(self) -> bool {
        matches!(self, RunStatus::Draft | RunStatus::Calculated)
    }
}

/// How sure it is that a run has to be calculated again (T-0290).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Recalculation {
    /// Something the calculation used is another one now: sending is refused (409 `run` ENTRIES_CHANGED).
    Needed,
    /// Something was decided after the calculation that may have moved the pay of somebody. It can be sent: the pay is checked then,
    /// and 409 `run` INPUTS_CHANGED names whose pay is different. When nobody's is, it goes out as it is.
    Possible,
}

/// A payroll run with its totals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollRun {
    pub id: Uuid,
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub period_start: CivilDate,
    pub period_end: CivilDate,
    /// The days whose absence, lateness, unpaid leave and reduced sick days the run counts (T-0288): its calendar month, or from
    /// one cut-off day of its pay group to the next. The salary is always that of the calendar month. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub attendance_window: crate::windows::AttendanceWindow,
    pub status: RunStatus,
    /// When the month was skipped; null unless SKIPPED (T-0244 S5). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub skipped_at: Option<Timestamp>,
    /// Why the month was skipped; null unless SKIPPED (T-0244 S5). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub skip_reason: Option<String>,
    /// The approvals request of the latest review (`/v1/approvals/requests/{id}`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    pub employee_count: i32,
    pub gross_total: Money,
    pub deduction_total: Money,
    pub net_total: Money,
    /// GOSI employer share (paid by the company on top of gross).
    pub employer_contribution_total: Money,
    /// Payslips with at least one warning.
    pub warning_count: i32,
    /// An entry changed after the calculation, or sending or locking the run was refused because the pay
    /// changed: the totals are out of date and the run cannot be sent for approval until it is
    /// calculated again. False is no promise: the inputs are checked when the run is sent and locked (T-0217). Also true
    /// once something was decided after the calculation that may move the pay of somebody in it: a penalty or an objection, a
    /// leave, a custody charge, a loan, a contract, a new pay item (T-0290). `recalculation` tells the two apart.
    pub needs_recalculation: bool,
    /// Why `needs_recalculation` is true; null while it is false.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub recalculation: Option<Recalculation>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub calculated_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reviewed_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approved_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub locked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    /// How often the run was reopened after its lock (T-0244 S2); 0 = never. Sent back as `expected_reopen_count`.
    /// Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub reopen_count: i32,
    /// The last reopening after a lock; null when it was never reopened (T-0244 S2). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub reopened_at: Option<Timestamp>,
    /// The last export of the bank (WPS) file of this run; null when none. Reopening after it needs
    /// `acknowledge_bank_file` (T-0244 S2). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub wps_exported_at: Option<Timestamp>,
    /// A trial run (T-0244 S9): calculated and exported, never sent, locked or paid, deletable; its payslips are
    /// never the employees'. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub is_trial: bool,
    /// Who was paid and who is still due (T-0150). Sent for a LOCKED run only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment: Option<crate::payments::RunPaymentSummary>,
    /// `YYYY-MM` of the month right before this one when its legal entity skipped it (T-0244 S5): that month's wage
    /// is not added to this run. Sent only then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_month_skipped: Option<String>,
    /// The pay group the run pays (T-0250 S1, `/v1/payroll/pay-groups`); the default group of its legal entity unless
    /// the run was made for another group. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub pay_group_id: Uuid,
    /// The names of that group. Always sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pay_group: Option<crate::pay_groups::RunPayGroup>,
    /// Calculated, and every person of the run is left out (`exclusions`) or it has nobody (T-0250 S1): there is no
    /// payment step; it is sent and locked like any run, so the next month of its group can open. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub nobody_to_pay: bool,
    /// What the wage of a day is divided by and how a month worked in part is paid in this run (T-0251 S1): taken
    /// from the payroll calculation settings (`/v1/payroll/calculation-settings`) when the run was opened. `day_basis` and
    /// `proration` follow a later change until the run is sent (T-0286): a calculated run is marked for a new calculation, which
    /// takes them. Everything else, and a run that was sent or ever locked, is kept. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub day_rules: crate::calc::DayRules,
    /// The pay day of the run's group in this month (T-0280, `/v1/payroll/pay-groups/{id}/settings`): shown, and proposed
    /// as the date of the bank file while it is not over. An open run follows the group, a locked one keeps its date. Null
    /// when the group states no pay day. It changes no amount. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub pay_date: Option<CivilDate>,
    /// The first day the employees see the payslips of this locked run; null = since it was locked, or it is not locked
    /// yet. A group that does not share payslips shows none (T-0280). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false, value_type = Option<CivilDate>))]
    pub payslips_shared_from: Option<NaiveDate>,
    /// The last file of entries that was saved in this run (T-0280 S5): when, by whom and the counts; null when none was. Always
    /// sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub last_entry_file: Option<crate::entry_file_record::RunEntryFile>,
    /// What the group chose when the run was opened; None = the company's setting
    /// ([`crate::attendance_month::source_of_run`]). The answer is `source` of the run's attendance.
    #[serde(skip)]
    pub attendance_source: Option<tenancy::settings::SheetAttendanceSource>,
    /// The mark of the people whose sheets are not confirmed and whom it pays without attendance (T-0288 S2d,
    /// [`crate::unconfirmed`]); None = it waits for the confirmation. The answer is `attendance_accepted` of the run's attendance.
    #[serde(skip)]
    pub unconfirmed_accepted: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollRunPage {
    pub items: Vec<PayrollRun>,
    pub page: PageInfo,
}

/// A new run.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollRunInput {
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct RunFilter {
    pub legal_entity_id: Option<Uuid>,
    pub status: Option<RunStatus>,
    /// The runs of one pay group (T-0250 S1).
    pub pay_group_id: Option<Uuid>,
    /// The runs of the month that starts on this day ([`month_start`], T-0278).
    pub month_start: Option<NaiveDate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntryKind {
    Addition,
    Deduction,
    /// Overtime minutes; the amount is calculated (Art. 107).
    Overtime,
}

impl EntryKind {
    pub const fn db_value(self) -> &'static str {
        match self {
            EntryKind::Addition => "ADDITION",
            EntryKind::Deduction => "DEDUCTION",
            EntryKind::Overtime => "OVERTIME",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "ADDITION" => Some(EntryKind::Addition),
            "DEDUCTION" => Some(EntryKind::Deduction),
            "OVERTIME" => Some(EntryKind::Overtime),
            _ => None,
        }
    }
}

/// A one-off entry of an employee in a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunEntry {
    pub id: Uuid,
    pub run_id: Uuid,
    pub employee_id: Uuid,
    pub kind: EntryKind,
    pub code: String,
    /// The free name as saved with this entry. Not sent for a listed type or OVERTIME.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_ar: Option<String>,
    /// The English name. Not sent when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_en: Option<String>,
    /// ADDITION / DEDUCTION: the amount (halalas). Null for OVERTIME and for an entry in `days`: the
    /// calculation sets it, see the payslip line.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    /// OVERTIME: the minutes; otherwise null.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub overtime_minutes: Option<i32>,
    /// ADDITION / DEDUCTION in work days (T-0198d); `code` is then WORK_DAYS_ADDED or
    /// WORK_DAYS_DEDUCTED. Not sent for any other entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub days: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    /// Files of this entry that can be opened or are still being checked (`/v1/files`, owner type
    /// `payroll_run_entry`).
    pub file_count: i64,
    /// Files of this entry that nobody can open: refused as harmful, or the check could not be done
    /// (T-0222). They are not in `file_count`; the list of the files says which is which.
    #[serde(default)]
    pub unusable_file_count: i64,
    pub created_at: Timestamp,
    /// Grows by one on every change; sent back as `expected_version`.
    #[serde(default)]
    pub version: i32,
    /// PRIOR_OVERPAYMENT: the date of the employee's written consent to this amount (T-0229). Not sent without one;
    /// the run then cannot be sent for approval.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent_on: Option<CivilDate>,
    /// OUTSIDE_RUN: recorded here and paid by hand (T-0280); in no payslip amount, total or bank file. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub payment_way: EntryPaymentWay,
    /// A deduction that the system may also take by itself: the code of that line, ABSENCE, GOSI_EMPLOYEE or DISCIPLINARY_DEDUCTION
    /// (T-0280). A warning: when it does, both are taken, each on its own line. ADD_READY_BUSINESS_TRIP on an addition of that code:
    /// an approved trip of his is not paid yet and comes into a run by itself; ADD_READY_FLIGHT_TICKET the same of an approved ticket
    /// request. Not sent for any other entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub also_taken_by_system: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunEntryList {
    /// Oldest first.
    pub items: Vec<RunEntry>,
    /// What to check for the lawfulness of deductions (T-0170): at most one per entry. They refuse nothing and
    /// change no amount. Only in the list of an open run; otherwise empty. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub legal_warnings: Vec<EntryLegalWarning>,
}

impl RunEntryList {
    fn of(items: Vec<RunEntry>) -> Self {
        RunEntryList {
            items,
            legal_warnings: Vec::new(),
        }
    }
}

/// A new one-off entry.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RunEntryInput {
    /// An employee paid by this run (the run's legal entity, employed in its month).
    pub employee_id: Uuid,
    pub kind: EntryKind,
    /// A listed type (e.g. BONUS, TRAFFIC_FINE) or the code of a remembered name (see
    /// `/v1/payroll/entry-names`; unknown: `code` NOT_FOUND, no longer used: NAME_STOPPED). Not together with `name_ar`. Without
    /// both the entry is the "other" type of its kind, which needs a note. A code that the calculation
    /// writes itself (ABSENCE, LATE, …) is refused: `code` RESERVED_CODE. Ignored for OVERTIME.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Z][A-Z0-9_]{0,30}$"))]
    pub code: Option<String>,
    /// A free name in any language instead of `code`: 1–60 characters with a letter or a digit. It is
    /// printed in the run, the payslip and the reports, and the company remembers it: a spelling variant
    /// (spaces, letter forms, diacritics, upper or lower case) finds the same name, and the name of a
    /// listed type finds that type. Refused with RESERVED_NAME: the name of a line that the calculation
    /// writes itself (lateness, loan, sick leave, …; absence and social insurance are allowed for a DEDUCTION, see
    /// `also_taken_by_system`); with NAME_STOPPED: a name the company stopped using. Not for OVERTIME.
    pub name_ar: Option<String>,
    /// The English name that goes with `name_ar`, same limits. Optional: without it the Arabic name is
    /// shown everywhere. A name remembered with an English name keeps that one.
    pub name_en: Option<String>,
    /// ADDITION / DEDUCTION: halalas, > 0. Not together with `days`.
    pub amount: Option<Money>,
    /// OVERTIME: 1–20000 minutes.
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 20000))]
    pub overtime_minutes: Option<i32>,
    /// Work days to add (ADDITION) or to take off (DEDUCTION) instead of an amount (T-0198d): whole
    /// days, 1–31. Each calculation turns them into money at the daily wage ([`DayRules`]). Without
    /// `amount`, `code` and names; the note is required. Not for OVERTIME.
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 31))]
    pub days: Option<i32>,
    /// For HR only, up to 500 characters: never on a payslip. Required for OTHER_ADDITION,
    /// OTHER_DEDUCTION and an entry in `days` (`note` REQUIRED).
    pub note: Option<String>,
    /// A UUID that the client makes once per opened form and sends again with every retry: the entry is
    /// stored once, and a repeat answers with the entry that is already there (also when the run has
    /// closed since). The key with other content, for another run or of an entry that was deleted since:
    /// 409 `idempotency_key` KEY_REUSED. Optional; without it every request is a new entry.
    pub idempotency_key: Option<Uuid>,
    /// Only with the listed type PRIOR_OVERPAYMENT (else NOT_ALLOWED): the date on the paper in which the employee
    /// agreed to give this amount back, not in the future (IN_THE_FUTURE). The entry is saved without it, but the
    /// run cannot be sent for approval until it is recorded (T-0229).
    pub consent_on: Option<CivilDate>,
    /// An ADDITION with an amount, or OVERTIME: in the run or outside it (T-0280), one of the ways the item has in the run's pay group (else
    /// 409 `payment_way` PAYMENT_WAY_NOT_ALLOWED). Without it the entry takes the default of the item. OUTSIDE_RUN for anything
    /// else: NOT_ALLOWED.
    pub payment_way: Option<EntryPaymentWay>,
    /// Why it is added, 3–300 characters after trimming (else 400 `reason` LENGTH). For HR only: kept in the audit row and shown
    /// in the history of the entry (T-0278). Optional here; the page asks for it.
    pub reason: Option<String>,
}

// --- create / read ------------------------------------------------------------------------------

/// Needs `payroll.run.manage`. 400 unknown legal entity or bad month; 409 when the entity already
/// has a run for that month, and 409 `month` PREVIOUS_UNCLOSED while an earlier month of the entity is
/// neither LOCKED nor SKIPPED (T-0244 S5, [`crate::month_order`]). Audited.
pub async fn create(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &PayrollRunInput,
) -> Result<PayrollRun, AppError> {
    let target = crate::pay_groups::RunTarget::Entity(input.legal_entity_id);
    create_for(module, caller, meta, target, &input.month).await
}

/// [`create`] for the default group of a legal entity or for a chosen pay group (T-0250 S1): the month order holds
/// per group, DUPLICATE = the group has a run of that month; 409 `month` MEMBER_MONTH_UNRUN while somebody is placed in
/// the group from an earlier month it has no live run for (u866-14, [`crate::pay_groups::refuse_after_unrun_month`]).
pub(crate) async fn create_for(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    target: crate::pay_groups::RunTarget,
    month: &str,
) -> Result<PayrollRun, AppError> {
    let (from, to) =
        attendance::report::parse_month(month).ok_or_else(|| invalid("month", "INVALID_FORMAT"))?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::pay_groups::may_open_run(&mut tx, caller, target).await?;
    let (legal_entity_id, group) = crate::pay_groups::resolve(&mut tx, target).await?;
    ensure_setup(&mut tx).await?;
    // Before the insert (s852-2): a placement in a pay group ([`crate::pay_groups::place`]) holds the same lock, so it
    // never misses a run that is being made.
    crate::month_order::hold_month_order(&mut tx, legal_entity_id).await?;
    // q852-5: the group may have been turned off since [`crate::pay_groups::resolve`] read it; decided under the lock.
    crate::pay_groups::refuse_turned_off(&mut tx, group).await?;
    let by = caller.principal.membership_id;
    let id = insert_run(&mut tx, legal_entity_id, group, (from, to), Some(by)).await?;
    let Some(id) = id else {
        return Err(conflict(
            "This legal entity already has a payroll run for that month.",
            "month",
            "DUPLICATE",
        ));
    };
    // After the insert, so a duplicate month answers DUPLICATE; the transaction rolls back on a refusal.
    crate::month_order::refuse_unclosed(&mut tx, legal_entity_id, group, from).await?;
    // u866-14: never past a month somebody is placed in the group for and the group has not run.
    crate::pay_groups::refuse_after_unrun_month(&mut tx, group, from).await?;
    crate::windows::store(&mut tx, id, group, from, false).await?;
    let mut after = json!({ "legal_entity_id": legal_entity_id, "month": month });
    if matches!(target, crate::pay_groups::RunTarget::Group(_)) {
        after["pay_group_id"] = json!(group);
    }
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RUN_CREATED,
            entity_type: "payroll_run",
            entity_id: Some(id),
            before: None,
            after: Some(after),
        },
    )
    .await?;
    let created = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(created)
}

/// A DRAFT run of a pay group; None when the group already has one for that month.
pub(crate) async fn insert_run(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
    pay_group_id: Uuid,
    (from, to): (NaiveDate, NaiveDate),
    created_by: Option<Uuid>,
) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id, \
         pay_group_id) VALUES ($1, $2, $3, $4, $5, $6) \
         ON CONFLICT (tenant_id, legal_entity_id, pay_group_id, period_start) DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity_id)
    .bind(from)
    .bind(to)
    .bind(created_by)
    .bind(pay_group_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("insert payroll run"))
}

/// The run of the default pay group of a legal entity for the month starting `month_start` (T-0202, T-0250 S1).
pub(crate) async fn run_of_month(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
    month_start: NaiveDate,
) -> Result<Option<PayrollRun>, AppError> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT r.id FROM payroll_runs r JOIN payroll_pay_groups g ON g.tenant_id = r.tenant_id \
           AND g.id = r.pay_group_id AND g.is_default \
         WHERE r.tenant_id = $1 AND r.legal_entity_id = $2 AND r.period_start = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity_id)
    .bind(month_start)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the run of a month"))?;
    match id {
        Some(id) => load(tx, id).await,
        None => Ok(None),
    }
}

/// The first day of `month` (`YYYY-MM`); 400 `month` INVALID_FORMAT.
pub fn month_start(month: &str) -> Result<NaiveDate, AppError> {
    attendance::report::parse_month(month)
        .map(|(from, _)| from)
        .ok_or_else(|| invalid("month", "INVALID_FORMAT"))
}

/// The runs of the month starting `month_start`, of every pay group (or of those of one legal entity): at most one
/// for each group, live or trial. As the list shows them, each with the number of people its calculation left out; the row
/// and that number are read in one statement, so they are of one calculation ([`crate::one_calculation`]).
pub(crate) async fn runs_in_month(
    tx: &mut TenantTx,
    legal_entity_id: Option<Uuid>,
    month_start: NaiveDate,
) -> Result<Vec<(PayrollRun, i64)>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        run_columns!(),
        ", (SELECT count(*) FROM payroll_run_exclusions x WHERE x.tenant_id = payroll_runs.tenant_id \
              AND x.run_id = payroll_runs.id) AS left_out \
          FROM payroll_runs WHERE tenant_id = $1 AND ($2::uuid IS NULL OR legal_entity_id = $2) \
           AND period_start = $3"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity_id)
    .bind(month_start)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list the runs of a month"))?;
    let mut runs = rows
        .iter()
        .map(to_run)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode payroll run"))?;
    let left_out = rows
        .iter()
        .map(|row| row.try_get("left_out"))
        .collect::<Result<Vec<i64>, _>>()
        .map_err(query_failed("decode the people left out"))?;
    complete(tx, &mut runs).await?;
    Ok(runs.into_iter().zip(left_out).collect())
}

/// What a run shows beside its own row. A fixed number of queries for any number of runs of one month.
async fn complete(tx: &mut TenantTx, runs: &mut [PayrollRun]) -> Result<(), AppError> {
    flag_outdated(tx, runs).await?;
    crate::payments::fill_summaries(tx, runs).await?;
    crate::skip_items::fill_previous_skipped(tx, runs).await?;
    crate::entry_file_record::fill(tx, runs).await?;
    crate::pay_groups::fill(tx, runs).await
}

/// Needs `payroll.run.read`. Newest month first.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    filter: RunFilter,
    page: &PageRequest,
) -> Result<PayrollRunPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let groups = groups_with(&mut tx, caller, GroupRight::View).await?;
    let (after_start, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        "SELECT ",
        run_columns!(),
        " FROM payroll_runs WHERE tenant_id = $1 \
           AND ($2::uuid IS NULL OR legal_entity_id = $2) AND ($3::text IS NULL OR status = $3) \
           AND ($4::date IS NULL OR (period_start, id) < ($4, $5)) \
           AND ($7::uuid IS NULL OR pay_group_id = $7) AND ($8::date IS NULL OR period_start = $8) \
           AND ($9::uuid[] IS NULL OR pay_group_id = ANY($9)) \
         ORDER BY period_start DESC, id DESC LIMIT $6"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.legal_entity_id)
    .bind(filter.status.map(RunStatus::db_value))
    .bind(after_start)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .bind(filter.pay_group_id)
    .bind(filter.month_start)
    .bind(groups)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list payroll runs"))?;
    let mut items = rows
        .iter()
        .map(to_run)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode payroll run"))?;
    complete(&mut tx, &mut items).await?;
    tx.commit().await?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => PageInfo::more(format!("{}_{}", last.period_start, last.id.simple()))
                .map_err(|_| AppError::internal())?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(PayrollRunPage { items, page })
}

fn decode_cursor(cursor: &str) -> Result<(NaiveDate, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (date, id) = cursor.split_once('_').ok_or_else(bad)?;
    let date: CivilDate = date.parse().map_err(|_| bad())?;
    Ok((date.as_naive(), Uuid::try_parse(id).map_err(|_| bad())?))
}

/// Needs `payroll.run.read`. 404 for an unknown run.
pub async fn get(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<PayrollRun, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    tx.commit().await?;
    Ok(run)
}

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<PayrollRun>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        run_columns!(),
        " FROM payroll_runs WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find payroll run"))?;
    let mut run = row
        .as_ref()
        .map(to_run)
        .transpose()
        .map_err(query_failed("decode payroll run"))?;
    complete(tx, run.as_mut_slice()).await?;
    Ok(run)
}

/// A calculated run asks for a new calculation when it priced its overtime with another rule than the
/// company has now (T-0218), when it was sent while one of its names was joined into another and is open
/// again (T-0170), when its attendance sheet or the source of attendance changed (T-0149), or when the release before T-0229 calculated it. Runs already
/// sent or approved are checked at the lock ([`crate::inputs`]); locked runs keep their figures.
async fn flag_outdated(tx: &mut TenantTx, runs: &mut [PayrollRun]) -> Result<(), AppError> {
    let calculated: Vec<Uuid> = runs
        .iter()
        .filter(|run| run.status == RunStatus::Calculated && !run.needs_recalculation)
        .map(|run| run.id)
        .collect();
    let needed = other_rules(tx, &calculated).await?;
    let possible = crate::changed_since::outdated(tx, &calculated).await?;
    for run in runs {
        run.recalculation = if run.needs_recalculation || needed.contains(&run.id) {
            Some(Recalculation::Needed)
        } else if possible.contains(&run.id) {
            Some(Recalculation::Possible)
        } else {
            None
        };
        run.needs_recalculation = run.recalculation.is_some();
    }
    Ok(())
}

/// The runs among `calculated` that [`flag_outdated`] is about, of both kinds.
pub(crate) async fn outdated(
    tx: &mut TenantTx,
    calculated: &[Uuid],
) -> Result<HashSet<Uuid>, AppError> {
    let mut found = other_rules(tx, calculated).await?;
    found.extend(crate::changed_since::outdated(tx, calculated).await?);
    Ok(found)
}

/// The runs among `calculated` whose rules are no longer those of the company.
async fn other_rules(tx: &mut TenantTx, calculated: &[Uuid]) -> Result<HashSet<Uuid>, AppError> {
    let mut found = crate::overtime::outdated(tx, calculated).await?;
    found.extend(attendance_month::outdated(tx, calculated).await?);
    found.extend(crate::name_join::runs_with_joined(tx, calculated).await?);
    found.extend(deduction_limit::outdated(tx, calculated).await?);
    Ok(found)
}

/// The run's status, row-locked for the rest of the transaction (404 unknown).
pub(crate) async fn lock_status(tx: &mut TenantTx, id: Uuid) -> Result<PayrollRun, AppError> {
    sqlx::query("SELECT id FROM payroll_runs WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock payroll run"))?;
    load(tx, id).await?.ok_or_else(AppError::not_found)
}

/// T-0168: an entry of a calculated run changed, so its payslips no longer match its entries. Called
/// under the run's row lock ([`lock_status`]), in the transaction that changes the entry: whoever
/// waits for that lock (review, lock, calculate) then reads the flag together with the change.
pub(crate) async fn mark_stale(tx: &mut TenantTx, run: &PayrollRun) -> Result<(), AppError> {
    if run.status != RunStatus::Calculated {
        return Ok(());
    }
    sqlx::query(
        "UPDATE payroll_runs SET needs_recalculation = true WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("mark run for recalculation"))?;
    Ok(())
}

fn entries_changed() -> AppError {
    conflict(
        "The payroll run's entries changed after it was calculated; calculate it again first.",
        "run",
        "ENTRIES_CHANGED",
    )
}

/// 409 `run: INPUTS_CHANGED` with the employees and reasons of [`crate::inputs`] (T-0217, T-0219).
fn inputs_changed(message: &str, employees: Vec<kernel::FieldError>) -> AppError {
    let mut error = conflict(message, "run", "INPUTS_CHANGED");
    error.details.extend(employees);
    error
}

/// How often sending and locking start again because something changed while they worked (T-0223).
const CHECK_ATTEMPTS: u8 = 3;

/// 409 `run: PAYROLL_BUSY`: the data the pay depends on did not stand still.
fn inputs_moving() -> AppError {
    conflict(
        "The pay data of this company is being changed right now. Nothing was done; try again in a moment.",
        "run",
        loans::PAYROLL_BUSY,
    )
}

pub(crate) fn not_open() -> AppError {
    conflict(
        "The payroll run is no longer open for changes.",
        "status",
        "RUN_NOT_OPEN",
    )
}

fn to_run(row: &sqlx::postgres::PgRow) -> Result<PayrollRun, sqlx::Error> {
    let status: String = row.try_get("status")?;
    let day_basis: String = row.try_get("day_basis")?;
    let proration: String = row.try_get("proration")?;
    let joiner_difference: String = row.try_get("joiner_difference")?;
    let paid_leave_difference: String = row.try_get("paid_leave_difference")?;
    let salary_change_in_month: String = row.try_get("salary_change_in_month")?;
    let attendance_source: Option<String> = row.try_get("attendance_source")?;
    let pay_date: Option<NaiveDate> = row.try_get("pay_date")?;
    let start: NaiveDate = row.try_get("period_start")?;
    let end: NaiveDate = row.try_get("period_end")?;
    let window_from: Option<NaiveDate> = row.try_get("window_from")?;
    let window_to: Option<NaiveDate> = row.try_get("window_to")?;
    let at = |column: &str| -> Result<Option<Timestamp>, sqlx::Error> {
        let value: Option<DateTime<Utc>> = row.try_get(column)?;
        Ok(value.map(Timestamp::from_datetime))
    };
    let created: DateTime<Utc> = row.try_get("created_at")?;
    let money = |column: &str| -> Result<Money, sqlx::Error> {
        Ok(Money::from_halalas(row.try_get(column)?))
    };
    Ok(PayrollRun {
        id: row.try_get("id")?,
        legal_entity_id: row.try_get("legal_entity_id")?,
        month: format!("{:04}-{:02}", start.year(), start.month()),
        period_start: CivilDate::from_naive(start),
        period_end: CivilDate::from_naive(end),
        attendance_window: crate::windows::AttendanceWindow::of(
            window_from.zip(window_to).unwrap_or((start, end)),
        ),
        status: RunStatus::from_db(&status)
            .ok_or_else(|| sqlx::Error::Decode("unknown run status".into()))?,
        skipped_at: at("skipped_at")?,
        skip_reason: row.try_get("skip_reason")?,
        approval_request_id: row.try_get("approval_request_id")?,
        employee_count: row.try_get("employee_count")?,
        gross_total: money("gross_total")?,
        deduction_total: money("deduction_total")?,
        net_total: money("net_total")?,
        employer_contribution_total: money("employer_contribution_total")?,
        warning_count: row.try_get("warning_count")?,
        needs_recalculation: row.try_get("needs_recalculation")?,
        // Filled by [`flag_outdated`].
        recalculation: None,
        calculated_at: at("calculated_at")?,
        reviewed_at: at("reviewed_at")?,
        approved_at: at("approved_at")?,
        locked_at: at("locked_at")?,
        created_at: Timestamp::from_datetime(created),
        reopen_count: row.try_get("reopen_count")?,
        reopened_at: at("reopened_at")?,
        wps_exported_at: at("wps_exported_at")?,
        is_trial: row.try_get("is_trial")?,
        payment: None,
        previous_month_skipped: None,
        pay_group_id: row.try_get("pay_group_id")?,
        pay_group: None,
        nobody_to_pay: false,
        day_rules: crate::calc::DayRules {
            day_basis: crate::calc::DayBasis::from_db(&day_basis)
                .ok_or_else(|| sqlx::Error::Decode("unknown day basis".into()))?,
            proration: crate::calc::Proration::from_db(&proration)
                .ok_or_else(|| sqlx::Error::Decode("unknown proration".into()))?,
            joiner_difference: crate::calc::JoinerDifference::from_db(&joiner_difference)
                .ok_or_else(|| sqlx::Error::Decode("unknown joiner difference".into()))?,
            paid_leave_difference: crate::calc::PaidLeaveDifference::from_db(
                &paid_leave_difference,
            )
            .ok_or_else(|| sqlx::Error::Decode("unknown paid leave difference".into()))?,
            salary_change_in_month: crate::calc::SalaryChangeInMonth::from_db(
                &salary_change_in_month,
            )
            .ok_or_else(|| sqlx::Error::Decode("unknown salary change in a month".into()))?,
            worked_days: crate::calc::WorkedDays::from_db(row.try_get("worked_days")?),
        },
        pay_date: pay_date.map(CivilDate::from_naive),
        payslips_shared_from: row.try_get("payslips_shared_from")?,
        last_entry_file: None,
        attendance_source: crate::pay_group_settings::source_from(attendance_source.as_deref())?,
        unconfirmed_accepted: row.try_get("attendance_accepted_check")?,
    })
}

// --- entries ------------------------------------------------------------------------------------

/// [`add_entry_from`] the run's list of entries.
pub async fn add_entry(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &RunEntryInput,
) -> Result<RunEntry, AppError> {
    add_entry_from(module, caller, meta, run_id, input, EntrySource::EntryList).await
}

/// Needs `payroll.run.edit_amounts`. 404 unknown run; 409 RUN_NOT_OPEN; 400 for an employee the run
/// does not pay. A typed name is remembered in the same transaction. Audited (the code and `source`; no
/// name and no note text in the audit row). With an `idempotency_key` a repeat returns the stored entry
/// and changes nothing (q406-1); two repeats at once wait for each other on the run's row lock.
pub async fn add_entry_from(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &RunEntryInput,
    source: EntrySource,
) -> Result<RunEntry, AppError> {
    check_consent_date(input.consent_on, module.today())?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::EditAmounts, run_id).await?;
    let item = check_entry(&mut tx, input).await?;
    let run = lock_status(&mut tx, run_id).await?;
    if let Some(key) = input.idempotency_key {
        if let Some(mut stored) = entry_with_key(&mut tx, key).await? {
            count_files(&mut tx, std::slice::from_mut(&mut stored)).await?;
            return if is_same(&stored, run_id, input, &item) {
                Ok(stored)
            } else {
                Err(key_reused())
            };
        }
        if is_deleted_key(&mut tx, key).await? {
            return Err(key_reused());
        }
    }
    if !run.status.is_open() {
        return Err(not_open());
    }
    let paid = crate::pay_groups::crew(&mut tx, &run, Some(input.employee_id)).await?;
    if paid.is_empty() {
        return Err(invalid("employee_id", "NOT_IN_RUN"));
    }
    let switches = EntrySwitches::read(&mut tx, Some(run.pay_group_id)).await?;
    let item = stored_item(&mut tx, caller, input.kind, item, &switches).await?;
    // Under the run's row lock, which a change of the setting takes too.
    let ways = Ways::read(&mut tx, Some(run.pay_group_id)).await?;
    let way = ways.choose(input.kind, &item.0, input.payment_way)?;
    let item = (&item, way);
    let created = insert_entry(&mut tx, caller, meta, run_id, input, item, source).await?;
    mark_stale(&mut tx, &run).await?;
    tx.commit().await?;
    Ok(created)
}

/// The same entry for several employees of the run.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RunEntriesInput {
    /// 1–500 employees paid by this run; a repeated one counts once. 400 `employee_ids` REQUIRED (an
    /// empty list) or TOO_MANY; `employee_ids[n]` NOT_IN_RUN for every person the run does not pay.
    pub employee_ids: Vec<Uuid>,
    pub kind: EntryKind,
    /// As in RunEntryInput.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Z][A-Z0-9_]{0,30}$"))]
    pub code: Option<String>,
    /// As in RunEntryInput.
    pub name_ar: Option<String>,
    /// As in RunEntryInput.
    pub name_en: Option<String>,
    /// ADDITION / DEDUCTION: halalas for each employee, > 0. Not together with `days`.
    pub amount: Option<Money>,
    /// OVERTIME: 1–20000 minutes for each employee.
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 20000))]
    pub overtime_minutes: Option<i32>,
    /// ADDITION / DEDUCTION: work days for each employee instead of an amount, as in RunEntryInput.
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 31))]
    pub days: Option<i32>,
    /// As in RunEntryInput; stored with each entry.
    pub note: Option<String>,
    /// One UUID per opened form for the whole call, sent again with every retry: the entries are stored
    /// once, and a repeat answers with them (also when the run has closed since). The key with other
    /// content or other employees, for another run, or when one of the entries was deleted since: 409
    /// `idempotency_key` KEY_REUSED.
    pub idempotency_key: Option<Uuid>,
    /// As in RunEntryInput, for every entry.
    pub payment_way: Option<EntryPaymentWay>,
    /// As in RunEntryInput; kept with each entry.
    pub reason: Option<String>,
}

/// Employees one call of [`add_entries`] takes.
pub const MAX_BULK_EMPLOYEES: usize = 500;

/// The entry keys of one call with `key`: the key itself for the first employee (the smallest id), so a
/// reuse for other people always meets it, and one derived from both ids for each other.
fn bulk_keys(key: Uuid, employees: &BTreeSet<Uuid>) -> Vec<Uuid> {
    employees
        .iter()
        .enumerate()
        .map(|(index, employee)| match index {
            0 => key,
            _ => Uuid::from_u128(key.as_u128() ^ employee.as_u128()),
        })
        .collect()
}

/// How many entries of the run one call with `key` stored: a repeat for fewer people is not the same.
async fn stored_with_bulk_key(
    tx: &mut TenantTx,
    run_id: Uuid,
    key: Uuid,
) -> Result<usize, AppError> {
    let stored: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT employee_id, idempotency_key FROM payroll_run_entries \
         WHERE tenant_id = $1 AND run_id = $2 AND idempotency_key IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list payroll entry keys"))?;
    Ok(stored
        .iter()
        .filter(|(employee, stored)| {
            *stored == key || stored.as_u128() == key.as_u128() ^ employee.as_u128()
        })
        .count())
}

/// Needs `payroll.run.edit_amounts`. [`add_entry`] for several employees in one transaction: every entry
/// or none (T-0198). The refusals of a single entry, and see [`RunEntriesInput`]. Each entry is audited
/// with `source` BULK.
pub async fn add_entries(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &RunEntriesInput,
) -> Result<RunEntryList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::EditAmounts, run_id).await?;
    if input.employee_ids.is_empty() {
        return Err(invalid("employee_ids", "REQUIRED"));
    }
    if input.employee_ids.len() > MAX_BULK_EMPLOYEES {
        return Err(invalid("employee_ids", "TOO_MANY"));
    }
    let employees: BTreeSet<Uuid> = input.employee_ids.iter().copied().collect();
    let keys = input.idempotency_key.map(|key| bulk_keys(key, &employees));
    let wanted: Vec<RunEntryInput> = employees
        .iter()
        .enumerate()
        .map(|(index, employee)| RunEntryInput {
            employee_id: *employee,
            kind: input.kind,
            code: input.code.clone(),
            name_ar: input.name_ar.clone(),
            name_en: input.name_en.clone(),
            amount: input.amount,
            overtime_minutes: input.overtime_minutes,
            days: input.days,
            note: input.note.clone(),
            idempotency_key: keys.as_ref().map(|keys| keys[index]),
            // Each person's own paper: recorded entry by entry.
            consent_on: None,
            payment_way: input.payment_way,
            reason: input.reason.clone(),
        })
        .collect();
    let item = check_entry(&mut tx, &wanted[0]).await?;
    let run = lock_status(&mut tx, run_id).await?;
    if let Some(keys) = &keys {
        let mut stored = Vec::with_capacity(keys.len());
        let mut used = false;
        for (key, one) in keys.iter().zip(&wanted) {
            match entry_with_key(&mut tx, *key).await? {
                Some(entry) if is_same(&entry, run_id, one, &item) => stored.push(entry),
                Some(_) => used = true,
                None => used |= is_deleted_key(&mut tx, *key).await?,
            }
        }
        if !used
            && stored.len() == wanted.len()
            && stored_with_bulk_key(&mut tx, run_id, keys[0]).await? == stored.len()
        {
            count_files(&mut tx, &mut stored).await?;
            return Ok(RunEntryList::of(stored));
        }
        if used || !stored.is_empty() {
            return Err(key_reused());
        }
    }
    if !run.status.is_open() {
        return Err(not_open());
    }
    let paid: BTreeSet<Uuid> = crate::pay_groups::crew(&mut tx, &run, None)
        .await?
        .iter()
        .map(|employee| employee.id)
        .collect();
    let refused: Vec<_> = input
        .employee_ids
        .iter()
        .enumerate()
        .filter(|(_, id)| !paid.contains(*id))
        .map(|(index, _)| field_error(format!("employee_ids[{index}]"), "NOT_IN_RUN"))
        .collect();
    if !refused.is_empty() {
        return Err(AppError::validation(refused));
    }
    let switches = EntrySwitches::read(&mut tx, Some(run.pay_group_id)).await?;
    let item = stored_item(&mut tx, caller, input.kind, item, &switches).await?;
    let ways = Ways::read(&mut tx, Some(run.pay_group_id)).await?;
    let way = ways.choose(input.kind, &item.0, input.payment_way)?;
    let item = (&item, way);
    let mut items = Vec::with_capacity(wanted.len());
    for one in &wanted {
        items
            .push(insert_entry(&mut tx, caller, meta, run_id, one, item, EntrySource::Bulk).await?);
    }
    mark_stale(&mut tx, &run).await?;
    tx.commit().await?;
    Ok(RunEntryList::of(items))
}

/// Characters of a reason, after trimming.
const REASON: std::ops::RangeInclusive<usize> = 3..=300;

/// The reason as it is kept: trimmed. `None` when none was sent.
fn reason_of(reason: Option<&str>) -> Result<Option<&str>, FieldError> {
    let Some(reason) = reason.map(str::trim) else {
        return Ok(None);
    };
    if !REASON.contains(&reason.chars().count()) {
        return Err(field_error("reason", "LENGTH"));
    }
    // PostgreSQL stores no NUL character.
    if reason.contains('\0') {
        return Err(field_error("reason", "INVALID_VALUE"));
    }
    Ok(Some(reason))
}

/// The note as it is stored: trimmed, `None` when nothing is left.
fn note_of(input: &RunEntryInput) -> Option<&str> {
    input
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
}

/// `stored` has the content of `input` (a repeat of the same save).
fn is_same(stored: &RunEntry, run_id: Uuid, input: &RunEntryInput, item: &EntryItem) -> bool {
    stored.run_id == run_id
        && stored.employee_id == input.employee_id
        && stored.kind == input.kind
        && stored.amount == input.amount
        && stored.overtime_minutes == input.overtime_minutes
        && stored.days == input.days
        && stored.note.as_deref() == note_of(input)
        && stored.consent_on == input.consent_on
        && input
            .payment_way
            .is_none_or(|way| way == stored.payment_way)
        && is_item(stored, item)
}

/// (code, name, English name) an entry is stored with. A typed name is remembered.
pub(crate) type StoredItem = (String, Option<String>, Option<String>);

pub(crate) async fn stored_item(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    kind: EntryKind,
    item: EntryItem,
    switches: &EntrySwitches,
) -> Result<StoredItem, AppError> {
    Ok(match item {
        EntryItem::Name { name_ar, name_en } => {
            let (code, name_ar, name_en) = entry_names::remember(
                tx,
                kind,
                &name_ar,
                name_en.as_deref(),
                caller.principal.membership_id,
                switches,
            )
            .await?;
            (code, Some(name_ar), name_en)
        }
        EntryItem::Code(code) if entry_names::is_remembered(&code) => {
            let (code, name_ar, name_en) = entry_names::find(tx, kind, &code, switches)
                .await?
                .ok_or_else(|| invalid("code", "NOT_FOUND"))?;
            (code, Some(name_ar), name_en)
        }
        EntryItem::Code(code) => {
            entry_names::refuse_stopped_type(tx, kind, &code, switches).await?;
            (code, None, None)
        }
    })
}

/// Stores one checked entry of an open run and audits it. The caller holds the run's row lock.
pub(crate) async fn insert_entry(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &RunEntryInput,
    ((code, name_ar, name_en), way): (&StoredItem, EntryPaymentWay),
    source: EntrySource,
) -> Result<RunEntry, AppError> {
    crate::trial::refuse_entries(tx, run_id).await?;
    let amount = input.amount.map(Money::halalas);
    let row = sqlx::query(concat!(
        "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, amount, overtime_minutes, \
         note, created_by_membership_id, name_ar, name_en, idempotency_key, days, consent_on, \
         payment_way) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) RETURNING ",
        entry_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(input.employee_id)
    .bind(input.kind.db_value())
    .bind(code)
    .bind(amount)
    .bind(input.overtime_minutes)
    .bind(note_of(input))
    .bind(caller.principal.membership_id)
    .bind(name_ar)
    .bind(name_en)
    .bind(input.idempotency_key)
    .bind(input.days)
    .bind(input.consent_on.map(|day| day.as_naive()))
    .bind(way.as_db())
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        // The key went to another run at the same moment (the same run waits on the run's lock).
        if error.as_database_error().and_then(|e| e.constraint())
            == Some("payroll_run_entries_idempotency_key")
        {
            key_reused()
        } else {
            query_failed("insert payroll entry")(error)
        }
    })?;
    let mut created = to_entry(&row).map_err(query_failed("decode payroll entry"))?;
    crate::trip_pay::warn_by_hand(tx, std::slice::from_mut(&mut created)).await?;
    let mut after = json!({
        "run_id": run_id, "employee_id": input.employee_id, "kind": input.kind, "code": code,
        "amount": amount, "overtime_minutes": input.overtime_minutes, "days": input.days,
        "consent_on": input.consent_on, "payment_way": way, "source": source,
    });
    if let Some(reason) = reason_of(input.reason.as_deref()).map_err(one_problem)? {
        after["reason"] = json!(reason);
    }
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ENTRY_CREATED,
            entity_type: "payroll_run_entry",
            entity_id: Some(created.id),
            before: None,
            after: Some(after),
        },
    )
    .await?;
    Ok(created)
}

/// The entry of this company that was saved with this key.
async fn entry_with_key(tx: &mut TenantTx, key: Uuid) -> Result<Option<RunEntry>, AppError> {
    sqlx::query(concat!(
        "SELECT ",
        entry_columns!(),
        " FROM payroll_run_entries WHERE tenant_id = $1 AND idempotency_key = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(key)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find payroll entry by key"))?
    .as_ref()
    .map(to_entry)
    .transpose()
    .map_err(query_failed("decode payroll entry"))
}

/// An entry of this company was saved with this key and deleted since (q412-1).
async fn is_deleted_key(tx: &mut TenantTx, key: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_runs WHERE tenant_id = $1 AND $2 = ANY(deleted_entry_keys))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(key)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find deleted entry key"))
}

/// `stored` is called what was sent. A typed name is compared as the company's names are; its English
/// name is not part of the entry's content (a remembered one wins).
fn is_item(stored: &RunEntry, item: &EntryItem) -> bool {
    match item {
        EntryItem::Code(code) => stored.code == *code,
        EntryItem::Name { name_ar, .. } => stored.name_ar.as_deref().is_some_and(|name| {
            entry_names::same_item_key(name) == entry_names::same_item_key(name_ar)
        }),
    }
}

fn key_reused() -> AppError {
    conflict(
        "This key was already used for another entry.",
        "idempotency_key",
        "KEY_REUSED",
    )
}

/// The code an ADDITION / DEDUCTION gets when none is sent (T-0167): "other addition / deduction",
/// named on the payslip. Never a code the calculation writes itself.
pub const OTHER_ADDITION: &str = "OTHER_ADDITION";
pub const OTHER_DEDUCTION: &str = "OTHER_DEDUCTION";
/// Money paid by mistake in an earlier month, typed by hand: taken back with written consent only (T-0229).
pub const PRIOR_OVERPAYMENT: &str = "PRIOR_OVERPAYMENT";

fn check_consent_date(consent_on: Option<CivilDate>, today: NaiveDate) -> Result<(), AppError> {
    match consent_on {
        Some(day) if day.as_naive() > today => Err(invalid("consent_on", "IN_THE_FUTURE")),
        _ => Ok(()),
    }
}

fn one_problem(problem: FieldError) -> AppError {
    AppError::validation(vec![problem])
}

/// What a valid entry is; its amount fits its kind. The names of the company come before the listed types.
async fn check_entry(tx: &mut TenantTx, input: &RunEntryInput) -> Result<EntryItem, AppError> {
    let name = input.name_ar.as_deref();
    let own = entry_names::has_own(tx, input.kind, name).await?;
    let by_english = if own || input.code.is_some() || input.days.is_some() {
        None
    } else {
        entry_names::own_by_english(tx, input.kind, name).await?
    };
    let item = entry_problems(input, own || by_english.is_some()).map_err(AppError::validation)?;
    Ok(by_english.map_or(item, EntryItem::Code))
}

/// [`check_entry`] with every problem as a list; the file of entries (T-0170) checks its rows with it. `own`: the company has
/// a name of exactly this spelling.
pub(crate) fn entry_problems(
    input: &RunEntryInput,
    own: bool,
) -> Result<EntryItem, Vec<FieldError>> {
    let mut problems = Vec::new();
    let (code, name_ar, name_en) = (
        input.code.as_deref(),
        input.name_ar.as_deref(),
        input.name_en.as_deref(),
    );
    let item = if input.days.is_some() {
        entry_names::days_item(input.kind, code, name_ar, name_en)
    } else {
        entry_names::item_of(input.kind, code, name_ar, name_en, own)
    }
    .map_err(|found| problems.extend(found));
    match input.kind {
        EntryKind::Overtime => {
            if input.amount.is_some() {
                problems.push(field_error("amount", "NOT_ALLOWED"));
            }
            match input.overtime_minutes {
                Some(m) if (1..=20_000).contains(&m) => {}
                _ => problems.push(field_error("overtime_minutes", "OUT_OF_RANGE")),
            }
        }
        EntryKind::Addition | EntryKind::Deduction => {
            if input.overtime_minutes.is_some() {
                problems.push(field_error("overtime_minutes", "NOT_ALLOWED"));
            }
            match input.amount {
                // In days: the calculation sets the amount.
                amount if input.days.is_some() => {
                    if amount.is_some() {
                        problems.push(field_error("amount", "NOT_ALLOWED"));
                    }
                    if input.days.is_some_and(|d| !(1..=MAX_DAYS).contains(&d)) {
                        problems.push(field_error("days", "OUT_OF_RANGE"));
                    }
                }
                Some(a) if (1..=MAX_AMOUNT).contains(&a.halalas()) => {}
                _ => problems.push(field_error("amount", "OUT_OF_RANGE")),
            }
        }
    }
    if input
        .note
        .as_deref()
        .is_some_and(|n| n.trim().chars().count() > 500)
    {
        problems.push(field_error("note", "TOO_LONG"));
    }
    // "Other" says nothing by itself: the note is the only place that says what it was (q398-1).
    let other = matches!(&item, Ok(EntryItem::Code(c)) if [OTHER_ADDITION, OTHER_DEDUCTION].contains(&c.as_str()));
    // Days by hand change the pay for a reason that stands nowhere else (T-0198d).
    if (other || input.days.is_some()) && input.note.as_deref().is_none_or(|n| n.trim().is_empty())
    {
        problems.push(field_error("note", "REQUIRED"));
    }
    problems.extend(reason_of(input.reason.as_deref()).err());
    let overpaid = matches!(&item, Ok(EntryItem::Code(code)) if code == PRIOR_OVERPAYMENT);
    if input.consent_on.is_some() && !overpaid {
        problems.push(field_error("consent_on", "NOT_ALLOWED"));
    }
    // Days are priced by the run, and a deduction is always a part of it.
    if input.payment_way == Some(EntryPaymentWay::OutsideRun)
        && (input.kind == EntryKind::Deduction || input.days.is_some())
    {
        problems.push(field_error("payment_way", "NOT_ALLOWED"));
    }
    match item {
        Ok(item) if problems.is_empty() => Ok(item),
        _ => Err(problems),
    }
}

/// Needs `payroll.run.read`. 404 unknown run.
pub async fn list_entries(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<RunEntryList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let mut items = entries_of(&mut tx, run_id).await?;
    count_files(&mut tx, &mut items).await?;
    let mut legal_warnings = Vec::new();
    if run.status.is_open() {
        use_current_names(&mut tx, items.iter_mut()).await?;
        crate::trip_pay::warn_by_hand(&mut tx, &mut items).await?;
        legal_warnings = company_names::legal_warnings(&mut tx, run_id, &items).await?;
    }
    tx.commit().await?;
    Ok(RunEntryList {
        items,
        legal_warnings,
    })
}

/// A change of one entry of an open run. Employee and kind stay: delete the entry and add another for
/// that. What is not sent stays as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RunEntryUpdate {
    /// The `version` of the entry that the person saw.
    pub expected_version: i32,
    /// ADDITION / DEDUCTION: another listed type or remembered name, as in RunEntryInput. Not together with
    /// `name_ar`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Z][A-Z0-9_]{0,30}$"))]
    pub code: Option<String>,
    /// ADDITION / DEDUCTION: another free name, as in RunEntryInput.
    pub name_ar: Option<String>,
    /// The English name that goes with `name_ar`; only together with it.
    pub name_en: Option<String>,
    /// ADDITION / DEDUCTION: the new amount in halalas, > 0. An entry in `days` becomes one with an
    /// amount.
    pub amount: Option<Money>,
    /// OVERTIME: the new minutes, 1–20000.
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 20000))]
    pub overtime_minutes: Option<i32>,
    /// ADDITION / DEDUCTION: the new number of work days. An entry with an amount becomes one in days, and
    /// its type or name goes. Not together with `amount`.
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 31))]
    pub days: Option<i32>,
    /// The new note, up to 500 characters; an empty one removes it, where none is required.
    pub note: Option<String>,
    /// PRIOR_OVERPAYMENT: the date of the employee's written consent, as in RunEntryInput. It belongs to the amount:
    /// another amount without it removes the recorded date.
    pub consent_on: Option<CivilDate>,
    /// An ADDITION with an amount, or OVERTIME: the other way, as in RunEntryInput. Without it the entry keeps its way, also when the item
    /// lost it since; with another item or in `days` the way has to fit (409 PAYMENT_WAY_NOT_ALLOWED, 400 NOT_ALLOWED).
    pub payment_way: Option<EntryPaymentWay>,
    /// Why it changes, 3–300 characters after trimming (else 400 `reason` LENGTH). For HR only: kept in the audit row and shown
    /// in the history of the entry (T-0278). Optional here; the page asks for it.
    pub reason: Option<String>,
}

/// What goes with the deletion of an entry.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RunEntryDeletion {
    /// Why it goes, 3–300 characters after trimming (else 400 `reason` LENGTH). For HR only: kept in the audit row and shown
    /// in the history of the entry (T-0278). Optional here; the page asks for it.
    pub reason: Option<String>,
}

/// What `stored` would be as a new entry after `change`: it is then checked like one.
fn changed(stored: &RunEntry, change: &RunEntryUpdate) -> RunEntryInput {
    let sent = change.code.is_some() || change.name_ar.is_some() || change.name_en.is_some();
    // Days and an amount replace each other, and the type of an entry in days is fixed.
    let turns = (change.days.is_some() && stored.days.is_none())
        || (change.amount.is_some() && stored.days.is_some());
    let (code, name_ar, name_en) = if sent {
        (
            change.code.clone(),
            change.name_ar.clone(),
            change.name_en.clone(),
        )
    } else if turns {
        (None, None, None)
    } else {
        (Some(stored.code.clone()), None, None)
    };
    let (amount, days) = if change.amount.is_some() || change.days.is_some() {
        (change.amount, change.days)
    } else {
        (stored.amount, stored.days)
    };
    // He agreed to one amount of one kind.
    let same = amount == stored.amount && code.as_ref() == Some(&stored.code);
    let consent_on = change
        .consent_on
        .or_else(|| stored.consent_on.filter(|_| same));
    RunEntryInput {
        employee_id: stored.employee_id,
        kind: stored.kind,
        code,
        name_ar,
        name_en,
        amount,
        overtime_minutes: change.overtime_minutes.or(stored.overtime_minutes),
        days,
        note: change.note.clone().or_else(|| stored.note.clone()),
        idempotency_key: None,
        consent_on,
        payment_way: change.payment_way.or(Some(stored.payment_way)),
        reason: None,
    }
}

/// The name of the entry sent back as it is changes nothing: then the entry keeps its item, like one whose name was not sent,
/// also when the company stopped using it.
fn keep_same_name(stored: &RunEntry, wanted: &mut RunEntryInput) {
    let key = |name: &Option<String>| name.as_deref().map(entry_names::match_key);
    let same = entry_names::is_remembered(&stored.code)
        && wanted.code.is_none()
        && wanted.days.is_none()
        && wanted.name_ar.is_some()
        && key(&wanted.name_ar) == key(&stored.name_ar)
        && (wanted.name_en.is_none() || key(&wanted.name_en) == key(&stored.name_en));
    if same {
        wanted.code = Some(stored.code.clone());
        (wanted.name_ar, wanted.name_en) = (None, None);
    }
}

/// What an audit row says about an entry: no name and no note text.
fn audited(entry: &RunEntry) -> serde_json::Value {
    json!({
        "run_id": entry.run_id, "employee_id": entry.employee_id, "kind": entry.kind, "code": entry.code,
        "amount": entry.amount, "overtime_minutes": entry.overtime_minutes, "days": entry.days,
        "consent_on": entry.consent_on, "payment_way": entry.payment_way, "version": entry.version,
    })
}

/// [`update_entry_from`] the run's list of entries.
pub async fn update_entry(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    entry_id: Uuid,
    change: &RunEntryUpdate,
) -> Result<RunEntry, AppError> {
    let source = EntrySource::EntryList;
    update_entry_from(module, caller, meta, run_id, entry_id, change, source).await
}

/// Needs `payroll.run.edit_amounts`. Changes one entry of an open run (T-0198). 404 unknown run or entry;
/// 409 RUN_NOT_OPEN; 409 STALE_VERSION when someone else changed it since it was read; the 400s of
/// [`add_entry`]. The same change sent again finds the entry as it wants it and changes nothing, whatever
/// the version and the run's status are. Audited with before and after (and `source`).
pub async fn update_entry_from(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    entry_id: Uuid,
    change: &RunEntryUpdate,
    source: EntrySource,
) -> Result<RunEntry, AppError> {
    check_consent_date(change.consent_on, module.today())?;
    let reason = reason_of(change.reason.as_deref()).map_err(one_problem)?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::EditAmounts, run_id).await?;
    // The run's row lock serialises every change of its entries.
    let run = lock_status(&mut tx, run_id).await?;
    let mut stored = entry_of(&mut tx, run_id, entry_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    count_files(&mut tx, std::slice::from_mut(&mut stored)).await?;
    let mut wanted = changed(&stored, change);
    keep_same_name(&stored, &mut wanted);
    let item = check_entry(&mut tx, &wanted).await?;
    let (code, name_ar, name_en) = match item {
        // The entry keeps its name: also one the company stopped using, which only new entries may not take.
        EntryItem::Code(code) if code == stored.code && entry_names::is_remembered(&code) => {
            let ((code, name_ar, name_en), _) = entry_names::find_kept(&mut tx, stored.kind, &code)
                .await?
                .ok_or_else(|| invalid("code", "NOT_FOUND"))?;
            (code, Some(name_ar), name_en)
        }
        // So does one of a ready type the company switched off (T-0280 S2).
        EntryItem::Code(code) if code == stored.code => (code, None, None),
        item => {
            let switches = EntrySwitches::read(&mut tx, Some(run.pay_group_id)).await?;
            stored_item(&mut tx, caller, stored.kind, item, &switches).await?
        }
    };
    let way = wanted.payment_way.unwrap_or_default();
    if code != stored.code || way != stored.payment_way {
        let ways = Ways::read(&mut tx, Some(run.pay_group_id)).await?;
        ways.choose(stored.kind, &code, Some(way))?;
    }
    let same_pay = stored.code == code
        && stored.payment_way == way
        && stored.name_ar == name_ar
        && stored.name_en == name_en
        && stored.amount == wanted.amount
        && stored.overtime_minutes == wanted.overtime_minutes
        && stored.days == wanted.days;
    let same_note = stored.note.as_deref() == note_of(&wanted);
    if same_pay && same_note && stored.consent_on == wanted.consent_on {
        return Ok(stored);
    }
    if !run.status.is_open() {
        return Err(not_open());
    }
    let row = sqlx::query(concat!(
        "UPDATE payroll_run_entries SET code = $4, name_ar = $5, name_en = $6, amount = $7, \
         overtime_minutes = $8, days = $9, note = $10, consent_on = $12, payment_way = $13, version = version + 1 \
         WHERE tenant_id = $1 AND run_id = $2 AND id = $3 AND version = $11 RETURNING ",
        entry_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(entry_id)
    .bind(code)
    .bind(name_ar)
    .bind(name_en)
    .bind(wanted.amount.map(Money::halalas))
    .bind(wanted.overtime_minutes)
    .bind(wanted.days)
    .bind(note_of(&wanted))
    .bind(change.expected_version)
    .bind(wanted.consent_on.map(|day| day.as_naive()))
    .bind(way.as_db())
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("update payroll entry"))?
    .ok_or_else(|| {
        conflict(
            "Someone else changed this entry. Read it again.",
            "expected_version",
            "STALE_VERSION",
        )
    })?;
    let mut entry = to_entry(&row).map_err(query_failed("decode payroll entry"))?;
    // Its files stay with it; the run's lock holds them still.
    entry.file_count = stored.file_count;
    entry.unusable_file_count = stored.unusable_file_count;
    crate::trip_pay::warn_by_hand(&mut tx, std::slice::from_mut(&mut entry)).await?;
    // The note is for HR only and the consent is read when the run is sent: neither changes a payslip.
    if !same_pay {
        mark_stale(&mut tx, &run).await?;
    }
    let mut after = audited(&entry);
    after["note_changed"] = json!(!same_note);
    after["source"] = json!(source);
    if let Some(reason) = reason {
        after["reason"] = json!(reason);
    }
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ENTRY_UPDATED,
            entity_type: "payroll_run_entry",
            entity_id: Some(entry_id),
            before: Some(audited(&stored)),
            after: Some(after),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(entry)
}

/// One entry of the run.
async fn entry_of(
    tx: &mut TenantTx,
    run_id: Uuid,
    entry_id: Uuid,
) -> Result<Option<RunEntry>, AppError> {
    sqlx::query(concat!(
        "SELECT ",
        entry_columns!(),
        " FROM payroll_run_entries WHERE tenant_id = $1 AND run_id = $2 AND id = $3"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(entry_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read payroll entry"))?
    .as_ref()
    .map(to_entry)
    .transpose()
    .map_err(query_failed("decode payroll entry"))
}

/// [`delete_entry_from`] the run's list of entries.
pub async fn delete_entry(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    entry_id: Uuid,
    expected_version: i32,
) -> Result<(), AppError> {
    let (reason, source) = (None, EntrySource::EntryList);
    delete_entry_from(
        module,
        caller,
        meta,
        (run_id, entry_id),
        expected_version,
        reason,
        source,
    )
    .await
}

/// Needs `payroll.run.edit_amounts`. 404 unknown run or entry; 409 RUN_NOT_OPEN; 409 STALE_VERSION when
/// someone else changed it since it was read (as [`update_entry`]). The entry's files go with it, in the
/// same transaction. Audited (the entry before, `source` and the reason after).
pub async fn delete_entry_from(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (run_id, entry_id): (Uuid, Uuid),
    expected_version: i32,
    reason: Option<&str>,
    source: EntrySource,
) -> Result<(), AppError> {
    let reason = reason_of(reason).map_err(one_problem)?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::EditAmounts, run_id).await?;
    let run = lock_status(&mut tx, run_id).await?;
    if !run.status.is_open() {
        return Err(not_open());
    }
    let row = sqlx::query(concat!(
        "DELETE FROM payroll_run_entries WHERE tenant_id = $1 AND run_id = $2 AND id = $3 \
         AND version = $4 RETURNING idempotency_key, ",
        entry_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(entry_id)
    .bind(expected_version)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("delete payroll entry"))?;
    let Some(row) = row else {
        // The run's row lock holds its entries still: the entry is either gone or changed since.
        return Err(match entry_of(&mut tx, run_id, entry_id).await? {
            None => AppError::not_found(),
            Some(_) => conflict(
                "Someone else changed this entry. Read it again.",
                "expected_version",
                "STALE_VERSION",
            ),
        });
    };
    let deleted = to_entry(&row).map_err(query_failed("decode payroll entry"))?;
    let key: Option<Uuid> = row
        .try_get("idempotency_key")
        .map_err(query_failed("decode payroll entry key"))?;
    if let Some(key) = key {
        // Under the run's row lock, as the entry itself: a repeat that waits for it finds the key here.
        sqlx::query(
            "UPDATE payroll_runs SET deleted_entry_keys = array_append(deleted_entry_keys, $3) \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run_id)
        .bind(key)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("keep deleted entry key"))?;
    }
    mark_stale(&mut tx, &run).await?;
    let mut after = json!({ "source": source });
    if let Some(reason) = reason {
        after["reason"] = json!(reason);
    }
    files::lifecycle::remove_of_record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        Some(caller.principal.membership_id),
        meta,
        ENTRY_OWNER_TYPE,
        entry_id,
    )
    .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ENTRY_DELETED,
            entity_type: "payroll_run_entry",
            entity_id: Some(entry_id),
            before: Some(json!({
                "run_id": run_id, "employee_id": deleted.employee_id, "kind": deleted.kind,
                "code": deleted.code, "amount": deleted.amount, "overtime_minutes": deleted.overtime_minutes,
                "days": deleted.days, "consent_on": deleted.consent_on, "payment_way": deleted.payment_way,
            })),
            after: Some(after),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The entries with the names saved with them; those of an open run are shown and calculated with the
/// company's current names ([`use_current_names`]).
pub(crate) async fn entries_of(tx: &mut TenantTx, run_id: Uuid) -> Result<Vec<RunEntry>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        entry_columns!(),
        " FROM payroll_run_entries WHERE tenant_id = $1 AND run_id = $2 ORDER BY created_at, id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list payroll entries"))?;
    rows.iter()
        .map(to_entry)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode payroll entry"))
}

/// T-0170: entries of an OPEN run take the name the company gives their code now; with a joined name, the
/// name it was joined into. The copy in the entry stays as it was saved: it is what a run shows once it was
/// sent for approval.
pub(crate) async fn use_current_names(
    tx: &mut TenantTx,
    entries: impl Iterator<Item = &mut RunEntry>,
) -> Result<(), AppError> {
    let mut named: Vec<&mut RunEntry> = entries.filter(|e| e.name_ar.is_some()).collect();
    if named.is_empty() {
        return Ok(());
    }
    let names: HashMap<String, KnownName> = entry_names::all_remembered(tx)
        .await?
        .into_iter()
        .map(|known| (known.name.0.clone(), known))
        .collect();
    for entry in &mut named {
        let known = names.get(&entry.code);
        let joined = known.and_then(|known| names.get(known.joined_into.as_ref()?));
        if let Some(KnownName { name, .. }) = joined.or(known) {
            entry.name_ar = Some(name.1.clone());
            entry.name_en.clone_from(&name.2);
            entry.also_taken_by_system = taken_by_system(entry);
        }
    }
    Ok(())
}

/// The one-off entries of one employee in several runs, oldest first (T-0168).
pub(crate) async fn entries_of_employee(
    tx: &mut TenantTx,
    run_ids: &[Uuid],
    employee_id: Uuid,
) -> Result<Vec<RunEntry>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        entry_columns!(),
        " FROM payroll_run_entries WHERE tenant_id = $1 AND run_id = ANY($2) AND employee_id = $3 \
         ORDER BY created_at, id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_ids)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list an employee's payroll entries"))?;
    rows.iter()
        .map(to_entry)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode payroll entry"))
}

fn to_entry(row: &sqlx::postgres::PgRow) -> Result<RunEntry, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    let amount: Option<i64> = row.try_get("amount")?;
    let created: DateTime<Utc> = row.try_get("created_at")?;
    let consent_on: Option<NaiveDate> = row.try_get("consent_on")?;
    let way: String = row.try_get("payment_way")?;
    let mut entry = RunEntry {
        id: row.try_get("id")?,
        run_id: row.try_get("run_id")?,
        employee_id: row.try_get("employee_id")?,
        kind: EntryKind::from_db(&kind)
            .ok_or_else(|| sqlx::Error::Decode("unknown entry kind".into()))?,
        code: row.try_get("code")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        amount: amount.map(Money::from_halalas),
        overtime_minutes: row.try_get("overtime_minutes")?,
        days: row.try_get("days")?,
        note: row.try_get("note")?,
        version: row.try_get("version")?,
        consent_on: consent_on.map(CivilDate::from_naive),
        payment_way: EntryPaymentWay::from_db(&way)
            .ok_or_else(|| sqlx::Error::Decode("unknown payment way".into()))?,
        // Not a column: filled by `count_files` where an entry is shown.
        file_count: 0,
        unusable_file_count: 0,
        created_at: Timestamp::from_datetime(created),
        also_taken_by_system: None,
    };
    entry.also_taken_by_system = taken_by_system(&entry);
    Ok(entry)
}

fn taken_by_system(entry: &RunEntry) -> Option<String> {
    entry_names::taken_by_system(
        entry.kind,
        &entry.code,
        entry.name_ar.as_deref(),
        entry.name_en.as_deref(),
    )
}

// --- calculate ----------------------------------------------------------------------------------

/// Needs `payroll.run.manage`. 404 unknown run; 409 RUN_NOT_OPEN. Replaces every payslip of the run
/// and its totals; DRAFT becomes CALCULATED, and so does a REVIEWED run whose approval was returned
/// ([`reopen_returned`]). Audited (totals only).
pub async fn calculate_run(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
) -> Result<PayrollRun, AppError> {
    calculate_run_with(module, caller, meta, run_id, None).await
}

/// [`calculate_run`]; with `accept_unconfirmed`, the mark of the people on sheets that are not confirmed, it pays them without attendance
/// and can be sent (T-0288 S2d, [`crate::unconfirmed`]): 409 `accept_unconfirmed` CHANGED when they are others now. Without it the run
/// waits for the confirmation, also when an earlier calculation did not.
pub async fn calculate_run_with(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    accept_unconfirmed: Option<&str>,
) -> Result<PayrollRun, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::Prepare, run_id).await?;
    crate::trial::refuse_calculation(&mut tx, run_id).await?;
    reopen_returned(&mut tx, caller, meta, run_id).await?;
    crate::name_join::follow(&mut tx, caller, meta, run_id).await?;
    let by = caller.principal.membership_id;
    crate::unconfirmed::choose(&mut tx, run_id, accept_unconfirmed, by).await?;
    let run = calculate_in(module, &mut tx, run_id).await?;
    let unconfirmed = crate::unconfirmed::check(&mut tx, &run, accept_unconfirmed).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RUN_CALCULATED,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: None,
            after: Some(json!({
                "employee_count": run.employee_count, "gross_total": run.gross_total,
                "deduction_total": run.deduction_total, "net_total": run.net_total,
                "employer_contribution_total": run.employer_contribution_total,
                "warning_count": run.warning_count,
                "attendance_unconfirmed_people": unconfirmed.as_ref().map(|one| one.people.len()),
                "attendance_unconfirmed_sheets": unconfirmed.as_ref().map(|one| one.sheets),
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(run)
}

/// T-0185: a run still REVIEWED although its approval was RETURNED goes back to CALCULATED. The
/// worker does this on `request.returned`; this is the way out for a run returned before that event
/// existed (or while the worker is down). Safe under the run's row lock: a returned payroll request
/// can only be cancelled, never approved. Any other run is left alone. Audited.
async fn reopen_returned(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
) -> Result<(), AppError> {
    let run = lock_status(tx, run_id).await?;
    let (RunStatus::Reviewed, Some(approval)) = (run.status, run.approval_request_id) else {
        return Ok(());
    };
    if approvals::requests::status_of(tx, approval).await? != Some(RequestStatus::Returned) {
        return Ok(());
    }
    sqlx::query("UPDATE payroll_runs SET status = 'CALCULATED' WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run_id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("reopen returned run"))?;
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RUN_REOPENED,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: Some(json!({ "status": run.status })),
            after: Some(json!({
                "status": RunStatus::Calculated, "reason": APPROVAL_RETURNED,
                "approval_request_id": approval,
            })),
        },
    )
    .await?;
    Ok(())
}

/// The calculation itself in the caller's transaction, WITHOUT permission check or audit (the API
/// service and the demo seed call it).
pub async fn calculate_in(
    module: &Payroll,
    tx: &mut TenantTx,
    run_id: Uuid,
) -> Result<PayrollRun, AppError> {
    calculate_up_to(module, tx, run_id, Basis::default()).await
}

/// One person's month as the calculation reads it, before loans and penalties.
pub(crate) struct PersonMonth {
    pub employee: people::payroll::PayrollEmployee,
    pub regime: GosiRegime,
    pub employed_days: i64,
    pub facts: PayslipFacts,
    /// None = no contract covers the month.
    pub month: Option<EmployeeMonth>,
}

pub(crate) struct Months {
    /// By employee code.
    pub people: Vec<PersonMonth>,
    windows: crate::windows::PeopleWindows,
    attendance: RunMonth,
    /// The formulas of the allowances it was worked out with (T-0280).
    rules: crate::item_rules::RunRules,
    /// The hour policies it was worked out with (T-0285).
    policy_hours: crate::hour_policies::PolicyHours,
    /// How the overtime of the sheets is paid, for the run to keep (T-0280).
    sheet_overtime: EntryPaymentWay,
    /// The day rules it was worked out with, for the run to keep (T-0286).
    day_rules: crate::calc::DayRules,
}

/// What the modules say today about the month of `run`, for everyone it covers or for `only` one person (T-0203),
/// with attendance read as `basis` says. Reads only, whatever the state of the run is.
pub(crate) async fn months_of(
    module: &Payroll,
    tx: &mut TenantTx,
    run: &PayrollRun,
    entries: &[RunEntry],
    basis: Basis,
    only: Option<Uuid>,
) -> Result<Months, AppError> {
    let (from, to) = (run.period_start.as_naive(), run.period_end.as_naive());
    let days_in_period = (to - from).num_days() + 1;
    let mut employees = match basis.leaver {
        Some(_) => crate::pay_groups::crew_with_settled(tx, run, None).await?,
        None => crate::pay_groups::crew(tx, run, None).await?,
    };
    let crew: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
    if let Some(one) = only {
        employees.retain(|e| e.id == one);
    }
    let ids: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
    let settings = tenancy::current_settings(tx).await?;
    // For an employee without any work pattern.
    let company_work_days = (7 - i64::try_from(settings.weekend_days.len()).unwrap_or(2)).max(1);
    crate::gosi::hold_rates(tx).await?;
    let rates = crate::gosi::load_all(tx).await?;

    let facts: Vec<_> = people::directory::employees_employed_between(tx, from, to)
        .await?
        .into_iter()
        .filter(|e| ids.contains(&e.id))
        .collect();
    // A run that was sent, or was ever locked, keeps its formulas (ADR-0018, point 7), and what it did not deduct.
    let kept = basis.keep_rules || run.reopen_count > 0;
    // The day basis and the part month follow the choice of today until the run is sent (T-0286).
    let day_rules = if kept {
        run.day_rules
    } else {
        let today = crate::calculation_settings::day_rules(tx, Some(run.pay_group_id)).await?;
        crate::calc::DayRules {
            day_basis: today.day_basis,
            proration: today.proration,
            worked_days: today.worked_days,
            ..run.day_rules
        }
    };
    let switches = crate::item_switches::of_run(tx, run.id, run.pay_group_id, kept).await?;
    let reading = attendance_month::reading_of(tx, run, basis).await?;
    // The days each of them is counted for; the salary stays that of the month (T-0288).
    let mut windows = crate::windows::of_people(tx, run, &employees).await?;
    if let Some(leaver) = basis.leaver.filter(|leaver| leaver.is_last) {
        windows.until(leaver.employee, leaver.last_day);
    }
    let last_days = crate::components::last_paid_days(&employees, to);
    let recurring = crate::components::recurring_on(tx, &last_days).await?;
    // The pay of the days before a change inside the month, where the run pays a change from its day (T-0280 S7).
    let mut earlier = match run.day_rules.salary_change_in_month {
        SalaryChangeInMonth::WholeMonth => HashMap::new(),
        SalaryChangeInMonth::FromItsDay => {
            crate::earlier_pay::stretches(tx, &employees, from, to).await?
        }
    };
    // The days of the month before that had another pay than this month: each is priced from its own (T-0288).
    let mut before =
        crate::earlier_pay::of_days_before(tx, &windows.before_month(&employees)).await?;
    for employee in &employees {
        let one_pay = !earlier.contains_key(&employee.id);
        let now = employee.contract.as_ref().map(|contract| PayAmounts {
            basic_salary: contract.basic_salary,
            housing_allowance: contract.housing_allowance,
            other_allowances: contract.other_allowances,
        });
        let allowances = recurring.get(&employee.id).map_or(&[][..], Vec::as_slice);
        if let Some(stretches) = before.get_mut(&employee.id) {
            stretches.retain(|(_, then)| {
                !(one_pay && Some(then.pay) == now && then.recurring == allowances)
            });
        }
    }
    let rounds = before.values().map(Vec::len).max().unwrap_or(0);
    let alone: Vec<attendance_month::DaysOf> = (0..rounds)
        .map(|round| {
            let days = before.iter();
            days.filter_map(|(id, stretches)| Some((*id, stretches.get(round)?.0)))
                .collect()
        })
        .collect();
    let mut month_read = attendance_month::read(
        module,
        tx,
        run,
        (&facts, &crew, &windows, &alone),
        &settings,
        (basis, reading, switches),
    )
    .await?;
    let own_work_days = attendance::book::work_days_per_week(tx, &facts, to).await?;
    // The overtime hour of each employee follows his overtime policy (T-0237); a group a policy names is judged
    // at the last day of the month, so the month prices the same when it is calculated again later.
    let premiums = attendance::policies::overtime_premiums(tx, &facts, to).await?;
    // In hundredths of a day: a half-day leave is 50 (T-0253 S2).
    let mut unpaid = HashMap::new();
    for ((from, to), ids) in windows.groups(ids.iter().copied()) {
        unpaid.extend(leave::payroll::unpaid_days_x100(tx, &ids, from, to).await?);
    }
    // Sick days below full pay (Art. 117, T-0169), only inside the employment of each employee.
    let employed: Vec<(Uuid, NaiveDate, NaiveDate)> = employees
        .iter()
        .filter_map(|e| windows.employed(e).map(|(first, last)| (e.id, first, last)))
        .collect();
    let mut sick = leave::payroll::sick_reduced_days(tx, &employed).await?;
    // Annual leave is paid as work is: its days are read only when the run shows them on lines of their own (T-0280 S7).
    let paid_leave = match run.day_rules.paid_leave_difference {
        PaidLeaveDifference::InPay => HashMap::new(),
        PaidLeaveDifference::OwnLines => {
            // These lines split the pay of the month, so they have the days of the month and not those the run counts (T-0288).
            let of_month: Vec<(Uuid, NaiveDate, NaiveDate)> = employees
                .iter()
                .map(|e| {
                    let last = e.end_date.map_or(to, |end| end.min(to));
                    (e.id, e.hire_date.max(from), last)
                })
                .filter(|(_, first, last)| first <= last)
                .collect();
            leave::payroll::annual_paid_days_x100(tx, &of_month).await?
        }
    };
    month_read
        .leave_as_confirmed(module, tx, None, &mut unpaid, &mut sick)
        .await?;
    // (unpaid leave, sick days) of the days before the month, alone.
    let mut leave_before = Vec::with_capacity(rounds);
    for (round, of) in alone.iter().enumerate() {
        let mut unpaid = HashMap::new();
        for (employee, (first, last)) in of {
            unpaid.extend(leave::payroll::unpaid_days_x100(tx, &[*employee], *first, *last).await?);
        }
        let days: Vec<(Uuid, NaiveDate, NaiveDate)> = of
            .iter()
            .map(|(id, (first, last))| (*id, *first, *last))
            .collect();
        let mut sick = leave::payroll::sick_reduced_days(tx, &days).await?;
        month_read
            .leave_as_confirmed(module, tx, Some(round), &mut unpaid, &mut sick)
            .await?;
        leave_before.push((unpaid, sick));
    }
    let rules = crate::item_rules::of_run(tx, run.id, run.pay_group_id, kept).await?;
    let policy_hours = crate::hour_policies::of_run(tx, run.id, &ids, kept).await?;
    let allowance_names = crate::components::current_names(tx).await?;
    let item_names = crate::item_rules::names_of(&allowance_names);
    let spoken_rules = rules.in_words(item_names);
    let sheet_overtime = sheet_overtime_way(tx, run.id, run.pay_group_id, kept).await?;
    let sheet_by_hand = sheet_overtime == EntryPaymentWay::OutsideRun;
    let takes_absence = month_read.takes_absence();
    let mut people = Vec::with_capacity(employees.len());
    for employee in employees {
        let first = employee.hire_date.max(from);
        let last = employee.end_date.map_or(to, |end| end.min(to));
        let employed_days = crate::gosi::employed_days(&employee, (from, to));
        // `first` is his hire date when he joined inside the month, else the first day of the month.
        let days_before_joining = if employed_days > 0 {
            (first - from).num_days()
        } else {
            0
        };
        let crate::gosi::InsuredMonth {
            regime,
            insurance,
            branches: gosi_branches,
        } = crate::gosi::in_month(
            &rates,
            &employee,
            (from, to),
            crate::gosi::commission_in(recurring.get(&employee.id)),
        );
        let attendance = month_read.person(employee.id);
        let mine = entries.iter().filter(|e| e.employee_id == employee.id);
        let mut additions = Vec::new();
        let mut minus = month_read.taken(employee.id);
        // What HR entered, and what of all overtime is paid by hand.
        let (mut overtime_minutes, mut by_hand) = (0i64, 0i64);
        if sheet_by_hand {
            by_hand += attendance.overtime_minutes;
        }
        let (mut days_added, mut days_deducted) = (0i64, 0i64);
        let mut outside_run = Vec::new();
        for entry in mine {
            // Paid by hand: kept on the payslip's facts, in nothing that is calculated.
            if let Some(outside) = OutsideRunAmount::of(entry) {
                outside_run.push(outside);
                continue;
            }
            let days = i64::from(entry.days.unwrap_or(0));
            match entry.kind {
                EntryKind::Addition if days > 0 => days_added += days,
                EntryKind::Deduction if days > 0 => days_deducted += days,
                EntryKind::Addition => {
                    additions.push((entry.code.clone(), entry.amount.map_or(0, Money::halalas)))
                }
                EntryKind::Deduction => {
                    minus.push((entry.code.clone(), entry.amount.map_or(0, Money::halalas)));
                }
                EntryKind::Overtime => {
                    let minutes = i64::from(entry.overtime_minutes.unwrap_or(0));
                    overtime_minutes += minutes;
                    if entry.payment_way == EntryPaymentWay::OutsideRun {
                        by_hand += minutes;
                    }
                }
            }
        }
        let unpaid_leave_x100 = unpaid.get(&employee.id).copied().unwrap_or(0);
        let unpaid_leave_days = unpaid_leave_x100 / crate::calc::DAY_X100;
        // Kept only when a half-day leave made a figure not a whole number of days.
        let days_x100 = crate::calc::DaysX100::kept(
            attendance.absent_x100,
            unpaid_leave_x100,
            attendance.unpaid_half_absent_days,
        );
        let mut facts = PayslipFacts {
            absent_days: attendance.absent_days,
            late_minutes: attendance.late_minutes,
            unpaid_leave_days,
            days_x100,
            early_leave_minutes: attendance.early_leave_minutes,
            short_minutes: attendance.short_minutes,
            missing_punch_days: attendance.missing_punch_days,
            overtime_minutes,
            attendance_computed_to: month_read.computed_to.map(CivilDate::from_naive),
            carried_forward: Vec::new(),
            employment: None,
            attendance: None,
            deduction_limit: None,
            sources: Vec::new(),
            component_names: Vec::new(),
            formula_stops: Vec::new(),
            insurable_wage: None,
            insurable_commission: None,
            gosi_basis: employee.contract.as_ref().map(|_| insurance.basis),
            gosi_reduction: insurance.reduction.filter(|_| employee.contract.is_some()),
            gosi_branches,
            outside_run,
            salary_changes: Vec::new(),
            words: crate::payslips::PRINTED_WORDS,
        };
        let work_days_per_week = own_work_days
            .get(&employee.id)
            .copied()
            .unwrap_or(company_work_days);
        let (late_minutes, minutes) = employee.contract.map_or_else(Default::default, |contract| {
            attendance.to_deduct(i64::from(contract.weekly_hours), work_days_per_week)
        });
        let mut month = employee.contract.map(|contract| EmployeeMonth {
            days_in_period,
            employed_days,
            days_before_joining,
            paid_leave_x100: paid_leave.get(&employee.id).copied().unwrap_or(0),
            earlier_pay: Vec::new(),
            days_before: Vec::new(),
            basic: contract.basic_salary,
            housing: contract.housing_allowance,
            other: contract.other_allowances,
            recurring: recurring.get(&employee.id).cloned().unwrap_or_default(),
            by_formula: BTreeMap::new(),
            bases: BTreeMap::new(),
            days_wage: None,
            weekly_hours: i64::from(contract.weekly_hours),
            work_days_per_week,
            policy_hours: policy_hours.get(&employee.id).copied(),
            absent_days: if takes_absence {
                attendance.absent_days
            } else {
                0
            },
            not_worked_days: attendance.not_worked_days,
            late_minutes,
            minutes,
            unpaid_leave_days,
            days_x100: if takes_absence {
                days_x100
            } else {
                crate::calc::DaysX100::kept(0, unpaid_leave_x100, 0)
            },
            sick_reduced: sick_reductions(sick.get(&employee.id)),
            overtime_minutes: overtime_minutes + attendance.overtime_minutes - by_hand,
            days_added,
            days_deducted,
            additions,
            deductions: minus,
            gosi: insurance.terms,
            late_rule: attendance.late_rule,
            overtime_day: settings.overtime_day,
            overtime_premium_bp: premiums
                .get(&employee.id)
                .copied()
                .unwrap_or(crate::calc::LEGAL_OVERTIME_PREMIUM_BP),
            rules: day_rules,
            within_the_salary: windows.differs(employee.id),
        });
        if let Some(month) = &mut month {
            let entered = month.clone();
            facts.formula_stops = spoken_rules.apply(month);
            let (mut earlier_pay, mut paid_then) = (Vec::new(), Vec::new());
            for stretch in earlier.remove(&employee.id).unwrap_or_default() {
                let (days, without_contract, until) =
                    (stretch.days, stretch.without_contract, stretch.until);
                let mut then = stretch.month(&entered);
                for stop in spoken_rules.apply(&mut then) {
                    if !facts.formula_stops.contains(&stop) {
                        facts.formula_stops.push(stop);
                    }
                }
                earlier_pay.push(EarlierPay::of(&then, days));
                paid_then.push(crate::earlier_pay::PaidThen {
                    days,
                    without_contract,
                    until,
                    parts: then.parts_of_a_full_month(),
                });
            }
            facts.salary_changes = crate::earlier_pay::changes(&paid_then, month, &allowance_names);
            month.set_earlier_pay(earlier_pay);
            for (round, (days, stretch)) in before
                .remove(&employee.id)
                .into_iter()
                .flatten()
                .enumerate()
            {
                let mut then = stretch.month(&entered);
                for stop in spoken_rules.apply(&mut then) {
                    if !facts.formula_stops.contains(&stop) {
                        facts.formula_stops.push(stop);
                    }
                }
                let alone = month_read.person_before(round, employee.id);
                let (late_minutes, minutes) =
                    alone.to_deduct(month.weekly_hours, work_days_per_week);
                let (unpaid, sick) = leave_before.get(round).map_or((0, None), |(unpaid, sick)| {
                    (
                        unpaid.get(&employee.id).copied().unwrap_or(0),
                        sick.get(&employee.id),
                    )
                });
                month.days_before.push(DaysBefore {
                    pay: PayBefore::of(&then, days),
                    absent_x100: if takes_absence { alone.absent_x100 } else { 0 },
                    unpaid_leave_x100: unpaid,
                    same_day_halves: alone.unpaid_half_absent_days,
                    not_worked_days: alone.not_worked_days,
                    sick_reduced: sick_reductions(sick),
                    late_minutes,
                    minutes,
                    overtime_minutes: alone.overtime_minutes,
                });
            }
            facts.outside_run.extend(
                month
                    .overtime_by_hand(by_hand)
                    .map(OutsideRunAmount::of_overtime),
            );
            // All hours are priced together, so those by hand can stop the formula as well.
            let stopped = month.overtime_problem(month.overtime_minutes + by_hand);
            if let Some(problem) = stopped.filter(|_| by_hand > 0) {
                crate::item_rules::stop_overtime(&mut facts.formula_stops, problem);
            }
        }
        facts.employment = Some(Employment {
            first_day: CivilDate::from_naive(first),
            last_day: CivilDate::from_naive(last),
            monthly_wage: month.as_ref().map_or(0, EmployeeMonth::monthly_wage),
            days_wage: month.as_ref().and_then(EmployeeMonth::kept_days_wage),
            days_of_thirty: month.as_ref().and_then(EmployeeMonth::days_of_thirty),
        });
        let entered = Entered {
            overtime_minutes,
            days_added,
            days_deducted,
            sheet_by_hand,
        };
        facts.attendance = month_read.record(
            employee.id,
            month.as_ref(),
            entered,
            &mut facts.carried_forward,
        );
        if let Some(attendance) = &mut facts.attendance {
            attendance.window = windows.kept(employee.id);
        }
        people.push(PersonMonth {
            employee,
            regime,
            employed_days,
            facts,
            month,
        });
    }
    Ok(Months {
        people,
        windows,
        attendance: month_read,
        rules,
        policy_hours,
        sheet_overtime,
        day_rules,
    })
}

fn sick_reductions(tiers: Option<&Vec<leave::law::PayTier>>) -> Vec<SickReduction> {
    tiers
        .into_iter()
        .flatten()
        .map(|tier| SickReduction {
            days: i64::from(tier.days),
            deducted_bp: leave::law::FULL_PAY_BP - tier.pay_bp,
        })
        .collect()
}

/// [`calculate_in`] with the attendance of the month read as `basis` says.
pub(crate) async fn calculate_up_to(
    module: &Payroll,
    tx: &mut TenantTx,
    run_id: Uuid,
    basis: Basis,
) -> Result<PayrollRun, AppError> {
    let run = lock_status(tx, run_id).await?;
    if !run.status.is_open() {
        return Err(not_open());
    }
    ensure_setup(tx).await?;
    let (from, to) = (run.period_start.as_naive(), run.period_end.as_naive());
    let days_in_period = (to - from).num_days() + 1;
    let mut entries = entries_of(tx, run_id).await?;
    if basis.leaver.is_some() && run.is_trial {
        // What was typed to try something pays nobody.
        entries.clear();
    }
    use_current_names(tx, entries.iter_mut()).await?;
    // The approved business trips (T-0270) and flight tickets (T-0297) it pays, as additions; which of them it really carries is said at the end.
    // A month for a settlement has none: HR takes each of them into the settlement by name (q1138-9).
    let trips = if basis.leaver.is_some() {
        Vec::new()
    } else {
        crate::trip_pay::for_run(
            tx,
            module.leavers.as_deref(),
            &run,
            basis.sent_at.is_some(),
            basis.keep_rules || run.reopen_count > 0,
        )
        .await?
    };
    entries.extend(trips.iter().cloned());
    let free_names = free_names_of(&entries);
    let allowance_names = crate::components::current_names(tx).await?;
    let Months {
        people: mut prepared,
        windows,
        attendance: month_read,
        rules,
        policy_hours,
        sheet_overtime,
        day_rules,
    } = months_of(
        module,
        tx,
        &run,
        &entries,
        basis,
        basis.leaver.map(|leaver| leaver.employee),
    )
    .await?;
    let ids: Vec<Uuid> = prepared.iter().map(|p| p.employee.id).collect();
    let salaries = prepared
        .iter()
        .map(|person| (person.employee.id, person.month.is_some()))
        .collect();
    let trips = crate::trip_pay::reached(&trips, &salaries);
    let consents = Consents::read(tx, &ids).await?;
    let decisions = deduction_limit::allowances(tx, &ids).await?;
    // T-0244: what a court hold orders to keep back this month.
    let held = crate::holds::orders_of(tx, &ids, from).await?;

    let spans: HashMap<Uuid, (NaiveDate, NaiveDate)> = prepared
        .iter()
        .filter_map(|p| Some((p.employee.id, windows.employed(&p.employee)?)))
        .collect();
    let mut leaves = month_read.leaves_behind(tx, &spans).await?;

    // Pass 1 (T-0125): each employee's month with the run's own entries only, to find the wage
    // due and the legal room for loans and penalties — Labour Law Art. 93 (all deductions, the
    // GOSI employee share included, ≤ half the wage due; T-0128) and Art. 70 (penalties ≤ 5 days'
    // wage a month per kind).
    let mut budgets: HashMap<Uuid, i64> = HashMap::new();
    let mut penalty_caps: HashMap<Uuid, i64> = HashMap::new();
    let mut manual_over_half: Vec<Uuid> = Vec::new();
    // The month with the run's own entries only: the wage due of [`PayslipDeductionLimit`].
    let mut own: HashMap<Uuid, Calculated> = HashMap::new();
    for PersonMonth {
        employee,
        month,
        facts,
        ..
    } in &mut prepared
    {
        // Without a contract there is no pay: nothing is held (the budget stays 0).
        if let Some(month) = month {
            let base = calculate(month);
            // T-0229: a difference against him waits for his consent, or for a month with room.
            if !basis.before_limits {
                let decision = decisions.get(&employee.id);
                hold_differences(employee.id, month, facts, &consents, decision, &base);
            }
            // Of the differences that do not wait.
            if let Some(attendance) = &facts.attendance {
                let settled = crate::attendance_difference::outside_run(&attendance.differences);
                facts.outside_run.extend(settled);
            }
            let half = deduction_budget(&base);
            own.insert(employee.id, base);
            let manual = manual_deductions(month);
            if manual > half {
                manual_over_half.push(employee.id);
            }
            budgets.insert(employee.id, (half - manual).max(0));
            penalty_caps.insert(employee.id, monthly_penalty_cap(month.basic));
        } else {
            budgets.insert(employee.id, 0);
        }
    }

    // The loans this run pays out (T-0279 S5): no wage, so nothing above and below counts them. Locked before the
    // installments, as a change of a loan locks them.
    let paying = loans::run_payout::PayingRun {
        id: run_id,
        month: from,
        sent: basis.sent_at.is_some(),
        trial: run.is_trial,
    };
    let mut payouts = loans::run_payout::for_run(tx, paying, &ids, module.today()).await?;
    // Read after the loans are locked, so an exit that is confirmed at this moment is either seen here or takes the loan off.
    let with_loan: Vec<Uuid> = payouts.keys().copied().collect();
    let leaving = match &module.leavers {
        _ if with_loan.is_empty() => HashSet::new(),
        Some(leavers) => leavers.among(tx, &with_loan).await?,
        None => {
            tracing::error!("payroll does not know who leaves: no loan is paid out with this run");
            with_loan.into_iter().collect()
        }
    };
    let mut paid_out: Vec<Uuid> = Vec::new();

    // Loan / advance installments due in (or before) this month, within the budget: held by this
    // run until it is locked (T-0122, the loans module). A trial run only reads them (T-0279).
    let mut loan_held =
        loans::payroll::hold_for_run(tx, run_id, from, &budgets, run.is_trial).await?;
    let held_loans: Vec<Uuid> = loan_held
        .values()
        .flat_map(|held| held.loans.iter().map(|(loan, ..)| *loan))
        .collect();
    let loan_types = loans::types::of_loans(tx, &held_loans).await?;
    // Approved disciplinary money penalties due in (or before) this month (T-0124), within the
    // monthly caps and what the loans left of the budget.
    let limits: HashMap<Uuid, discipline::payroll::PenaltyLimits> = budgets
        .iter()
        .map(|(employee, budget)| {
            let cap = penalty_caps.get(employee).copied().unwrap_or(0);
            let loans = loan_held
                .get(employee)
                .map_or(0, loans::payroll::Held::total);
            let limits = discipline::payroll::PenaltyLimits {
                deduction_cap: cap,
                suspension_cap: cap,
                budget: (budget - loans).max(0),
            };
            (*employee, limits)
        })
        .collect();
    // T-0244 S5 (q828-5): what HR settled outside when this month was skipped before is never taken again by it.
    let settled_outside = crate::skip_items::settled_outside_of(tx, run_id).await?;
    let mut penalty_held =
        discipline::payroll::hold_for_run(tx, run_id, from, &limits, &settled_outside).await?;
    // Charges for damaged or lost custody items (T-0154), within what the penalties left.
    let damage_limits = crate::custody_damage::limits(&limits, &penalty_held);
    // Only those whose last day to object has passed, also when the run is of a later month: a run that is
    // calculated and locked early never deducts inside the window (s530-B1).
    let objections_on = basis.objections_on.unwrap_or_else(|| module.today());
    let mut damage_held = custody::payroll::hold_for_run(
        tx,
        run_id,
        from,
        objections_on,
        &damage_limits,
        &settled_outside,
    )
    .await?;
    // Corrections of earlier locked payslips (T-0203): what is owed is paid in full, what is taken back
    // gets what the loans, the penalties and the custody charges left of the budget.
    let mut corrections =
        crate::corrections::owed_for_run(tx, run_id, &ids, from, basis.sent_at).await?;
    // T-0280 S7: months since somebody joined whose runs were locked without him. What nobody decided about is only said.
    let mut late =
        crate::late_joiners::owed_for_run(module, tx, run_id, &ids, from, basis.sent_at).await?;
    let undecided = crate::late_joiners::undecided(tx, &run).await?;

    sqlx::query("DELETE FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run_id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("clear payslips"))?;

    // Pass 2: the payslips with what was held; what the caps kept back is shown as carried.
    let (mut gross, mut deductions, mut net, mut employer, mut warned) =
        (0i64, 0i64, 0i64, 0i64, 0i32);
    for PersonMonth {
        employee,
        regime,
        employed_days,
        mut facts,
        month,
    } in prepared
    {
        let loans = loan_held.remove(&employee.id).unwrap_or_default();
        let penalties = penalty_held.remove(&employee.id).unwrap_or_default();
        let taken: i64 = penalties.lines.iter().map(|(_, amount)| amount).sum();
        let damage = damage_held.remove(&employee.id).unwrap_or_default();
        let room =
            budgets.get(&employee.id).copied().unwrap_or(0) - loans.total() - taken - damage.taken;
        let corrected = crate::corrections::allocate(
            &corrections.remove(&employee.id).unwrap_or_default(),
            month.is_some(),
            room,
        );
        facts.carried_forward.extend(corrected.carried);
        facts.outside_run.extend(corrected.outside_run);
        let owed_late = late.by_employee.remove(&employee.id).unwrap_or_default();
        if month.is_none() {
            let owed = owed_late
                .iter()
                .map(crate::late_joiners::LateJoinerPay::carried);
            facts.carried_forward.extend(owed);
        }
        let mut warnings: Vec<&str> = Vec::new();
        for (code, amount) in &loans.carried {
            facts.carried_forward.push(CarriedLine {
                code: code.clone(),
                amount: *amount,
                reason: CarryReason::Art93HalfWageCap,
                until: None,
            });
        }
        for (code, amount, why) in &penalties.carried {
            facts.carried_forward.push(CarriedLine {
                code: code.clone(),
                amount: *amount,
                reason: match why {
                    CapReason::MonthlyCap => CarryReason::Art70MonthlyPenaltyCap,
                    CapReason::HalfWage => CarryReason::Art93HalfWageCap,
                    CapReason::Objection => CarryReason::ObjectionPending,
                },
                until: None,
            });
        }
        facts
            .carried_forward
            .extend(crate::custody_damage::carried(&damage, month.is_some()));
        let carried = |reason| facts.carried_forward.iter().any(|c| c.reason == reason);
        if carried(CarryReason::Art70MonthlyPenaltyCap) {
            warnings.push("PENALTIES_OVER_MONTHLY_CAP");
        }
        if carried(CarryReason::Art93HalfWageCap) {
            warnings.push("DEDUCTIONS_OVER_HALF_WAGE");
        }
        if carried(CarryReason::ConsentMissing) {
            warnings.push(deduction_limit::NEEDS_CONSENT);
        }
        if carried(CarryReason::ObjectionWindow) {
            warnings.push("CUSTODY_CHARGE_WAITS");
        }
        if manual_over_half.contains(&employee.id) {
            warnings.push("MANUAL_DEDUCTIONS_OVER_HALF_WAGE");
        }
        let payouts = payouts.remove(&employee.id).unwrap_or_default();
        let (lines, body) = match month {
            None => {
                warnings.insert(0, "NO_CONTRACT");
                if !payouts.is_empty() {
                    warnings.push(LOAN_PAYOUT_WAITS);
                }
                // T-0140: a refund owed to an employee without a contract in this run is not paid
                // and must not disappear: it is shown as carried and released, so it stays owed
                // and the next run that covers him pays it (the lock would otherwise confirm it).
                if !penalties.refunds.is_empty() {
                    for (code, amount) in &penalties.refunds {
                        facts.carried_forward.push(CarriedLine {
                            code: code.clone(),
                            amount: *amount,
                            reason: CarryReason::NoContract,
                            until: None,
                        });
                    }
                    discipline::payroll::release_refunds_of(tx, run_id, employee.id).await?;
                }
                (Vec::new(), None)
            }
            Some(mut month) => {
                let paid: BTreeSet<&String> =
                    month.recurring.iter().map(|(code, _)| code).collect();
                facts.component_names = paid
                    .into_iter()
                    .filter_map(|code| allowance_names.get(code).cloned())
                    .collect();
                facts.sources = held_sources(&loans, &loan_types, &penalties, &damage);
                month.deductions.extend(loans.lines);
                month.deductions.extend(penalties.lines);
                month
                    .deductions
                    .extend(crate::custody_damage::line(&damage));
                // Penalty money deducted above an objection decision comes back (T-0142).
                month.additions.extend(penalties.refunds);
                // So does what a corrected earlier attendance month owes him (T-0149).
                month.additions.extend(month_read.given(employee.id));
                let mut result = calculate(&month);
                facts.insurable_wage = result.insurable_wage;
                facts.insurable_commission = month
                    .gosi
                    .map(|terms| terms.commission)
                    .filter(|commission| *commission > 0);
                if let Some(window) = facts.attendance.as_mut().and_then(|a| a.window.as_mut()) {
                    window.not_taken = Money::from_halalas(result.not_taken);
                }
                name_lines(&mut result.lines, &free_names);
                crate::attendance_difference::name_lines(&mut result.lines);
                for line in corrected.lines {
                    result.add(line);
                }
                for line in owed_late
                    .iter()
                    .flat_map(|pay| pay.lines(run.day_rules.joiner_difference))
                {
                    result.add(line);
                }
                if let (Some(order), Some(own)) = (held.get(&employee.id), own.get(&employee.id)) {
                    let decision = decisions.get(&employee.id);
                    warnings.extend(crate::holds::withhold(*order, own, &mut result, decision));
                }
                // Last: every limit, share and hold above is counted without the loan. It waits while he leaves, while his
                // consent is missing, and while it would only fill a salary below zero. What a sent run carries stays on it
                // when it is known since that he leaves; what the exported bank file had stays in any case.
                let gets_it = result.net >= 0 && employee.end_date.is_none();
                let known_to_leave = leaving.contains(&employee.id);
                let exported = run.wps_exported_at.is_some();
                for payout in payouts {
                    let may_be_paid = payout.carried && exported;
                    let leaver = known_to_leave && !(payout.carried && basis.sent_at.is_some());
                    if !may_be_paid && (!gets_it || leaver || payout.needs_consent) {
                        if !warnings.contains(&LOAN_PAYOUT_WAITS) {
                            warnings.push(LOAN_PAYOUT_WAITS);
                        }
                        continue;
                    }
                    paid_out.push(payout.loan_id);
                    facts.sources.push(payout_source(&payout));
                    result.add(payout_line(&payout));
                }
                warnings.extend(result.warnings.iter().copied());
                let leaves = leaves.remove(&employee.id).unwrap_or_default();
                facts.sources.extend(leave_sources(&leaves, &result.lines));
                (result.lines.clone(), Some(result))
            }
        };
        if undecided.contains(&employee.id) || late.changed.contains(&employee.id) {
            warnings.push(crate::late_joiners::WARNING);
        }
        if month_read.partial {
            warnings.push("ATTENDANCE_PARTIAL");
        }
        if body.is_some() && month_read.unrecorded {
            warnings.push("NO_ATTENDANCE_RECORDED");
        }
        if !facts.formula_stops.is_empty() {
            warnings.push(crate::item_rules::FORMULA_STOPPED);
        }
        // T-0169: never hide attendance nobody is charged for; HR decides before approval.
        if body.is_some() && facts.has_unpriced_attendance() {
            warnings.push("ATTENDANCE_NOT_PRICED");
        }
        let window = facts.attendance.as_ref().and_then(|a| a.window.as_ref());
        if let Some(window) = window.filter(|_| body.is_some()) {
            if !window.not_counted.is_empty() {
                warnings.push(crate::windows::DAYS_NOT_COUNTED);
            }
            if window.not_taken.halalas() > 0 {
                warnings.push(crate::windows::OVER_SALARY);
            }
        }
        let about_attendance = month_read.warnings(employee.id, &warnings);
        warnings.extend(about_attendance);
        facts.deduction_limit = Some(match (own.get(&employee.id), &body) {
            (Some(month), Some(result)) => PayslipDeductionLimit::of(month, result),
            _ => PayslipDeductionLimit::default(),
        });
        let (g, d, n, e) = body
            .as_ref()
            .map_or((0, 0, 0, 0), |b| (b.gross, b.deductions, b.net, b.employer));
        gross += g;
        deductions += d;
        net += n;
        employer += e;
        if !warnings.is_empty() {
            warned += 1;
        }
        sqlx::query(
            "INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, gosi_regime, \
             days_in_period, employed_days, gross_amount, deduction_amount, net_amount, employer_contribution, \
             lines, facts, warnings) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run_id)
        .bind(employee.id)
        .bind(&employee.employee_code)
        .bind(regime.db_value())
        .bind(i32::try_from(days_in_period).unwrap_or(31))
        .bind(i32::try_from(employed_days).unwrap_or(0))
        .bind(g)
        .bind(d)
        .bind(n)
        .bind(e)
        .bind(serde_json::to_value(&lines).map_err(|_| AppError::internal())?)
        .bind(serde_json::to_value(&facts).map_err(|_| AppError::internal())?)
        .bind(warnings.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>())
        .execute(&mut **tx)
        .await
        .map_err(query_failed("insert payslip"))?;
    }
    if !run.is_trial {
        let exported = run.wps_exported_at.is_some();
        loans::run_payout::hold(tx, run_id, &paid_out, exported).await?;
        crate::trip_pay::hold(tx, run_id, &trips, exported).await?;
    }
    crate::exclusions::store(tx, &run).await?;
    sqlx::query(
        "UPDATE payroll_runs SET status = 'CALCULATED', employee_count = $3, gross_total = $4, \
         deduction_total = $5, net_total = $6, employer_contribution_total = $7, warning_count = $8, \
         needs_recalculation = false, calculated_at = now(), item_rules = $9, item_switches = $10, \
         hour_policies = $11, sheet_overtime_way = $12, counted_from = $13, \
         day_basis = $14, proration = $15, worked_days = $16 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(i32::try_from(ids.len()).unwrap_or(i32::MAX))
    .bind(gross)
    .bind(deductions)
    .bind(net)
    .bind(employer)
    .bind(warned)
    .bind(rules.as_json()?)
    .bind(
        Some(&month_read.switches().0)
            .filter(|stated| !stated.is_empty())
            .map(serde_json::to_value)
            .transpose()
            .map_err(|_| AppError::internal())?,
    )
    .bind(crate::hour_policies::to_keep(&policy_hours)?)
    .bind(sheet_overtime.as_db())
    .bind(windows.counted_from().filter(|first| *first < from))
    .bind(day_rules.day_basis.as_db())
    .bind(day_rules.proration.as_db())
    .bind(day_rules.worked_days.as_db())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("update run totals"))?;
    load(tx, run_id).await?.ok_or_else(AppError::internal)
}

/// The warning of a payslip: an approved loan of his that is to be paid with a payroll run is not on this one.
const LOAN_PAYOUT_WAITS: &str = "LOAN_PAYOUT_WAITS";

/// The line of a loan paid out with the run, by the name its type has now.
fn payout_line(payout: &loans::run_payout::Payout) -> PayLine {
    PayLine {
        name_ar: Some(crate::loan_columns::paid_out_name(&payout.name_ar, true)),
        name_en: Some(crate::loan_columns::paid_out_name(&payout.name_en, false)),
        ..calc::line(
            loans::run_payout::LINE_CODE,
            LineKind::Earning,
            payout.amount,
        )
    }
}

fn payout_source(payout: &loans::run_payout::Payout) -> PayslipSource {
    PayslipSource {
        code: loans::run_payout::LINE_CODE.to_owned(),
        record_kind: PayslipSourceKind::Loan,
        record_id: payout.loan_id,
        amount: Some(payout.amount),
        loan_type: Some(PayslipLoanType {
            kind: payout.kind,
            name_ar: payout.name_ar.clone(),
            name_en: payout.name_en.clone(),
        }),
    }
}

/// The records behind what the run holds of one person: each with its amount in the line of its code (T-0278). A loan with the
/// name its type has now (q998-1).
fn held_sources(
    loans: &loans::payroll::Held,
    types: &HashMap<Uuid, LoanTypeRef>,
    penalties: &discipline::payroll::Held,
    damage: &custody::payroll::Held,
) -> Vec<PayslipSource> {
    let source = |code: &str, record_kind, record_id, amount| PayslipSource {
        code: code.to_owned(),
        record_kind,
        record_id,
        amount: Some(amount),
        loan_type: None,
    };
    let loans = loans.loans.iter();
    let violations = penalties.violations.iter();
    let charges = damage.charges.iter();
    loans
        .map(|(id, code, amount)| PayslipSource {
            loan_type: LoanKind::of_line_code(code)
                .zip(types.get(id))
                .map(|(kind, of)| PayslipLoanType {
                    kind,
                    name_ar: of.name_ar.clone(),
                    name_en: of.name_en.clone(),
                }),
            ..source(code, PayslipSourceKind::Loan, *id, *amount)
        })
        .chain(violations.map(|(id, code, amount)| {
            let kind = PayslipSourceKind::Violation;
            source(code, kind, *id, *amount)
        }))
        .chain(charges.map(|(id, amount)| {
            let kind = PayslipSourceKind::CustodyCharge;
            source(custody::payroll::LINE_CODE, kind, *id, *amount)
        }))
        .collect()
}

/// The leave requests behind the leave lines of a payslip. One request alone has the amount of its line, several
/// share it (T-0278).
fn leave_sources(leaves: &[(&'static str, Uuid)], lines: &[PayLine]) -> Vec<PayslipSource> {
    let taken = |code: &str| -> i64 {
        let of_code = lines.iter().filter(|line| line.code == code);
        of_code.map(|line| line.amount).sum()
    };
    leaves
        .iter()
        .filter(|(code, _)| taken(code) > 0)
        .map(|&(code, id)| PayslipSource {
            code: code.to_owned(),
            record_kind: PayslipSourceKind::LeaveRequest,
            record_id: id,
            loan_type: None,
            amount: (leaves.iter().filter(|(other, _)| *other == code).count() == 1)
                .then(|| taken(code)),
        })
        .collect()
}

/// The open runs of months after `month_start`, row-locked by id, as a changed entry name locks them, for the
/// rest of the transaction (T-0203): none of them can be calculated or sent while a correction is made or taken back.
pub(crate) async fn lock_later_open(
    tx: &mut TenantTx,
    month_start: NaiveDate,
) -> Result<Vec<PayrollRun>, AppError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND period_start > $2 \
         AND status IN ('DRAFT', 'CALCULATED') ORDER BY id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(month_start)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list later open runs"))?;
    let mut runs = Vec::with_capacity(ids.len());
    for id in ids {
        let run = lock_status(tx, id).await?;
        if run.status.is_open() {
            runs.push(run);
        }
    }
    Ok(runs)
}

/// The free names of a run's entries by line code (T-0180). One code has one name; an entry saved
/// before the English name was known takes it from a later one.
pub(crate) fn free_names_of(entries: &[RunEntry]) -> HashMap<&str, (&str, Option<&str>)> {
    let mut names: HashMap<&str, (&str, Option<&str>)> = HashMap::new();
    for entry in entries {
        if let Some(name_ar) = entry.name_ar.as_deref() {
            let name = names.entry(&entry.code).or_insert((name_ar, None));
            name.1 = name.1.or(entry.name_en.as_deref());
        }
    }
    names
}

/// Freezes the free names on the payslip lines: a later change of a name never changes them. One that reads like a line of the
/// system says that it was typed by hand ([`entry_names::on_a_line`]).
pub(crate) fn name_lines(lines: &mut [PayLine], names: &HashMap<&str, (&str, Option<&str>)>) {
    for line in lines {
        if let Some((name_ar, name_en)) = names.get(line.code.as_str()) {
            line.name_ar = Some(entry_names::on_a_line(name_ar, true));
            line.name_en = name_en.map(|name| entry_names::on_a_line(name, false));
        }
    }
}

// --- review / lock ------------------------------------------------------------------------------

/// [`review_with`] without a word about pay that may be given twice.
pub async fn review(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
) -> Result<PayrollRun, AppError> {
    review_with(module, caller, meta, run_id, Accepts::default()).await
}

/// What whoever sends a run saw and found right: the marks of what would stop it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Accepts<'a> {
    /// Who may be paid twice ([`attendance_month::repeats_check`]).
    pub repeats: Option<&'a str>,
    /// Who is paid without attendance, as his sheet is not confirmed (T-0288 S2d).
    pub unconfirmed: Option<&'a str>,
}

/// Needs `payroll.run.manage` (and the approvals submit permission). 409 unless CALCULATED; 409 `run:
/// ATTENDANCE_NOT_CONFIRMED` while the attendance sheet is open and 409 `run: ATTENDANCE_CHANGED` when it is
/// not the one the run used ([`attendance_month::gate`], T-0149); 409
/// `run: ENTRIES_CHANGED` while an entry changed after the calculation (T-0168). 409
/// `run: INPUTS_CHANGED` with one `employee:<code>` detail per reason when anything else the
/// calculation reads would change the pay now ([`crate::inputs`], T-0217): the run is then marked
/// `needs_recalculation`, and that is committed and audited. 409 `run: MAY_PAY_TWICE` while entries by hand
/// may pay what the attendance sheet pays too, unless HR accepts exactly that list (`accept_repeats` = its mark, audited). 409
/// `run: ATTENDANCE_NOT_CONFIRMED` too for a run that pays people of an open sheet without attendance, unless `accept_unconfirmed` is the
/// mark it was calculated with (T-0288 S2d, [`crate::unconfirmed`]). 409
/// `run: SENDING_STOPPED` with one `employee:<code>` detail per reason of [`crate::sending`] (T-0229). Moves
/// the run to REVIEWED and submits the approvals request (`payroll_run`, entity = the run) in ONE
/// transaction. Audited. A change saved while this works starts it again; 409 `run: PAYROLL_BUSY` when
/// that happens [`CHECK_ATTEMPTS`] times (T-0223): nothing was done.
pub async fn review_with(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    accepts: Accepts<'_>,
) -> Result<PayrollRun, AppError> {
    for _ in 0..CHECK_ATTEMPTS {
        // Boxed: it holds a whole calculation.
        if let Some(run) = Box::pin(review_once(module, caller, meta, run_id, accepts)).await? {
            return Ok(run);
        }
    }
    Err(inputs_moving())
}

/// One attempt of [`review`]; None = something changed meanwhile, nothing of it was stored.
async fn review_once(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    accepts: Accepts<'_>,
) -> Result<Option<PayrollRun>, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::Prepare, run_id).await?;
    let run = lock_status(&mut tx, run_id).await?;
    if run.status != RunStatus::Calculated {
        return Err(conflict(
            "Only a calculated payroll run can be sent for approval.",
            "status",
            "NOT_CALCULATED",
        ));
    }
    crate::trial::refuse_sending(&run)?;
    let mark = audit::trail::mark(&mut tx).await?;
    let unconfirmed = attendance_month::gate(&mut tx, &run, accepts.unconfirmed).await?;
    // What only may have moved the pay is left to the second calculation below, which names the people.
    if run.recalculation == Some(Recalculation::Needed) {
        return Err(entries_changed());
    }
    let repeats_accepted =
        attendance_month::refuse_paying_twice(&mut tx, &run, accepts.repeats).await?;
    let changed = crate::inputs::changed_since_calculation(module, &mut tx, caller, &run).await?;
    if !changed.is_empty() {
        mark_stale(&mut tx, &run).await?;
        let employees: BTreeSet<&str> = changed.iter().map(|d| d.field.as_str()).collect();
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: RUN_OUT_OF_DATE,
                entity_type: "payroll_run",
                entity_id: Some(run_id),
                before: Some(json!({ "needs_recalculation": false })),
                after: Some(json!({
                    "needs_recalculation": true, "reason": "INPUTS_CHANGED",
                    "employees": employees.len(),
                })),
            },
        )
        .await?;
        tx.commit().await?;
        return Err(inputs_changed(
            "The pay of some employees changed after this run was calculated. Calculate it again, check it, then send it.",
            changed,
        ));
    }
    crate::sending::refuse_stopped(&mut tx, &run).await?;
    ensure_setup(&mut tx).await?;
    // What the approver reads (T-0185): the company's legal entity, never a person's name.
    let (_, entity_name_ar, entity_name_en) = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == run.legal_entity_id)
        .ok_or_else(AppError::internal)?;
    let mut facts = json!({
        "month": run.month,
        "legal_entity_name_ar": entity_name_ar,
        "legal_entity_name_en": entity_name_en,
        "employee_count": run.employee_count,
        "gross_total": run.gross_total.halalas(),
        "deduction_total": run.deduction_total.halalas(),
        "net_total": run.net_total.halalas(),
    });
    // T-0150: unpaid salaries of earlier months go with this run from here on, beside its totals.
    if let Some(earlier) = crate::carry::attach(&mut tx, caller, meta, &run).await? {
        facts["earlier_salary_people"] = json!(earlier.people);
        facts["earlier_salary_total"] = json!(earlier.amount);
    }
    // Somebody is deducted more than half of his wage, with a court decision: the approver is told (s538-1).
    let payslips = crate::payslips::payslips_of(&mut tx, run_id, None).await?;
    let (above, above_total) = crate::sending::above_half_of_run(&payslips);
    if above > 0 {
        facts["above_half_count"] = json!(above);
        facts["above_half_total"] = json!(above_total);
    }
    // The totals above are of everybody with a payslip. Whom the run pays, as they are when it is sent: always said, so a request
    // without the two is one sent before they were (T-0288).
    let (left_out_people, paid_net) =
        crate::exclusions::paid_by_run(&mut tx, run_id, &payslips).await?;
    facts["left_out_people"] = json!(left_out_people);
    facts["paid_net_total"] = json!(paid_net);
    // Additions to pay by hand outside the run are in none of the totals above (T-0280, q1017-5): the approver is told, also of
    // those of people the run leaves out. What was recorded too much is taken off nothing, so it is told apart (s3m4-1).
    let (due, excess): (Vec<i64>, Vec<i64>) = payslips
        .iter()
        .map(|slip| OutsideSum::of(&slip.facts.outside_run))
        .map(|sum| (sum.due, sum.excess))
        .unzip();
    for (people, total, mut amounts) in [
        ("outside_run_people", "outside_run_total", due),
        ("outside_run_excess_people", "outside_run_excess", excess),
    ] {
        amounts.retain(|amount| *amount > 0);
        if !amounts.is_empty() {
            facts[people] = json!(amounts.len());
            facts[total] = json!(amounts.iter().sum::<i64>());
        }
    }
    // A whole sheet was left out of this run: the approver is told how much attendance he passes over (T-0288 S2c).
    let used = attendance_month::used_by_run(&mut tx, run_id).await?;
    let sheets: BTreeSet<_> = used.sheets.keys().copied().collect();
    let crew: Vec<Uuid> = payslips.iter().map(|one| one.employee_id).collect();
    let time = &module.attendance;
    let left_out = attendance::sheet::left_out_punches(time, &mut tx, &sheets, &crew).await?;
    if !left_out.is_empty() {
        let people: i64 = left_out.values().map(|one| one.people).sum();
        let days: i64 = left_out.values().map(|one| one.days).sum();
        facts["attendance_left_out_people"] = json!(people);
        facts["attendance_left_out_days"] = json!(days);
    }
    // People of sheets nobody confirmed are paid without attendance (T-0288 S2d).
    let without =
        crate::unconfirmed::told_to_approver(&mut tx, &payslips, unconfirmed.as_ref()).await?;
    if let Some((people, sheets, overtime)) = without {
        facts["attendance_unconfirmed_people"] = json!(people);
        facts["attendance_unconfirmed_sheets"] = json!(sheets);
        facts["attendance_unconfirmed_overtime_minutes"] = json!(overtime);
    }
    // For who may not open the run, or approves from the list of requests (q1132-5): how many, never who or how much.
    let raises = crate::salary_kinds::left_unpaid_count(&mut tx, &run).await?;
    if raises > 0 {
        facts["raises_without_past_count"] = json!(raises);
    }
    let engine = &module.attendance.approvals;
    let request = SubmitInput {
        request_type_code: APPROVAL_TYPE_CODE.to_owned(),
        subject_ref: None,
        entity_ref: Some(run_id),
        facts: Some(facts),
    };
    // T-0250 S3: the approvers of the run's own pay group; without them the company's payroll approval path.
    let group = run.pay_group_id;
    let approval = if crate::pay_group_people::has_own_approval(&mut tx, group).await? {
        approvals::requests::submit_in_bound(engine, &mut tx, caller, meta, &request, group).await?
    } else {
        approvals::requests::submit_in(engine, &mut tx, caller, meta, &request).await?
    };
    sqlx::query(
        "UPDATE payroll_runs SET status = 'REVIEWED', approval_request_id = $3, reviewed_at = now() \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(approval.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("mark run reviewed"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RUN_REVIEWED,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: Some(json!({ "status": run.status })),
            after: Some(json!({
                "status": RunStatus::Reviewed, "approval_request_id": approval.id,
                "net_total": run.net_total, "accept_repeats": repeats_accepted,
                "attendance_unconfirmed_people": unconfirmed.as_ref().map(|one| one.people.len()),
                "attendance_unconfirmed_sheets": unconfirmed.as_ref().map(|one| one.sheets),
            })),
        },
    )
    .await?;
    let updated = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::internal)?;
    // The last statement before the commit: a change that landed during the check was not read.
    if crate::inputs::pay_moved_since(&mut tx, &mark, &run).await? {
        tx.rollback().await?;
        return Ok(None);
    }
    tx.commit().await?;
    Ok(Some(updated))
}

/// Needs `payroll.run.lock`. 409 unless APPROVED. The manual confirmation (CONSTRAINTS: payroll
/// confirmation stays a human click). 409 `run: ATTENDANCE_CHANGED` when an attendance sheet the run used
/// is no longer the confirmed one (T-0149), and 409 `run: INPUTS_CHANGED` with one `employee:<code>` detail per
/// reason when the pay would be different now (T-0219, the check of [`review`]), and 409 `run: DEDUCTIONS_OVER_HALF` when a
/// court decision it was sent with was ended (T-0229): the run goes back to
/// CALCULATED with `needs_recalculation` and keeps the payslips the approver saw; HR calculates it,
/// sends it as a new request, and it is locked after the new approval. Audited. A change saved while
/// this works: as for [`review`], so no run is locked with pay that was out of date at that moment.
pub async fn lock(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
) -> Result<PayrollRun, AppError> {
    for _ in 0..CHECK_ATTEMPTS {
        // Boxed: it holds a whole calculation.
        if let Some(run) = Box::pin(lock_once(module, caller, meta, run_id)).await? {
            return Ok(run);
        }
    }
    Err(inputs_moving())
}

/// One attempt of [`lock`]; None = something changed meanwhile, nothing of it was stored.
async fn lock_once(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
) -> Result<Option<PayrollRun>, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::Lock, run_id).await?;
    let run = lock_status(&mut tx, run_id).await?;
    if run.status != RunStatus::Approved {
        return Err(conflict(
            "Only an approved payroll run can be locked.",
            "status",
            "NOT_APPROVED",
        ));
    }
    crate::trial::refuse_lock(&mut tx, &run).await?;
    // Checked under the run's row lock (taken above), which every loan change of this month also meets
    // (T-0164, `time_locks::LockedMonths`): no loan change can slip in before the commit. The other
    // inputs take no lock; the last look below finds what was saved meanwhile (T-0223).
    // A charge this run holds is locked first: a waiver waits, or was saved before the count (T-0154).
    custody::payroll::lock_held(&mut tx, run_id).await?;
    let mark = audit::trail::mark(&mut tx).await?;
    let refusal = if run.needs_recalculation {
        // T-0168: only a run approved before migration 0037 can be in this state.
        Some(entries_changed())
    } else if let Some(moved) = attendance_month::moved_since_sent(&mut tx, &run).await? {
        Some(moved)
    } else {
        let changed =
            crate::inputs::changed_since_calculation(module, &mut tx, caller, &run).await?;
        if changed.is_empty() {
            // A court decision was ended after the run was sent (T-0229).
            crate::sending::over_half_at_the_lock(&mut tx, &run).await?
        } else {
            Some(inputs_changed(
                "The pay of some employees changed after this run was calculated. The run is back to CALCULATED: calculate it again, send it for approval, then lock it.",
                changed,
            ))
        }
    };
    if let Some(refused) = refusal {
        // The run goes back to CALCULATED (as after a rejected approval) so it can be
        // recalculated and sent again; the refusal itself is committed and audited.
        let reason = refused
            .details
            .first()
            .map_or("CHANGED", |d| d.code.as_str())
            .to_owned();
        let employees: BTreeSet<&str> = refused
            .details
            .iter()
            .map(|d| d.field.as_str())
            .filter(|field| field.starts_with("employee:"))
            .collect();
        sqlx::query(
            "UPDATE payroll_runs SET status = 'CALCULATED', approved_at = NULL, \
             needs_recalculation = true WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("reopen run"))?;
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: RUN_REOPENED,
                entity_type: "payroll_run",
                entity_id: Some(run_id),
                before: Some(json!({ "status": run.status })),
                after: Some(json!({
                    "status": RunStatus::Calculated, "reason": reason,
                    "employees": employees.len(),
                })),
            },
        )
        .await?;
        tx.commit().await?;
        return Err(refused);
    }
    let settings = crate::pay_group_settings::at_lock(&mut tx, &run, module.today()).await?;
    sqlx::query(
        "UPDATE payroll_runs SET status = 'LOCKED', locked_at = now(), locked_by_membership_id = $3, pay_date = $4, \
           payslips_shared_from = $5 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(caller.principal.membership_id)
    .bind(settings.pay_date)
    .bind(settings.shared_from)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("lock run"))?;
    crate::unconfirmed::locked(module, &mut tx, &run).await?;
    crate::entry_file_record::forget_rows(&mut tx, run_id).await?;
    // The loan installments this run held are now deducted (T-0122).
    let installments = loans::payroll::confirm_run(&mut tx, run_id).await?;
    // The disciplinary penalties this run held are now deducted (T-0124).
    let penalties = discipline::payroll::confirm_run(&mut tx, run_id).await?;
    // The custody charges this run held are now deducted (T-0154).
    let custody_charges = custody::payroll::confirm_run(&mut tx, run_id).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RUN_LOCKED,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: Some(json!({ "status": run.status })),
            after: Some(json!({
                "status": RunStatus::Locked, "net_total": run.net_total,
                "loan_installments_deducted": installments,
                "disciplinary_penalties_deducted": penalties,
                "custody_charges_deducted": custody_charges,
            })),
        },
    )
    .await?;
    crate::pay_group_settings::tell_employees(&mut tx, &run, &settings).await?;
    crate::attendance_difference::notify(&mut tx, run_id, module.today()).await?;
    let updated = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::internal)?;
    crate::payments::announce_locked(&mut tx, &updated).await?;
    // The last statement before the commit: a change that landed during the check was not read.
    if crate::inputs::pay_moved_since(&mut tx, &mark, &run).await? {
        tx.rollback().await?;
        return Ok(None);
    }
    tx.commit().await?;
    Ok(Some(updated))
}

/// PAYSLIP_AVAILABLE to the own user of every employee with a payslip in the locked run (T-0130).
/// No amount is part of the notification. `by_email` false: in the app only (T-0280).
pub(crate) async fn notify_payslips(
    tx: &mut TenantTx,
    run: &PayrollRun,
    by_email: bool,
) -> Result<(), AppError> {
    let payslips: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, employee_id FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list payslips to notify"))?;
    let employees: Vec<Uuid> = payslips.iter().map(|(_, employee)| *employee).collect();
    let memberships = people::directory::memberships_of(tx, &employees).await?;
    for (payslip_id, employee_id) in payslips {
        let Some(membership) = memberships.get(&employee_id) else {
            continue;
        };
        let notice = alerts::Notice::new(
            alerts::NotificationKind::PayslipAvailable,
            alerts::EntityType::Payslip,
            payslip_id,
        )
        .about(Some(employee_id))
        .with(alerts::NotificationParams {
            period: Some(run.month.clone()),
            run_id: Some(run.id),
            ..alerts::NotificationParams::default()
        })
        .by_email(by_email);
        alerts::notify(tx, &notice, &[*membership]).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: EntryKind) -> RunEntryInput {
        RunEntryInput {
            days: None,
            employee_id: Uuid::nil(),
            kind,
            code: Some("BONUS".to_owned()),
            name_ar: None,
            name_en: None,
            amount: Some(Money::from_halalas(100)),
            overtime_minutes: None,
            note: None,
            idempotency_key: None,
            consent_on: None,
            payment_way: None,
            reason: None,
        }
    }

    fn code(code: &str) -> EntryItem {
        EntryItem::Code(code.to_owned())
    }

    /// Of a company without names of its own.
    fn check_entry(input: &RunEntryInput) -> Result<EntryItem, AppError> {
        entry_problems(input, false).map_err(AppError::validation)
    }

    #[test]
    fn entries_are_checked_by_kind() {
        assert!(check_entry(&entry(EntryKind::Addition)).is_ok());
        let mut overtime = entry(EntryKind::Overtime);
        assert!(check_entry(&overtime).is_err());
        overtime.amount = None;
        overtime.overtime_minutes = Some(90);
        assert_eq!(check_entry(&overtime).unwrap(), code("OVERTIME"));
        let mut bad = entry(EntryKind::Deduction);
        bad.code = Some("advance".to_owned());
        bad.amount = Some(Money::from_halalas(0));
        let error = check_entry(&bad).unwrap_err();
        let fields: Vec<_> = error.details.iter().map(|d| d.field.as_str()).collect();
        assert_eq!(fields, vec!["code", "amount"]);
    }

    /// T-0198d: days instead of an amount, always with the reason.
    #[test]
    fn days_by_hand_need_a_note_and_nothing_else() {
        let in_days = |kind, days| RunEntryInput {
            code: None,
            amount: None,
            days: Some(days),
            note: Some("Worked on two rest days".to_owned()),
            ..entry(kind)
        };
        let problems = |input: &RunEntryInput| -> Vec<String> {
            check_entry(input)
                .unwrap_err()
                .details
                .iter()
                .map(|d| format!("{}:{}", d.field, d.code))
                .collect()
        };
        for (kind, fixed) in [
            (EntryKind::Addition, "WORK_DAYS_ADDED"),
            (EntryKind::Deduction, "WORK_DAYS_DEDUCTED"),
        ] {
            let mut input = in_days(kind, 2);
            assert_eq!(check_entry(&input).unwrap(), code(fixed));
            input.code = Some(fixed.to_owned());
            assert!(check_entry(&input).is_ok());
            // Never as an amount.
            input.days = None;
            input.amount = Some(Money::from_halalas(100));
            assert_eq!(problems(&input), ["code:RESERVED_CODE"]);
        }
        for days in [0, -1, 32] {
            assert_eq!(
                problems(&in_days(EntryKind::Addition, days)),
                ["days:OUT_OF_RANGE"]
            );
        }
        let mut all = in_days(EntryKind::Deduction, 1);
        all.code = Some("TRAFFIC_FINE".to_owned());
        all.name_ar = Some("اسم".to_owned());
        all.amount = Some(Money::from_halalas(100));
        all.note = Some("  ".to_owned());
        assert_eq!(
            problems(&all),
            [
                "code:NOT_ALLOWED",
                "name_ar:NOT_ALLOWED",
                "amount:NOT_ALLOWED",
                "note:REQUIRED"
            ]
        );
        let mut overtime = in_days(EntryKind::Overtime, 1);
        overtime.overtime_minutes = Some(60);
        assert_eq!(problems(&overtime), ["days:NOT_ALLOWED"]);
    }

    /// T-0229: the consent belongs to money paid too much before, and to one amount of it.
    #[test]
    fn a_consent_belongs_to_one_amount_of_one_kind() {
        let day = CivilDate::from_ymd(2026, 12, 1).unwrap();
        let mut input = entry(EntryKind::Deduction);
        input.consent_on = Some(day);
        let error = check_entry(&input).unwrap_err();
        assert_eq!(
            (
                error.details[0].field.as_str(),
                error.details[0].code.as_str()
            ),
            ("consent_on", "NOT_ALLOWED")
        );
        input.code = Some(PRIOR_OVERPAYMENT.to_owned());
        assert_eq!(check_entry(&input).unwrap(), code(PRIOR_OVERPAYMENT));
        let before = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        assert!(check_consent_date(Some(day), before).is_err());
        assert!(check_consent_date(Some(day), day.as_naive()).is_ok());

        let stored = RunEntry {
            id: Uuid::nil(),
            run_id: Uuid::nil(),
            employee_id: Uuid::nil(),
            kind: EntryKind::Deduction,
            code: PRIOR_OVERPAYMENT.to_owned(),
            name_ar: None,
            name_en: None,
            amount: Some(Money::from_halalas(100)),
            overtime_minutes: None,
            days: None,
            note: None,
            file_count: 0,
            unusable_file_count: 0,
            created_at: Timestamp::from_datetime(DateTime::UNIX_EPOCH),
            version: 1,
            consent_on: Some(day),
            payment_way: EntryPaymentWay::InRun,
            also_taken_by_system: None,
        };
        let note = RunEntryUpdate {
            note: Some("Signed on paper".to_owned()),
            ..RunEntryUpdate::default()
        };
        assert_eq!(changed(&stored, &note).consent_on, Some(day));
        let amount = RunEntryUpdate {
            amount: Some(Money::from_halalas(200)),
            ..RunEntryUpdate::default()
        };
        assert_eq!(changed(&stored, &amount).consent_on, None);
        let other = RunEntryUpdate {
            code: Some("PHONE_BILL".to_owned()),
            ..RunEntryUpdate::default()
        };
        assert_eq!(changed(&stored, &other).consent_on, None);
    }

    /// T-0167: the web form called the code optional, the server refused an empty one.
    #[test]
    fn an_entry_without_a_code_gets_the_other_code_of_its_kind() {
        for (kind, expected) in [
            (EntryKind::Addition, OTHER_ADDITION),
            (EntryKind::Deduction, OTHER_DEDUCTION),
        ] {
            for empty in [None, Some(String::new()), Some("   ".to_owned())] {
                let mut input = entry(kind);
                input.code = empty;
                // q398-1: "other" without a note says nothing.
                for note in [None, Some("  ".to_owned())] {
                    input.note = note;
                    let error = check_entry(&input).unwrap_err();
                    assert_eq!(error.details.len(), 1);
                    assert_eq!(error.details[0].field, "note");
                    assert_eq!(error.details[0].code, "REQUIRED");
                }
                input.note = Some("Keys".to_owned());
                assert_eq!(check_entry(&input).unwrap(), code(expected));
            }
            let mut named = entry(kind);
            named.code = Some("TRAFFIC_FINE".to_owned());
            assert_eq!(check_entry(&named).unwrap(), code("TRAFFIC_FINE"));
        }
        let mut overtime = entry(EntryKind::Overtime);
        overtime.code = None;
        overtime.amount = None;
        overtime.overtime_minutes = Some(60);
        assert_eq!(check_entry(&overtime).unwrap(), code("OVERTIME"));
        // The defaults are valid codes and none is a code the calculation writes.
        for code in [OTHER_ADDITION, OTHER_DEDUCTION] {
            assert!(crate::is_code(code));
            assert!(!entry_names::is_reserved_code(code));
        }
    }

    #[test]
    fn every_problem_of_an_entry_is_reported_at_once() {
        let mut input = entry(EntryKind::Deduction);
        input.code = None;
        input.name_ar = Some("تأخير".to_owned());
        input.amount = None;
        let error = check_entry(&input).unwrap_err();
        let found: Vec<_> = error
            .details
            .iter()
            .map(|d| (d.field.as_str(), d.code.as_str()))
            .collect();
        assert_eq!(
            found,
            [("name_ar", "RESERVED_NAME"), ("amount", "OUT_OF_RANGE")]
        );
    }

    #[test]
    fn lines_take_the_names_of_the_entries() {
        let named = |code: &str, name: Option<(&str, Option<&str>)>| RunEntry {
            id: Uuid::nil(),
            run_id: Uuid::nil(),
            employee_id: Uuid::nil(),
            kind: EntryKind::Deduction,
            code: code.to_owned(),
            name_ar: name.map(|(ar, _)| ar.to_owned()),
            name_en: name.and_then(|(_, en)| en).map(str::to_owned),
            amount: Some(Money::from_halalas(100)),
            overtime_minutes: None,
            days: None,
            note: None,
            file_count: 0,
            unusable_file_count: 0,
            created_at: Timestamp::from_datetime(DateTime::UNIX_EPOCH),
            version: 1,
            consent_on: None,
            payment_way: EntryPaymentWay::InRun,
            also_taken_by_system: None,
        };
        let entries = [
            named("NAME_1", Some(("عجز الصندوق", None))),
            named("NAME_1", Some(("عجز الصندوق", Some("Till shortage")))),
            named("TRAFFIC_FINE", None),
            named("NAME_2", Some(("الغياب", Some("Absence")))),
            named("NAME_3", Some(("GOSI", None))),
        ];
        let mut lines: Vec<PayLine> = serde_json::from_value(json!([
            { "code": "NAME_1", "kind": "DEDUCTION", "amount": 100, "quantity": null, "unit": null, "rate_bp": null },
            { "code": "TRAFFIC_FINE", "kind": "DEDUCTION", "amount": 100, "quantity": null, "unit": null, "rate_bp": null },
            { "code": "NAME_2", "kind": "DEDUCTION", "amount": 100, "quantity": null, "unit": null, "rate_bp": null },
            { "code": "NAME_3", "kind": "DEDUCTION", "amount": 100, "quantity": null, "unit": null, "rate_bp": null },
        ]))
        .unwrap();
        let unnamed = serde_json::to_value(&lines[1]).unwrap();
        name_lines(&mut lines, &free_names_of(&entries));
        assert_eq!(lines[0].name_ar.as_deref(), Some("عجز الصندوق"));
        assert_eq!(lines[0].name_en.as_deref(), Some("Till shortage"));
        // A line without a free name is stored exactly as before T-0180.
        assert_eq!(serde_json::to_value(&lines[1]).unwrap(), unnamed);
        assert!(unnamed.get("name_ar").is_none());
        // T-0280 S3l: never the same words as the line of the system.
        assert_eq!(lines[2].name_ar.as_deref(), Some("الغياب (يدوي)"));
        assert_eq!(lines[2].name_en.as_deref(), Some("Absence (manual)"));
        assert_eq!(lines[3].name_ar.as_deref(), Some("GOSI (يدوي)"));
        assert_eq!(lines[3].name_en, None);
    }

    #[test]
    fn only_draft_and_calculated_runs_are_open() {
        assert!(RunStatus::Draft.is_open());
        assert!(RunStatus::Calculated.is_open());
        assert!(!RunStatus::Reviewed.is_open());
        assert!(!RunStatus::Approved.is_open());
        assert!(!RunStatus::Locked.is_open());
    }
}
