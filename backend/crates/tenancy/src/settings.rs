//! Typed company settings (spec platform-core §7, UX 02 §4). The key list, types, defaults and
//! allowed values live HERE (table `tenant_settings` stores only values that differ from the
//! default; a missing row means "default"). Restoring the default deletes the row.
//!
//! Decisions (card T-0092): week days are ISO numbers 1 = Monday … 7 = Sunday; defaults follow the
//! Saudi working week (Sunday start, Friday + Saturday weekend, 48 h/week, Labor Law art. 98);
//! session timeouts and MFA defaults come from spec §5.

use std::collections::{BTreeMap, HashSet};

use access::{AccessDenied, Caller, Permission, Target};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::{Database, TenantTx};
use kernel::{AppError, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{COMPANY_UPDATE, SETTINGS_READ, SETTINGS_UPDATE, field_error, query_failed};

/// Audit action of a settings change (one event per changed key).
pub const SETTING_UPDATE: Action = Action::new("tenancy.setting.update");

/// Audit action of a change to a [`SettingGroup::Security`] key (session timeouts, MFA policy,
/// password length): a security alert (`security_alert` category, spec §9; orch decision on
/// PR #180 N4). Replaces [`SETTING_UPDATE`] for those keys — one event per changed key.
pub const SECURITY_SETTING_UPDATE: Action = Action::new("security_alert.setting.update");

/// Session bounds of spec platform-core §13 G4: idle 5–60 minutes, absolute 1–24 hours.
pub const SESSION_IDLE_MINUTES_RANGE: (i64, i64) = (5, 60);
pub const SESSION_ABSOLUTE_MINUTES_RANGE: (i64, i64) = (60, 1440);

/// UI group of a setting (UX 02 §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettingGroup {
    General,
    Dates,
    WorkDays,
    Security,
    Leave,
    Today,
    Payroll,
    /// Proactive alerts (card T-0130).
    Alerts,
    /// Disciplinary procedure (card T-0142).
    Discipline,
    /// Attendance rules (card T-0146: the late-deduction keys moved here from PAYROLL; key names
    /// are unchanged).
    Attendance,
    /// The settings-hub setup checklist (card T-0146).
    Setup,
    /// The company loan policy (card T-0154, spec 13 §9).
    Loans,
    /// Values with their own endpoint and permission, not listed here: the company profile
    /// (company-profile endpoint) and the notice e-mail keys (`alerts.email.*`, T-0173).
    #[serde(skip)]
    Company,
}

/// JSON shape of a setting value (`tenant_settings.value_type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ValueType {
    String,
    Integer,
    Boolean,
    StringList,
    IntegerList,
}

impl ValueType {
    fn db_name(self) -> &'static str {
        match self {
            ValueType::String => "string",
            ValueType::Integer => "integer",
            ValueType::Boolean => "boolean",
            ValueType::StringList => "string_list",
            ValueType::IntegerList => "integer_list",
        }
    }
}

/// One known setting.
#[derive(Debug, Clone, Copy)]
pub struct SettingDef {
    pub key: &'static str,
    pub group: SettingGroup,
    pub value_type: ValueType,
    default: fn() -> Value,
    /// `Err(code)` when the value is not allowed (codes: INVALID_VALUE, OUT_OF_RANGE, DUPLICATE).
    check: fn(&Value) -> Result<(), &'static str>,
}

impl SettingDef {
    pub fn default_value(&self) -> Value {
        (self.default)()
    }

    pub fn check(&self, value: &Value) -> Result<(), &'static str> {
        (self.check)(value)
    }
}

pub const TIMEZONE: &str = "general.timezone";
pub const CURRENCY: &str = "general.currency";
pub const DEFAULT_LANGUAGE: &str = "general.default_language";
pub const CALENDAR_DISPLAY: &str = "display.calendar";
pub const DIGITS: &str = "display.digits";
pub const WEEK_START: &str = "work.week_start";
pub const WEEKEND_DAYS: &str = "work.weekend_days";
pub const WEEKLY_HOURS: &str = "work.weekly_hours";
pub const SESSION_IDLE_MINUTES: &str = "security.session_idle_minutes";
pub const SESSION_ABSOLUTE_MINUTES: &str = "security.session_absolute_minutes";
pub const MFA_POLICY: &str = "security.mfa_policy";
pub const PASSWORD_MIN_LENGTH: &str = "security.password_min_length";
/// Most annual-leave days carried into the next service year (card T-0118b); above it is forfeited.
pub const ANNUAL_CARRY_OVER_MAX_DAYS: &str = "leave.annual_carry_over_max_days";
/// 0 (nothing carried) to 366 days.
pub const ANNUAL_CARRY_OVER_MAX_DAYS_RANGE: (i64, i64) = (0, 366);
/// What an annual-leave request may use (T-0252 S2): `ACCRUED` (default) or `FULL_YEAR`. See [`AnnualAvailability`].
pub const ANNUAL_AVAILABILITY: &str = "leave.annual_availability";
/// How the leave years of an ACCRUAL balance are cut (T-0252 S3): `JOINING_DATE` (default, the service year),
/// `CALENDAR` or `CUSTOM` (from [`BALANCE_YEAR_START`]). An employee may have his own (leave crate).
pub const BALANCE_YEAR: &str = "leave.balance_year";
/// The first day of a `CUSTOM` leave year, `MM-DD` (February at most 28); default `01-01`.
pub const BALANCE_YEAR_START: &str = "leave.balance_year_start";
/// What happens at the end of a leave year (T-0252 S3): `CARRY_UP_TO` (default; up to
/// [`ANNUAL_CARRY_OVER_MAX_DAYS`]), `CARRY_ALL` or `RESET`.
pub const ANNUAL_YEAR_END: &str = "leave.annual_year_end";
/// How many days before today a leave request may start (T-0254 S1): `-1` = no limit (default), `0` = never before
/// today, up to 3650. A leave type may have its own value ([`REQUEST_WINDOW_NO_LIMIT`] too).
pub const LEAVE_REQUEST_MAX_PAST_DAYS: &str = "leave.request_max_past_days";
/// How many days after today a leave request may start (T-0254 S1): `-1` = no limit (default), 0 to 3650.
pub const LEAVE_REQUEST_MAX_FUTURE_DAYS: &str = "leave.request_max_future_days";
/// May leave be asked for half a day (T-0253)? `false` (default) = whole days only. With it on, a leave type that
/// allows it (`half_day_allowed`) takes a request for the first or the second half of one work day.
pub const LEAVE_HALF_DAY_ENABLED: &str = "leave.half_day_enabled";
/// Is the return from leave confirmed through an approval (T-0153)? `false` (default) = nobody confirms.
pub const LEAVE_RETURN_CONFIRMATION_REQUIRED: &str = "leave.return_confirmation_required";
/// After which leave types (T-0153): their codes, the annual leave by default. The company adds and takes away.
pub const LEAVE_RETURN_CONFIRMATION_TYPES: &str = "leave.return_confirmation_types";
/// More leave types than a company has.
const LEAVE_RETURN_CONFIRMATION_TYPES_MOST: usize = 100;
/// How many days after its last day the employee may still extend a leave or send its early return (T-0153).
pub const LEAVE_FOLLOW_UP_DAYS: &str = "leave.follow_up_days";
/// 0 to 30 days.
pub const LEAVE_FOLLOW_UP_DAYS_RANGE: (i64, i64) = (0, 30);
/// Do attendance and payroll read a half-day leave (T-0253 S2)? Until they do, [`LEAVE_HALF_DAY_ENABLED`] cannot be
/// switched on: the day sheet would take the whole day as leave and hide an absence in the other half. S2 sets this
/// to true in the change that makes attendance read the half.
pub const HALF_DAY_ATTENDANCE_READY: bool = false;
/// 400 on the value of [`LEAVE_HALF_DAY_ENABLED`] = true while [`HALF_DAY_ATTENDANCE_READY`] is false.
pub const HALF_DAY_NEEDS_S2: &str = "HALF_DAY_NEEDS_S2";
/// The value of both window keys that sets no limit.
pub const REQUEST_WINDOW_NO_LIMIT: i64 = -1;
/// The range of both window keys (and of a leave type's own values).
pub const REQUEST_WINDOW_DAYS_RANGE: (i64, i64) = (REQUEST_WINDOW_NO_LIMIT, 3650);
/// Show the birthdays of the week on the Today board (card T-0119); off by default (personal data).
pub const SHOW_BIRTHDAYS: &str = "today.show_birthdays";
/// How late minutes are deducted in payroll (card T-0121): `NONE` (default) or `MINUTE_RATE`
/// (the employee's minute wage × the late minutes above the monthly allowance).
pub const LATE_DEDUCTION: &str = "payroll.late_deduction";
/// Late minutes per month that are never deducted (card T-0121).
pub const LATE_ALLOWANCE_MINUTES: &str = "payroll.late_allowance_minutes";
/// 0 to 600 minutes a month.
pub const LATE_ALLOWANCE_MINUTES_RANGE: (i64, i64) = (0, 600);
/// How many hours a day has when the overtime hour is priced (T-0218): `EIGHT_OR_CONTRACT` (default)
/// or `CONTRACT`. See [`OvertimeDayRule`].
pub const OVERTIME_DAY_HOURS: &str = "payroll.overtime_day_hours";
/// Whether the whole formula of overtime can be written (T-0280 S3n): false (default), only what its hour is priced from. It
/// opens the writing alone: a formula that is in force stays when it is switched off.
pub const OVERTIME_WHOLE_FORMULA: &str = "payroll.overtime_whole_formula";
/// Days after a recorded salary payment before the employee who has not answered is reminded, once (T-0150).
pub const RECEIPT_REMINDER_DAYS: &str = "payroll.receipt_reminder_days";
/// 1 to 30 days.
pub const RECEIPT_REMINDER_DAYS_RANGE: (i64, i64) = (1, 30);
/// The minister's exemption from paying wages through a bank (Labor Law Art. 90, T-0229): its number and its date.
/// Without both, payroll does not offer cash. Empty by default.
pub const CASH_EXEMPTION_REFERENCE: &str = "payroll.cash_exemption_reference";
pub const CASH_EXEMPTION_DATE: &str = "payroll.cash_exemption_date";
pub const CASH_EXEMPTION_REFERENCE_MAX: usize = 120;
/// The company knows that the law asks for proof of every sick leave and chose to ask for less (T-0229). Until then
/// the sick leave type asks for an answer while it requires no paper.
pub const SICK_PAPER_LESS_CHOSEN: &str = "leave.sick_paper_less_chosen";
/// The last day the monthly attendance sheet judges (T-0149, spec ux/15 §8): `MONTH_END` (default)
/// or a day of the month; later days become differences of the next sheet. Owner question O1.
pub const SHEET_CLOSE_DAY: &str = "time.sheet_close_day";
pub const SHEET_CLOSE_DAYS: [&str; 10] = [
    "MONTH_END",
    "20",
    "21",
    "22",
    "23",
    "24",
    "25",
    "26",
    "27",
    "28",
];
/// Whether money may be taken back in a later salary for an attendance difference (T-0149):
/// `ONE_BY_ONE` (default: HR decides each one) or `OFF`. Owner question O2.
pub const ATTENDANCE_DIFFERENCE_RECOVERY: &str = "payroll.attendance_difference_recovery";
/// Where payroll takes attendance from (T-0149, spec ux/15 §8): `CONFIRMED_SHEET` (default: a run is not
/// sent before the sheet of its month is confirmed), `LIVE` (as it is at the calculation) or `NONE`.
pub const ATTENDANCE_SOURCE: &str = "payroll.attendance_source";
/// Early leave and short hours: `UNSET` (default: the company has not chosen, nothing is deducted),
/// `NONE` or `MINUTE_RATE`. Payroll follows both when it reads the sheet, never with the source LIVE.
pub const EARLY_LEAVE_DEDUCTION: &str = "payroll.early_leave_deduction";
pub const SHORT_HOURS_DEDUCTION: &str = "payroll.short_hours_deduction";
/// A missing punch: `UNSET` (default) or `NONE`. No deducting value until an official source allows
/// one (decision D8).
pub const MISSING_PUNCH_DEDUCTION: &str = "payroll.missing_punch_deduction";
/// Open exceptions when the sheet is confirmed: `WARN` (default) or `STOP`.
pub const SHEET_OPEN_EXCEPTIONS: &str = "time.sheet_open_exceptions";
/// The monthly sheet is confirmed through the company's approval chain (T-0244 S6): confirming sends it for
/// review, and pay reads it as confirmed only once the chain approved. `false` (default) = one confirmation,
/// as before.
pub const SHEET_REVIEW_BY_CHAIN: &str = "time.sheet_review_by_chain";
/// Late minutes of a day are rounded DOWN to this step (T-0157); 0 (default) = not rounded.
pub const LATE_ROUNDING_MINUTES: &str = "time.late_rounding_minutes";
pub const LATE_ROUNDING_STEPS: [i64; 4] = [0, 5, 10, 15];
/// Minutes of short absence a person may ask for in a month; 0 = no limit (T-0207).
pub const SHORT_ABSENCE_MONTH_MINUTES: &str = "time.short_absence_month_minutes";
pub const SHORT_ABSENCE_MONTH_MINUTES_RANGE: (i64, i64) = (0, 6_000);
/// Above that limit: the requester and the approver see it (`WARN`), or it cannot be sent (`STOP`).
pub const SHORT_ABSENCE_OVER_LIMIT: &str = "time.short_absence_over_limit";
/// Days a time-off balance earned by overtime can be used, from the day of the overtime (T-0237): one number
/// for the whole company, whatever overtime policy gave it.
pub const OVERTIME_TIME_OFF_VALID_DAYS: &str = "time.overtime_time_off_valid_days";
/// 1 to 365 days; default 90.
pub const OVERTIME_TIME_OFF_VALID_DAYS_RANGE: (i64, i64) = (1, 365);
/// Days before an expiry / contract end / probation end at which HR and the direct manager are
/// alerted (card T-0130): 1–5 distinct values, each 1–365; default 60, 30, 7.
pub const ALERT_LEAD_DAYS: &str = "alerts.lead_days";
pub const ALERT_LEAD_DAYS_RANGE: (i64, i64) = (1, 365);
pub const ALERT_LEAD_DAYS_MAX_COUNT: usize = 5;
/// Days after a custody handover with no acknowledgement before HR is alerted (T-0130).
pub const ALERT_CUSTODY_ACK_DAYS: &str = "alerts.custody_ack_days";
/// Days a request may wait after it was submitted before its approvers are reminded (T-0130).
pub const ALERT_APPROVAL_PENDING_DAYS: &str = "alerts.approval_pending_days";
/// Range of both day counts above.
pub const ALERT_WAIT_DAYS_RANGE: (i64, i64) = (1, 90);
/// The approver is reminded this many days before the time limit of his step (T-0206); 0 = off.
pub const APPROVAL_REMIND_BEFORE_DAYS: &str = "approvals.remind_before_days";
pub const APPROVAL_REMIND_BEFORE_DAYS_RANGE: (i64, i64) = (0, 14);
/// Daily-scan alert kinds the company switched off (T-0130, orch addition); default none.
pub const ALERT_DISABLED_KINDS: &str = "alerts.disabled_kinds";
/// The kinds that may be switched off: the daily-scan alerts only.
pub const ALERT_SWITCHABLE_KINDS: [&str; 5] = [
    "DOCUMENT_EXPIRING",
    "CONTRACT_ENDING",
    "PROBATION_ENDING",
    "CUSTODY_UNACKNOWLEDGED",
    "APPROVAL_PENDING_LONG",
];
/// Days the employee has to submit his written statement on a recorded violation before the
/// penalty may be approved without it (T-0142; Labour Law Art. 71). Default 5.
pub const DISCIPLINE_STATEMENT_WINDOW_DAYS: &str = "discipline.statement_window_days";
pub const DISCIPLINE_STATEMENT_WINDOW_DAYS_RANGE: (i64, i64) = (1, 30);
/// Days after its notice that a violation counts as an earlier one; then it has expired (T-0327). Labour Law Art. 68 allows
/// no more than 180. For the violations recorded from then on. Default 180.
pub const DISCIPLINE_VIOLATION_EXPIRY_DAYS: &str = "discipline.violation_expiry_days";
pub const DISCIPLINE_VIOLATION_EXPIRY_DAYS_RANGE: (i64, i64) = (1, 180);
/// HR gets a task to tell the employee of a recorded violation, instead of the notice the system sends him (T-0327). For the
/// violations recorded from then on. Default off.
pub const DISCIPLINE_TELL_BY_TASK: &str = "discipline.tell_by_task";
/// Days an employee has to object inside the company to a charge for a damaged or lost custody item, from
/// the day he was told, official holidays not counted (T-0154; rules R-DD-08). Never less than the 15
/// working days he has for the labour court (R-DD-03): the custody module takes the later day.
pub const CUSTODY_OBJECTION_DAYS: &str = "custody.objection_days";
pub const CUSTODY_OBJECTION_DAYS_RANGE: (i64, i64) = (15, 90);
/// Never switchable: a bank-account change is an anti-fraud alert.
pub const ALERT_NOT_SWITCHABLE_KINDS: [&str; 1] = ["BANK_ACCOUNT_CHANGED"];
/// The company's Ramadan dates (T-0144, R-WH-02): `YYYY-MM-DD/YYYY-MM-DD` civil ranges, at most
/// 40 days each, not overlapping, at most 20 entries. Reduced hours apply only to flagged employees.
pub const RAMADAN_RANGES: &str = "work.ramadan_ranges";
pub const RAMADAN_RANGES_MAX_COUNT: usize = 20;
/// Notify the affected employees when a roster is published (T-0144).
pub const NOTIFY_ON_PUBLISH: &str = "time.notify_on_publish";
/// Days the coordinates of a self-punch outside every fence are kept (T-0242, PDPL note §5, decision O3): 30–180,
/// default 180. A company may keep less, never more; a lowered value also shortens the rows already kept (next run of
/// the retention job). Part of the self-punch privacy notice: a change makes the notice show again.
pub const PUNCH_POSITION_RETENTION_DAYS: &str = "time.punch.position.retention_days";
pub const PUNCH_POSITION_RETENTION_DAYS_RANGE: (i64, i64) = (30, 180);
/// The employee's own check-in / check-out (T-0242 slice 2): off (default) refuses every self-punch SELF_PUNCH_OFF, so
/// nothing changes for a company on upgrade. Changed only with the shift manager's right ([`SHIFT_MANAGER_KEYS`]).
pub const SELF_PUNCH_ENABLED: &str = "time.self_punch.enabled";
/// The worst position accuracy a self-punch accepts, metres (T-0242 §3): 20–500, default 100. Worse is refused in the
/// restricted location modes and flagged in ANYWHERE.
pub const SELF_PUNCH_MAX_ACCURACY_M: &str = "time.self_punch.max_accuracy_m";
pub const SELF_PUNCH_MAX_ACCURACY_M_RANGE: (i64, i64) = (20, 500);
/// Punch reminders to the employee who checks in himself (T-0265), each in minutes, 0 (default) = this reminder is
/// off: before the shift starts; before the late grace ends while he has not checked in; before the shift ends while
/// he is still in; after the shift ends while he has not checked out.
pub const PUNCH_REMINDER_BEFORE_START_MINUTES: &str = "time.punch_reminder.before_start_minutes";
pub const PUNCH_REMINDER_BEFORE_LATE_MINUTES: &str = "time.punch_reminder.before_late_minutes";
pub const PUNCH_REMINDER_BEFORE_END_MINUTES: &str = "time.punch_reminder.before_end_minutes";
pub const PUNCH_REMINDER_AFTER_END_MINUTES: &str = "time.punch_reminder.after_end_minutes";
/// The four keys, in the order of [`PunchReminderMinutes`].
pub const PUNCH_REMINDER_KEYS: [&str; 4] = [
    PUNCH_REMINDER_BEFORE_START_MINUTES,
    PUNCH_REMINDER_BEFORE_LATE_MINUTES,
    PUNCH_REMINDER_BEFORE_END_MINUTES,
    PUNCH_REMINDER_AFTER_END_MINUTES,
];
pub const PUNCH_REMINDER_MINUTES_RANGE: (i64, i64) = (0, 120);
/// Device binding of the phone channel (T-0242 slice 3, §5): `OFF` (default) · `BLOCK_PUNCH` (an unbound phone may read and
/// ask, never punch) · `BLOCK_APP` (an unbound phone gets only its devices and the binding request). Web sessions are never
/// bound. Changed only with `time.device.manage` ([`DEVICE_MANAGER_KEYS`]).
pub const DEVICE_BINDING_MODE: &str = "time.device_binding.mode";
/// Where employees ask about their personal data (T-0242 §4: the privacy notice). Empty = not set.
pub const PRIVACY_CONTACT: &str = "privacy.contact";
/// The data protection officer's contact, if the company has one; empty hides the notice line.
pub const PRIVACY_DPO_CONTACT: &str = "privacy.dpo_contact";
/// Privacy contacts: at most this many characters.
pub const PRIVACY_CONTACT_MAX: usize = 200;
/// The setup checklist of the settings hub is hidden (card T-0146, spec 08 §3). Default false.
pub const SETUP_CHECKLIST_HIDDEN: &str = "setup.checklist_hidden";
pub const COMPANY_DISPLAY_NAME_AR: &str = "company.display_name_ar";
pub const COMPANY_DISPLAY_NAME_EN: &str = "company.display_name_en";
// Notice e-mails (card T-0173 S1). Group COMPANY: changed only through `PUT /v1/alerts/email/settings`
// (permission `alerts.email.manage`, alerts crate) with [`write_own_endpoint_keys`], never listed.
/// E-mails are sent at all (default off).
pub const EMAIL_ENABLED: &str = "alerts.email.enabled";
/// The notification kinds that also go by e-mail (default: every kind of [`EMAIL_KINDS`]).
pub const EMAIL_KIND_LIST: &str = "alerts.email.kinds";
/// Which server sends: `COMPANY` (its own SMTP account) or `PLATFORM` (refused while the environment
/// has no platform sender, orch Q1 2026-12-21: none is planned).
pub const EMAIL_TRANSPORT: &str = "alerts.email.transport";
/// Hour of the daily / weekly digest, Asia/Riyadh (default 7).
pub const EMAIL_DIGEST_HOUR: &str = "alerts.email.digest_hour";
pub const EMAIL_DIGEST_HOUR_RANGE: (i64, i64) = (0, 23);
/// Day of the weekly digest, 0 = Sunday … 6 = Saturday (default 0).
pub const EMAIL_WEEKLY_DAY: &str = "alerts.email.weekly_day";
pub const EMAIL_WEEKLY_DAY_RANGE: (i64, i64) = (0, 6);
/// The notification kinds that may go by e-mail (card T-0173 E3); any other stays in-app only.
pub const EMAIL_KINDS: [&str; 9] = [
    "APPROVAL_WAITING",
    "APPROVAL_REMINDER",
    "REQUEST_APPROVED",
    "REQUEST_REJECTED",
    "LETTER_READY",
    "PAYSLIP_AVAILABLE",
    "TASK_DUE_TODAY",
    "TASK_OVERDUE",
    "DOCUMENT_EXPIRING",
];
// The loan policy (card T-0154, spec 13 §9). Every default keeps the behaviour before T-0154; a
// change applies to new requests only.
/// Smallest loan, halalas (default 1 SAR).
pub const LOANS_MIN_AMOUNT: &str = "loans.min_amount";
/// Largest loan, halalas (default 10 million SAR).
pub const LOANS_MAX_AMOUNT: &str = "loans.max_amount";
/// The loan amount range (halalas) both amount keys accept.
pub const LOANS_AMOUNT_RANGE: (i64, i64) = (100, 1_000_000_000);
/// Largest loan as a multiple of the monthly contract wage; 0 = off (default).
pub const LOANS_MAX_WAGE_MULTIPLE: &str = "loans.max_wage_multiple";
pub const LOANS_MAX_WAGE_MULTIPLE_RANGE: (i64, i64) = (0, 25);
/// The wage [`LOANS_MAX_WAGE_MULTIPLE`] counts: FULL_WAGE (basic + housing + other allowances, default) or BASIC_WAGE. The
/// consent ([`LOANS_MAX_INSTALLMENT_PCT`]) always counts the full wage (T-0279 S4).
pub const LOANS_WAGE_BASIS: &str = "loans.wage_basis";
const BASIC_WAGE: &str = "BASIC_WAGE";
const FULL_WAGE: &str = "FULL_WAGE";
/// Most monthly instalments (default 120).
pub const LOANS_MAX_INSTALLMENTS: &str = "loans.max_installments";
pub const LOANS_MAX_INSTALLMENTS_RANGE: (i64, i64) = (1, 120);
/// Months of service before a loan may be requested (default 0).
pub const LOANS_MIN_SERVICE_MONTHS: &str = "loans.min_service_months";
pub const LOANS_MIN_SERVICE_MONTHS_RANGE: (i64, i64) = (0, 120);
/// No new loan while one is awaiting approval, awaiting payout or repaying (default off).
pub const LOANS_ONE_ACTIVE: &str = "loans.one_active";
/// Share of the monthly wage all loans of an employee may take in a month without his consent, in percent.
/// Above 10 it changes nothing: Art. 92 asks for the consent from there on (T-0228). Default 10.
pub const LOANS_MAX_INSTALLMENT_PCT: &str = "loans.max_installment_pct";
pub const LOANS_MAX_INSTALLMENT_PCT_RANGE: (i64, i64) = (1, 100);
/// No loan during probation (default off).
pub const LOANS_BLOCK_ON_PROBATION: &str = "loans.block_on_probation";
/// Postponed instalments per loan and calendar year (default 2).
pub const LOANS_MAX_POSTPONES_PER_YEAR: &str = "loans.max_postpones_per_year";
pub const LOANS_MAX_POSTPONES_PER_YEAR_RANGE: (i64, i64) = (0, 12);
/// Salary advances may be requested (default on).
pub const LOANS_ADVANCE_ENABLED: &str = "loans.advance_enabled";

fn boolean(value: &Value) -> Result<(), &'static str> {
    if value.is_boolean() {
        Ok(())
    } else {
        Err("INVALID_VALUE")
    }
}

fn check_exemption_reference(value: &Value) -> Result<(), &'static str> {
    let text = value.as_str().ok_or("INVALID_VALUE")?;
    if text.chars().count() > CASH_EXEMPTION_REFERENCE_MAX {
        return Err("OUT_OF_RANGE");
    }
    if text.trim() != text || text.chars().any(char::is_control) {
        return Err("INVALID_VALUE");
    }
    Ok(())
}

/// `YYYY-MM-DD`, or empty.
fn check_date_or_empty(value: &Value) -> Result<(), &'static str> {
    let text = value.as_str().ok_or("INVALID_VALUE")?;
    if text.is_empty() || text.parse::<kernel::CivilDate>().is_ok() {
        Ok(())
    } else {
        Err("INVALID_VALUE")
    }
}

/// Every known setting, in display order.
/// Tasks (T-0148, spec 11 §5): days before the due date of the "due soon" reminder (0 = none).
pub const TASKS_REMIND_BEFORE_DAYS: &str = "tasks.remind_before_days";
pub const TASKS_REMIND_BEFORE_DAYS_RANGE: (i64, i64) = (0, 7);
/// Tasks: the overdue reminder repeats every N days after day 1.
pub const TASKS_OVERDUE_REPEAT_DAYS: &str = "tasks.overdue_repeat_days";
pub const TASKS_OVERDUE_REPEAT_DAYS_RANGE: (i64, i64) = (1, 14);
/// Tasks: overdue days before the escalation (0 = off).
pub const TASKS_ESCALATE_AFTER_DAYS: &str = "tasks.escalate_after_days";
pub const TASKS_ESCALATE_AFTER_DAYS_RANGE: (i64, i64) = (0, 30);
/// Tasks: a repeating task's next occurrence is created this many days before its due date.
pub const TASKS_REPEAT_LEAD_DAYS: &str = "tasks.repeat_lead_days";
pub const TASKS_REPEAT_LEAD_DAYS_RANGE: (i64, i64) = (0, 30);

/// A slice on purpose: its length is never written by hand, so two branches that each add a setting
/// merge to a list that still compiles.
pub const SETTINGS: &[SettingDef] = &[
    SettingDef {
        key: TIMEZONE,
        group: SettingGroup::General,
        value_type: ValueType::String,
        default: || json!("Asia/Riyadh"),
        check: check_timezone,
    },
    SettingDef {
        key: CURRENCY,
        group: SettingGroup::General,
        value_type: ValueType::String,
        default: || json!("SAR"),
        check: |v| one_of(v, &["SAR"]),
    },
    SettingDef {
        key: DEFAULT_LANGUAGE,
        group: SettingGroup::General,
        value_type: ValueType::String,
        default: || json!("ar"),
        check: |v| one_of(v, &["ar", "en"]),
    },
    SettingDef {
        key: CALENDAR_DISPLAY,
        group: SettingGroup::Dates,
        value_type: ValueType::String,
        default: || json!("BOTH"),
        check: |v| one_of(v, &["HIJRI_FIRST", "GREGORIAN_FIRST", "BOTH"]),
    },
    SettingDef {
        key: DIGITS,
        group: SettingGroup::Dates,
        value_type: ValueType::String,
        default: || json!("WESTERN"),
        check: |v| one_of(v, &["WESTERN", "ARABIC_INDIC"]),
    },
    SettingDef {
        key: WEEK_START,
        group: SettingGroup::WorkDays,
        value_type: ValueType::Integer,
        default: || json!(7),
        check: |v| int_in(v, 1, 7),
    },
    SettingDef {
        key: WEEKEND_DAYS,
        group: SettingGroup::WorkDays,
        value_type: ValueType::IntegerList,
        default: || json!([5, 6]),
        check: check_weekend_days,
    },
    SettingDef {
        key: WEEKLY_HOURS,
        group: SettingGroup::WorkDays,
        value_type: ValueType::Integer,
        default: || json!(48),
        check: |v| int_in(v, 1, 48),
    },
    SettingDef {
        key: SESSION_IDLE_MINUTES,
        group: SettingGroup::Security,
        value_type: ValueType::Integer,
        default: || json!(30),
        check: |v| {
            let (min, max) = SESSION_IDLE_MINUTES_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: SESSION_ABSOLUTE_MINUTES,
        group: SettingGroup::Security,
        value_type: ValueType::Integer,
        default: || json!(720),
        check: |v| {
            let (min, max) = SESSION_ABSOLUTE_MINUTES_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: MFA_POLICY,
        group: SettingGroup::Security,
        value_type: ValueType::String,
        default: || json!("ADMINS"),
        check: |v| one_of(v, &["ADMINS", "ALL_USERS"]),
    },
    SettingDef {
        key: PASSWORD_MIN_LENGTH,
        group: SettingGroup::Security,
        value_type: ValueType::Integer,
        default: || json!(12),
        check: |v| int_in(v, 12, 128),
    },
    SettingDef {
        key: ANNUAL_CARRY_OVER_MAX_DAYS,
        group: SettingGroup::Leave,
        value_type: ValueType::Integer,
        default: || json!(30),
        check: |v| {
            let (min, max) = ANNUAL_CARRY_OVER_MAX_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: SHOW_BIRTHDAYS,
        group: SettingGroup::Today,
        value_type: ValueType::Boolean,
        default: || json!(false),
        check: |v| {
            if v.is_boolean() {
                Ok(())
            } else {
                Err("INVALID_VALUE")
            }
        },
    },
    SettingDef {
        key: LATE_DEDUCTION,
        group: SettingGroup::Attendance,
        value_type: ValueType::String,
        default: || json!("NONE"),
        check: |v| one_of(v, &["NONE", "MINUTE_RATE"]),
    },
    SettingDef {
        key: LATE_ALLOWANCE_MINUTES,
        group: SettingGroup::Attendance,
        value_type: ValueType::Integer,
        default: || json!(0),
        check: |v| {
            let (min, max) = LATE_ALLOWANCE_MINUTES_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: OVERTIME_DAY_HOURS,
        group: SettingGroup::Payroll,
        value_type: ValueType::String,
        default: || json!(OvertimeDayRule::EightOrContract.code()),
        check: |v| {
            one_of(
                v,
                &[
                    OvertimeDayRule::EightOrContract.code(),
                    OvertimeDayRule::Contract.code(),
                ],
            )
        },
    },
    SettingDef {
        key: OVERTIME_WHOLE_FORMULA,
        group: SettingGroup::Payroll,
        value_type: ValueType::Boolean,
        default: || json!(false),
        check: boolean,
    },
    SettingDef {
        key: RECEIPT_REMINDER_DAYS,
        group: SettingGroup::Payroll,
        value_type: ValueType::Integer,
        default: || json!(3),
        check: |v| {
            let (min, max) = RECEIPT_REMINDER_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: CASH_EXEMPTION_REFERENCE,
        group: SettingGroup::Payroll,
        value_type: ValueType::String,
        default: || json!(""),
        check: check_exemption_reference,
    },
    SettingDef {
        key: CASH_EXEMPTION_DATE,
        group: SettingGroup::Payroll,
        value_type: ValueType::String,
        default: || json!(""),
        check: check_date_or_empty,
    },
    SettingDef {
        key: SICK_PAPER_LESS_CHOSEN,
        group: SettingGroup::Leave,
        value_type: ValueType::Boolean,
        default: || json!(false),
        check: boolean,
    },
    SettingDef {
        key: BALANCE_YEAR,
        group: SettingGroup::Leave,
        value_type: ValueType::String,
        default: || json!("JOINING_DATE"),
        check: |v| one_of(v, &["JOINING_DATE", "CALENDAR", "CUSTOM"]),
    },
    SettingDef {
        key: BALANCE_YEAR_START,
        group: SettingGroup::Leave,
        value_type: ValueType::String,
        default: || json!("01-01"),
        check: |v| match v.as_str().and_then(month_day) {
            Some(_) => Ok(()),
            None => Err("INVALID_VALUE"),
        },
    },
    SettingDef {
        key: ANNUAL_YEAR_END,
        group: SettingGroup::Leave,
        value_type: ValueType::String,
        default: || json!("CARRY_UP_TO"),
        check: |v| one_of(v, &["CARRY_UP_TO", "CARRY_ALL", "RESET"]),
    },
    SettingDef {
        key: ANNUAL_AVAILABILITY,
        group: SettingGroup::Leave,
        value_type: ValueType::String,
        default: || json!(AnnualAvailability::Accrued.code()),
        check: |v| {
            one_of(
                v,
                &[
                    AnnualAvailability::Accrued.code(),
                    AnnualAvailability::FullYear.code(),
                ],
            )
        },
    },
    SettingDef {
        key: LEAVE_REQUEST_MAX_PAST_DAYS,
        group: SettingGroup::Leave,
        value_type: ValueType::Integer,
        default: || json!(REQUEST_WINDOW_NO_LIMIT),
        check: |v| {
            let (min, max) = REQUEST_WINDOW_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: LEAVE_REQUEST_MAX_FUTURE_DAYS,
        group: SettingGroup::Leave,
        value_type: ValueType::Integer,
        default: || json!(REQUEST_WINDOW_NO_LIMIT),
        check: |v| {
            let (min, max) = REQUEST_WINDOW_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: LEAVE_HALF_DAY_ENABLED,
        group: SettingGroup::Leave,
        value_type: ValueType::Boolean,
        default: || json!(false),
        check: |v| {
            if v.is_boolean() {
                Ok(())
            } else {
                Err("INVALID_VALUE")
            }
        },
    },
    SettingDef {
        key: LEAVE_RETURN_CONFIRMATION_REQUIRED,
        group: SettingGroup::Leave,
        value_type: ValueType::Boolean,
        default: || json!(false),
        check: |v| {
            if v.is_boolean() {
                Ok(())
            } else {
                Err("INVALID_VALUE")
            }
        },
    },
    SettingDef {
        key: LEAVE_RETURN_CONFIRMATION_TYPES,
        group: SettingGroup::Leave,
        value_type: ValueType::StringList,
        default: || json!(["annual"]),
        check: check_leave_type_codes,
    },
    SettingDef {
        key: LEAVE_FOLLOW_UP_DAYS,
        group: SettingGroup::Leave,
        value_type: ValueType::Integer,
        default: || json!(2),
        check: |v| {
            let (min, max) = LEAVE_FOLLOW_UP_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: SHEET_CLOSE_DAY,
        group: SettingGroup::Attendance,
        value_type: ValueType::String,
        default: || json!("MONTH_END"),
        check: |v| one_of(v, &SHEET_CLOSE_DAYS),
    },
    SettingDef {
        key: ATTENDANCE_DIFFERENCE_RECOVERY,
        group: SettingGroup::Attendance,
        value_type: ValueType::String,
        default: || json!("ONE_BY_ONE"),
        check: |v| one_of(v, &["ONE_BY_ONE", "OFF"]),
    },
    SettingDef {
        key: ATTENDANCE_SOURCE,
        group: SettingGroup::Attendance,
        value_type: ValueType::String,
        default: || json!("CONFIRMED_SHEET"),
        check: |v| one_of(v, &["CONFIRMED_SHEET", "LIVE", "NONE"]),
    },
    SettingDef {
        key: EARLY_LEAVE_DEDUCTION,
        group: SettingGroup::Attendance,
        value_type: ValueType::String,
        default: || json!("UNSET"),
        check: |v| one_of(v, &["UNSET", "NONE", "MINUTE_RATE"]),
    },
    SettingDef {
        key: SHORT_HOURS_DEDUCTION,
        group: SettingGroup::Attendance,
        value_type: ValueType::String,
        default: || json!("UNSET"),
        check: |v| one_of(v, &["UNSET", "NONE", "MINUTE_RATE"]),
    },
    SettingDef {
        key: MISSING_PUNCH_DEDUCTION,
        group: SettingGroup::Attendance,
        value_type: ValueType::String,
        default: || json!("UNSET"),
        check: |v| one_of(v, &["UNSET", "NONE", "DAY_RATE"]),
    },
    SettingDef {
        key: SHEET_OPEN_EXCEPTIONS,
        group: SettingGroup::Attendance,
        value_type: ValueType::String,
        default: || json!("WARN"),
        check: |v| one_of(v, &["WARN", "STOP"]),
    },
    SettingDef {
        key: SHEET_REVIEW_BY_CHAIN,
        group: SettingGroup::Attendance,
        value_type: ValueType::Boolean,
        default: || json!(false),
        check: boolean,
    },
    SettingDef {
        key: LATE_ROUNDING_MINUTES,
        group: SettingGroup::Attendance,
        value_type: ValueType::Integer,
        default: || json!(0),
        check: |v| match v.as_i64() {
            Some(n) if LATE_ROUNDING_STEPS.contains(&n) => Ok(()),
            Some(_) => Err("OUT_OF_RANGE"),
            None => Err("INVALID_VALUE"),
        },
    },
    SettingDef {
        key: SHORT_ABSENCE_MONTH_MINUTES,
        group: SettingGroup::Attendance,
        value_type: ValueType::Integer,
        default: || json!(0),
        check: |v| {
            let (min, max) = SHORT_ABSENCE_MONTH_MINUTES_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: SHORT_ABSENCE_OVER_LIMIT,
        group: SettingGroup::Attendance,
        value_type: ValueType::String,
        default: || json!("WARN"),
        check: |v| one_of(v, &["WARN", "STOP"]),
    },
    SettingDef {
        key: OVERTIME_TIME_OFF_VALID_DAYS,
        group: SettingGroup::Attendance,
        value_type: ValueType::Integer,
        default: || json!(90),
        check: |v| {
            let (min, max) = OVERTIME_TIME_OFF_VALID_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: ALERT_LEAD_DAYS,
        group: SettingGroup::Alerts,
        value_type: ValueType::IntegerList,
        default: || json!([60, 30, 7]),
        check: check_lead_days,
    },
    SettingDef {
        key: ALERT_CUSTODY_ACK_DAYS,
        group: SettingGroup::Alerts,
        value_type: ValueType::Integer,
        default: || json!(3),
        check: |v| {
            let (min, max) = ALERT_WAIT_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: ALERT_APPROVAL_PENDING_DAYS,
        group: SettingGroup::Alerts,
        value_type: ValueType::Integer,
        default: || json!(3),
        check: |v| {
            let (min, max) = ALERT_WAIT_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: APPROVAL_REMIND_BEFORE_DAYS,
        group: SettingGroup::Alerts,
        value_type: ValueType::Integer,
        default: || json!(1),
        check: |v| {
            let (min, max) = APPROVAL_REMIND_BEFORE_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: ALERT_DISABLED_KINDS,
        group: SettingGroup::Alerts,
        value_type: ValueType::StringList,
        default: || json!([]),
        check: check_disabled_kinds,
    },
    SettingDef {
        key: TASKS_REMIND_BEFORE_DAYS,
        group: SettingGroup::Alerts,
        value_type: ValueType::Integer,
        default: || json!(1),
        check: |v| {
            let (min, max) = TASKS_REMIND_BEFORE_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: TASKS_OVERDUE_REPEAT_DAYS,
        group: SettingGroup::Alerts,
        value_type: ValueType::Integer,
        default: || json!(3),
        check: |v| {
            let (min, max) = TASKS_OVERDUE_REPEAT_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: TASKS_ESCALATE_AFTER_DAYS,
        group: SettingGroup::Alerts,
        value_type: ValueType::Integer,
        default: || json!(3),
        check: |v| {
            let (min, max) = TASKS_ESCALATE_AFTER_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: TASKS_REPEAT_LEAD_DAYS,
        group: SettingGroup::Alerts,
        value_type: ValueType::Integer,
        default: || json!(3),
        check: |v| {
            let (min, max) = TASKS_REPEAT_LEAD_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: DISCIPLINE_STATEMENT_WINDOW_DAYS,
        group: SettingGroup::Discipline,
        value_type: ValueType::Integer,
        default: || json!(5),
        check: |v| {
            let (min, max) = DISCIPLINE_STATEMENT_WINDOW_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: DISCIPLINE_VIOLATION_EXPIRY_DAYS,
        group: SettingGroup::Discipline,
        value_type: ValueType::Integer,
        default: || json!(180),
        check: |v| {
            let (min, max) = DISCIPLINE_VIOLATION_EXPIRY_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: DISCIPLINE_TELL_BY_TASK,
        group: SettingGroup::Discipline,
        value_type: ValueType::Boolean,
        default: || json!(false),
        check: boolean,
    },
    SettingDef {
        key: CUSTODY_OBJECTION_DAYS,
        group: SettingGroup::Discipline,
        value_type: ValueType::Integer,
        default: || json!(30),
        check: |v| {
            let (min, max) = CUSTODY_OBJECTION_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: RAMADAN_RANGES,
        group: SettingGroup::WorkDays,
        value_type: ValueType::StringList,
        default: || json!([]),
        check: check_ramadan_ranges,
    },
    SettingDef {
        key: NOTIFY_ON_PUBLISH,
        // Attendance rules (card T-0158, q377-10): changed with the shift manager's right.
        group: SettingGroup::Attendance,
        value_type: ValueType::Boolean,
        default: || json!(true),
        check: |v| {
            if v.is_boolean() {
                Ok(())
            } else {
                Err("INVALID_VALUE")
            }
        },
    },
    SettingDef {
        key: PUNCH_POSITION_RETENTION_DAYS,
        // Attendance rules: changed with the shift manager's right (card T-0242 §6).
        group: SettingGroup::Attendance,
        value_type: ValueType::Integer,
        default: || json!(180),
        check: |v| {
            let (min, max) = PUNCH_POSITION_RETENTION_DAYS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: SELF_PUNCH_ENABLED,
        // Attendance rules; only with the shift manager's right (card T-0242 §6).
        group: SettingGroup::Attendance,
        value_type: ValueType::Boolean,
        default: || json!(false),
        check: boolean,
    },
    SettingDef {
        key: SELF_PUNCH_MAX_ACCURACY_M,
        group: SettingGroup::Attendance,
        value_type: ValueType::Integer,
        default: || json!(100),
        check: |v| {
            let (min, max) = SELF_PUNCH_MAX_ACCURACY_M_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: PUNCH_REMINDER_BEFORE_START_MINUTES,
        group: SettingGroup::Attendance,
        value_type: ValueType::Integer,
        default: || json!(0),
        check: punch_reminder_minutes_check,
    },
    SettingDef {
        key: PUNCH_REMINDER_BEFORE_LATE_MINUTES,
        group: SettingGroup::Attendance,
        value_type: ValueType::Integer,
        default: || json!(0),
        check: punch_reminder_minutes_check,
    },
    SettingDef {
        key: PUNCH_REMINDER_BEFORE_END_MINUTES,
        group: SettingGroup::Attendance,
        value_type: ValueType::Integer,
        default: || json!(0),
        check: punch_reminder_minutes_check,
    },
    SettingDef {
        key: PUNCH_REMINDER_AFTER_END_MINUTES,
        group: SettingGroup::Attendance,
        value_type: ValueType::Integer,
        default: || json!(0),
        check: punch_reminder_minutes_check,
    },
    SettingDef {
        key: DEVICE_BINDING_MODE,
        // Attendance rules; only with the device manager's right (card T-0242 §6).
        group: SettingGroup::Attendance,
        value_type: ValueType::String,
        default: || json!(DeviceBindingMode::Off.code()),
        check: |v| {
            v.as_str()
                .and_then(DeviceBindingMode::from_code)
                .map(|_| ())
                .ok_or("INVALID_VALUE")
        },
    },
    SettingDef {
        key: PRIVACY_CONTACT,
        // The company-settings right (card T-0242 §6).
        group: SettingGroup::General,
        value_type: ValueType::String,
        default: || json!(""),
        check: check_privacy_contact,
    },
    SettingDef {
        key: PRIVACY_DPO_CONTACT,
        group: SettingGroup::General,
        value_type: ValueType::String,
        default: || json!(""),
        check: check_privacy_contact,
    },
    SettingDef {
        key: SETUP_CHECKLIST_HIDDEN,
        group: SettingGroup::Setup,
        value_type: ValueType::Boolean,
        default: || json!(false),
        check: |v| {
            if v.is_boolean() {
                Ok(())
            } else {
                Err("INVALID_VALUE")
            }
        },
    },
    SettingDef {
        key: LOANS_MIN_AMOUNT,
        group: SettingGroup::Loans,
        value_type: ValueType::Integer,
        default: || json!(100),
        check: |v| {
            let (min, max) = LOANS_AMOUNT_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: LOANS_MAX_AMOUNT,
        group: SettingGroup::Loans,
        value_type: ValueType::Integer,
        default: || json!(1_000_000_000),
        check: |v| {
            let (min, max) = LOANS_AMOUNT_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: LOANS_MAX_WAGE_MULTIPLE,
        group: SettingGroup::Loans,
        value_type: ValueType::Integer,
        default: || json!(0),
        check: |v| {
            let (min, max) = LOANS_MAX_WAGE_MULTIPLE_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: LOANS_WAGE_BASIS,
        group: SettingGroup::Loans,
        value_type: ValueType::String,
        default: || json!(FULL_WAGE),
        check: |v| one_of(v, &[FULL_WAGE, BASIC_WAGE]),
    },
    SettingDef {
        key: LOANS_MAX_INSTALLMENTS,
        group: SettingGroup::Loans,
        value_type: ValueType::Integer,
        default: || json!(120),
        check: |v| {
            let (min, max) = LOANS_MAX_INSTALLMENTS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: LOANS_MIN_SERVICE_MONTHS,
        group: SettingGroup::Loans,
        value_type: ValueType::Integer,
        default: || json!(0),
        check: |v| {
            let (min, max) = LOANS_MIN_SERVICE_MONTHS_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: LOANS_ONE_ACTIVE,
        group: SettingGroup::Loans,
        value_type: ValueType::Boolean,
        default: || json!(false),
        check: boolean,
    },
    SettingDef {
        key: LOANS_MAX_INSTALLMENT_PCT,
        group: SettingGroup::Loans,
        value_type: ValueType::Integer,
        default: || json!(10),
        check: |v| {
            let (min, max) = LOANS_MAX_INSTALLMENT_PCT_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: LOANS_BLOCK_ON_PROBATION,
        group: SettingGroup::Loans,
        value_type: ValueType::Boolean,
        default: || json!(false),
        check: boolean,
    },
    SettingDef {
        key: LOANS_MAX_POSTPONES_PER_YEAR,
        group: SettingGroup::Loans,
        value_type: ValueType::Integer,
        default: || json!(2),
        check: |v| {
            let (min, max) = LOANS_MAX_POSTPONES_PER_YEAR_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: LOANS_ADVANCE_ENABLED,
        group: SettingGroup::Loans,
        value_type: ValueType::Boolean,
        default: || json!(true),
        check: boolean,
    },
    SettingDef {
        key: COMPANY_DISPLAY_NAME_AR,
        group: SettingGroup::Company,
        value_type: ValueType::String,
        default: || Value::Null,
        check: check_display_name,
    },
    SettingDef {
        key: COMPANY_DISPLAY_NAME_EN,
        group: SettingGroup::Company,
        value_type: ValueType::String,
        default: || Value::Null,
        check: check_display_name,
    },
    SettingDef {
        key: EMAIL_ENABLED,
        group: SettingGroup::Company,
        value_type: ValueType::Boolean,
        default: || json!(false),
        check: boolean,
    },
    SettingDef {
        key: EMAIL_KIND_LIST,
        group: SettingGroup::Company,
        value_type: ValueType::StringList,
        default: || json!(EMAIL_KINDS),
        check: check_email_kinds,
    },
    SettingDef {
        key: EMAIL_TRANSPORT,
        group: SettingGroup::Company,
        value_type: ValueType::String,
        default: || json!("COMPANY"),
        check: |v| one_of(v, &["COMPANY", "PLATFORM"]),
    },
    SettingDef {
        key: EMAIL_DIGEST_HOUR,
        group: SettingGroup::Company,
        value_type: ValueType::Integer,
        default: || json!(7),
        check: |v| {
            let (min, max) = EMAIL_DIGEST_HOUR_RANGE;
            int_in(v, min, max)
        },
    },
    SettingDef {
        key: EMAIL_WEEKLY_DAY,
        group: SettingGroup::Company,
        value_type: ValueType::Integer,
        default: || json!(0),
        check: |v| {
            let (min, max) = EMAIL_WEEKLY_DAY_RANGE;
            int_in(v, min, max)
        },
    },
];

/// A list of distinct [`EMAIL_KINDS`] codes (empty allowed).
fn check_email_kinds(value: &Value) -> Result<(), &'static str> {
    let items = value.as_array().ok_or("INVALID_VALUE")?;
    let mut seen = HashSet::new();
    for item in items {
        let code = item.as_str().ok_or("INVALID_VALUE")?;
        if !EMAIL_KINDS.contains(&code) {
            return Err("INVALID_VALUE");
        }
        if !seen.insert(code) {
            return Err("DUPLICATE");
        }
    }
    Ok(())
}

pub fn definition(key: &str) -> Option<&'static SettingDef> {
    SETTINGS.iter().find(|def| def.key == key)
}

// --- the typed interface for other modules ------------------------------------------------------

/// Hijri / Gregorian display preference (company default; users may override).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarDisplay {
    HijriFirst,
    GregorianFirst,
    Both,
}

/// Who must use two-step verification. OWNER and HR_ADMIN always must (spec §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MfaPolicy {
    Admins,
    AllUsers,
}

/// The hours of a day when the overtime hour is priced ([`OVERTIME_DAY_HOURS`], T-0218). The law
/// gives no divisor; the ministry's guide divides the monthly wage by 30 and by 8
/// (`ai-workspace/knowledge/overtime-hourly-wage.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OvertimeDayRule {
    /// 8 hours, or the day of the contract when it is shorter.
    #[default]
    EightOrContract,
    /// The day of the contract. With more than 8 hours a day it pays less than the ministry's
    /// example; whether that is allowed is UNVERIFIED.
    Contract,
}

impl OvertimeDayRule {
    pub const fn code(self) -> &'static str {
        match self {
            OvertimeDayRule::EightOrContract => "EIGHT_OR_CONTRACT",
            OvertimeDayRule::Contract => "CONTRACT",
        }
    }
}

/// What an annual-leave request may use (`leave.annual_availability`, T-0252 S2). Either way the check covers the
/// request up to its last day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AnnualAvailability {
    /// The balance accrued by the request's last day.
    #[default]
    Accrued,
    /// The balance expected at the end of the leave year of the request's last day (today the service year).
    FullYear,
}

impl AnnualAvailability {
    pub const fn code(self) -> &'static str {
        match self {
            AnnualAvailability::Accrued => "ACCRUED",
            AnnualAvailability::FullYear => "FULL_YEAR",
        }
    }
}

/// How the company cuts its leave years (`leave.balance_year`, T-0252 S3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BalanceYearSetting {
    /// From the hire date's anniversary (the service year).
    #[default]
    JoiningDate,
    Calendar,
    /// From this month and day (`leave.balance_year_start`).
    Custom {
        month: u32,
        day: u32,
    },
}

/// What happens at the end of a leave year (`leave.annual_year_end`, T-0252 S3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnnualYearEnd {
    /// Up to `annual_carry_over_max_days`.
    #[default]
    CarryUpTo,
    CarryAll,
    Reset,
}

/// `MM-DD` with a day every year has (February at most 28): (month, day).
pub fn month_day(text: &str) -> Option<(u32, u32)> {
    let (month, day) = text.split_once('-')?;
    let two_digits = |part: &str| part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit());
    if !two_digits(month) || !two_digits(day) {
        return None;
    }
    let month: u32 = month.parse().ok()?;
    let day: u32 = day.parse().ok()?;
    let last = match month {
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (1..=last).contains(&day).then_some((month, day))
}

/// The company settings with defaults filled in (spec §7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompanySettings {
    /// IANA zone id, e.g. `Asia/Riyadh`.
    pub timezone: String,
    /// ISO 4217 code; `SAR` only in v1 (money is integer halalas).
    pub currency: String,
    /// `ar` or `en`.
    pub default_language: String,
    pub calendar_display: CalendarDisplay,
    /// True: Arabic-Indic digits by default.
    pub arabic_indic_digits: bool,
    /// ISO weekday 1 = Monday … 7 = Sunday.
    pub week_start: u8,
    /// ISO weekdays, ascending.
    pub weekend_days: Vec<u8>,
    pub weekly_hours: u8,
    pub session_idle_minutes: u32,
    pub session_absolute_minutes: u32,
    pub mfa_policy: MfaPolicy,
    pub password_min_length: u32,
    /// Annual-leave days that may be carried into the next service year.
    pub annual_carry_over_max_days: u32,
    /// What an annual-leave request may use (T-0252 S2).
    pub annual_availability: AnnualAvailability,
    /// How the leave years are cut (T-0252 S3).
    pub balance_year: BalanceYearSetting,
    /// What happens at a leave year end (T-0252 S3).
    pub annual_year_end: AnnualYearEnd,
    /// Birthdays of the week on the Today board (opt-in, personal data).
    pub show_birthdays: bool,
    /// Payroll deducts late minutes at the minute wage (`payroll.late_deduction` = `MINUTE_RATE`).
    pub late_deduction_by_minute: bool,
    /// Late minutes per month that are never deducted.
    pub late_allowance_minutes: u32,
    /// The hours of a day when the overtime hour is priced (T-0218).
    pub overtime_day: OvertimeDayRule,
    /// Days before an employee is reminded to say whether his salary arrived (T-0150).
    pub receipt_reminder_days: u16,
    /// Alert lead days, largest first, distinct (T-0130).
    pub alert_lead_days: Vec<u16>,
    /// Days without a custody acknowledgement before an alert (T-0130).
    pub alert_custody_ack_days: u16,
    /// Days a request may wait before its approvers are reminded (T-0130).
    pub alert_approval_pending_days: u16,
    /// Days before the time limit of a step at which its approver is reminded; 0 = off (T-0206).
    pub approval_remind_before_days: u16,
    /// Daily-scan alert kinds switched off (codes, T-0130).
    pub alert_disabled_kinds: Vec<String>,
    /// Days of the employee's statement window on a violation (T-0142).
    pub discipline_statement_window_days: u16,
    /// Days a violation counts as an earlier one (T-0327).
    pub discipline_violation_expiry_days: u16,
    /// HR tells the employee of a recorded violation, by a task (T-0327).
    pub discipline_tell_by_task: bool,
    /// Days to object inside the company to a charge for a custody item (T-0154).
    pub custody_objection_days: u16,
    /// The company's Ramadan dates, inclusive (T-0144).
    pub ramadan_ranges: Vec<(chrono::NaiveDate, chrono::NaiveDate)>,
    /// Notify employees when a roster is published (T-0144).
    pub notify_on_publish: bool,
    /// The settings-hub setup checklist is hidden (T-0146).
    pub setup_checklist_hidden: bool,
    /// Tasks reminders and repeat lead time (T-0148).
    pub tasks_remind_before_days: u16,
    pub tasks_overdue_repeat_days: u16,
    pub tasks_escalate_after_days: u16,
    pub tasks_repeat_lead_days: u16,
}

/// The wage the largest loan is a multiple of ([`LOANS_WAGE_BASIS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoanWageBasis {
    /// Basic + housing + other allowances.
    Full,
    Basic,
}

/// The company loan policy (card T-0154, spec 13 §9), defaults filled in. Money in halalas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoanPolicy {
    pub min_amount: i64,
    pub max_amount: i64,
    /// 0 = off.
    pub max_wage_multiple: i64,
    pub wage_basis: LoanWageBasis,
    pub max_installments: i32,
    pub min_service_months: i32,
    pub one_active: bool,
    /// The consent is needed above it, and above 10 in any case (`loans::consent`).
    pub max_installment_pct: i64,
    pub block_on_probation: bool,
    pub max_postpones_per_year: i32,
    pub advance_enabled: bool,
}

impl Default for LoanPolicy {
    /// The behaviour before T-0154.
    fn default() -> Self {
        LoanPolicy {
            min_amount: 100,
            max_amount: 1_000_000_000,
            max_wage_multiple: 0,
            wage_basis: LoanWageBasis::Full,
            max_installments: 120,
            min_service_months: 0,
            one_active: false,
            max_installment_pct: 10,
            block_on_probation: false,
            max_postpones_per_year: 2,
            advance_enabled: true,
        }
    }
}

/// The loan policy of the transaction's tenant.
pub async fn loan_policy(tx: &mut TenantTx) -> Result<LoanPolicy, AppError> {
    let stored = load_stored(tx).await?;
    let int = |key: &str| effective(&stored, key).as_i64().unwrap_or_default();
    let small = |key: &str| i32::try_from(int(key)).unwrap_or_default();
    let flag = |key: &str| effective(&stored, key).as_bool().unwrap_or_default();
    Ok(LoanPolicy {
        min_amount: int(LOANS_MIN_AMOUNT),
        max_amount: int(LOANS_MAX_AMOUNT),
        max_wage_multiple: int(LOANS_MAX_WAGE_MULTIPLE),
        wage_basis: if effective(&stored, LOANS_WAGE_BASIS).as_str() == Some(BASIC_WAGE) {
            LoanWageBasis::Basic
        } else {
            LoanWageBasis::Full
        },
        max_installments: small(LOANS_MAX_INSTALLMENTS),
        min_service_months: small(LOANS_MIN_SERVICE_MONTHS),
        one_active: flag(LOANS_ONE_ACTIVE),
        max_installment_pct: int(LOANS_MAX_INSTALLMENT_PCT),
        block_on_probation: flag(LOANS_BLOCK_ON_PROBATION),
        max_postpones_per_year: small(LOANS_MAX_POSTPONES_PER_YEAR),
        advance_enabled: flag(LOANS_ADVANCE_ENABLED),
    })
}

/// The company recorded the exemption from paying wages through a bank: its number and its date (T-0229).
pub async fn pays_wages_in_cash(tx: &mut TenantTx) -> Result<bool, AppError> {
    let stored = load_stored(tx).await?;
    let recorded = |key: &str| {
        effective(&stored, key)
            .as_str()
            .is_some_and(|text| !text.is_empty())
    };
    Ok(recorded(CASH_EXEMPTION_REFERENCE) && recorded(CASH_EXEMPTION_DATE))
}

/// [`PUNCH_POSITION_RETENTION_DAYS`] of the transaction's company, default filled in (always 30–180).
pub async fn punch_position_retention_days(tx: &mut TenantTx) -> Result<u16, AppError> {
    let stored = load_stored(tx).await?;
    Ok(retention_days_of(&effective(
        &stored,
        PUNCH_POSITION_RETENTION_DAYS,
    )))
}

fn retention_days_of(value: &Value) -> u16 {
    let (min, max) = PUNCH_POSITION_RETENTION_DAYS_RANGE;
    let days = value.as_i64().unwrap_or(max).clamp(min, max);
    u16::try_from(days).unwrap_or(180)
}

/// The self-punch switches of the transaction's company (T-0242 slice 2), defaults filled in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelfPunchSettings {
    /// [`SELF_PUNCH_ENABLED`].
    pub enabled: bool,
    /// [`SELF_PUNCH_MAX_ACCURACY_M`], always 20–500.
    pub max_accuracy_m: i32,
}

pub async fn self_punch_settings(tx: &mut TenantTx) -> Result<SelfPunchSettings, AppError> {
    let stored = load_stored(tx).await?;
    let (min, max) = SELF_PUNCH_MAX_ACCURACY_M_RANGE;
    let accuracy = effective(&stored, SELF_PUNCH_MAX_ACCURACY_M)
        .as_i64()
        .unwrap_or(100)
        .clamp(min, max);
    Ok(SelfPunchSettings {
        enabled: effective(&stored, SELF_PUNCH_ENABLED).as_bool() == Some(true),
        max_accuracy_m: i32::try_from(accuracy).unwrap_or(100),
    })
}

/// The punch reminders of the transaction's company (T-0265), minutes; `None` = that reminder is off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PunchReminderMinutes {
    pub before_start: Option<i64>,
    pub before_late: Option<i64>,
    pub before_end: Option<i64>,
    pub after_end: Option<i64>,
}

impl PunchReminderMinutes {
    /// Whether any reminder is on.
    pub fn any(&self) -> bool {
        [
            self.before_start,
            self.before_late,
            self.before_end,
            self.after_end,
        ]
        .iter()
        .any(Option::is_some)
    }
}

pub async fn punch_reminder_minutes(tx: &mut TenantTx) -> Result<PunchReminderMinutes, AppError> {
    let stored = load_stored(tx).await?;
    let (_, max) = PUNCH_REMINDER_MINUTES_RANGE;
    let minutes = |key: &str| {
        effective(&stored, key)
            .as_i64()
            .filter(|minutes| (1..=max).contains(minutes))
    };
    Ok(PunchReminderMinutes {
        before_start: minutes(PUNCH_REMINDER_BEFORE_START_MINUTES),
        before_late: minutes(PUNCH_REMINDER_BEFORE_LATE_MINUTES),
        before_end: minutes(PUNCH_REMINDER_BEFORE_END_MINUTES),
        after_end: minutes(PUNCH_REMINDER_AFTER_END_MINUTES),
    })
}

/// [`DEVICE_BINDING_MODE`]: which phone requests need a phone bound to the employee (T-0242 slice 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeviceBindingMode {
    /// Nothing is bound or checked (default).
    Off,
    /// An unbound phone may read and send requests; its punch is refused.
    BlockPunch,
    /// An unbound phone gets only its own devices, the binding request and sign-out.
    BlockApp,
}

impl DeviceBindingMode {
    pub const fn code(self) -> &'static str {
        match self {
            DeviceBindingMode::Off => "OFF",
            DeviceBindingMode::BlockPunch => "BLOCK_PUNCH",
            DeviceBindingMode::BlockApp => "BLOCK_APP",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        [
            DeviceBindingMode::Off,
            DeviceBindingMode::BlockPunch,
            DeviceBindingMode::BlockApp,
        ]
        .into_iter()
        .find(|mode| mode.code() == code)
    }
}

/// [`DEVICE_BINDING_MODE`] of the transaction's company; a stored value it does not know reads as the strictest mode.
pub async fn device_binding_mode(tx: &mut TenantTx) -> Result<DeviceBindingMode, AppError> {
    let stored = load_stored(tx).await?;
    Ok(effective(&stored, DEVICE_BINDING_MODE)
        .as_str()
        .map_or(DeviceBindingMode::BlockApp, |code| {
            DeviceBindingMode::from_code(code).unwrap_or(DeviceBindingMode::BlockApp)
        }))
}

/// The company's display names (`company.display_name_ar` / `_en`), empty when not set: the privacy notice names the
/// company with them (T-0242 §4).
pub async fn company_display_names(tx: &mut TenantTx) -> Result<(String, String), AppError> {
    let stored = load_stored(tx).await?;
    let name = |key: &str| {
        effective(&stored, key)
            .as_str()
            .map(str::trim)
            .unwrap_or_default()
            .to_owned()
    };
    Ok((name(COMPANY_DISPLAY_NAME_AR), name(COMPANY_DISPLAY_NAME_EN)))
}

/// The company's privacy contacts ([`PRIVACY_CONTACT`], [`PRIVACY_DPO_CONTACT`]); `None` when not set.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PrivacyContacts {
    pub contact: Option<String>,
    pub dpo_contact: Option<String>,
}

pub async fn privacy_contacts(tx: &mut TenantTx) -> Result<PrivacyContacts, AppError> {
    let stored = load_stored(tx).await?;
    let text = |key: &str| {
        effective(&stored, key)
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    Ok(PrivacyContacts {
        contact: text(PRIVACY_CONTACT),
        dpo_contact: text(PRIVACY_DPO_CONTACT),
    })
}

/// See [`SHEET_REVIEW_BY_CHAIN`].
pub async fn sheet_review_by_chain(tx: &mut TenantTx) -> Result<bool, AppError> {
    let stored = load_stored(tx).await?;
    Ok(effective(&stored, SHEET_REVIEW_BY_CHAIN).as_bool() == Some(true))
}

/// See [`SICK_PAPER_LESS_CHOSEN`].
pub async fn sick_paper_less_chosen(tx: &mut TenantTx) -> Result<bool, AppError> {
    let stored = load_stored(tx).await?;
    Ok(effective(&stored, SICK_PAPER_LESS_CHOSEN).as_bool() == Some(true))
}

/// See [`OVERTIME_WHOLE_FORMULA`].
pub async fn overtime_whole_formula(tx: &mut TenantTx) -> Result<bool, AppError> {
    let stored = load_stored(tx).await?;
    Ok(effective(&stored, OVERTIME_WHOLE_FORMULA).as_bool() == Some(true))
}

/// See [`LEAVE_HALF_DAY_ENABLED`].
pub async fn leave_half_day_enabled(tx: &mut TenantTx) -> Result<bool, AppError> {
    let stored = load_stored(tx).await?;
    Ok(effective(&stored, LEAVE_HALF_DAY_ENABLED).as_bool() == Some(true))
}

/// Codes of leave types, each once. Whether the company has such a type is the leave module's business: a code without one asks
/// nobody.
fn check_leave_type_codes(value: &Value) -> Result<(), &'static str> {
    let codes: Vec<&str> = value
        .as_array()
        .and_then(|codes| codes.iter().map(Value::as_str).collect())
        .ok_or("INVALID_VALUE")?;
    let fits = |code: &str| {
        !code.is_empty()
            && code.len() <= 31
            && code
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    let mut once = codes.clone();
    once.sort_unstable();
    once.dedup();
    if codes.len() > LEAVE_RETURN_CONFIRMATION_TYPES_MOST
        || once.len() != codes.len()
        || !codes.iter().all(|code| fits(code))
    {
        return Err("INVALID_VALUE");
    }
    Ok(())
}

/// The company's rules for what follows an approved leave (T-0153).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaveReturnPolicy {
    /// See [`LEAVE_RETURN_CONFIRMATION_REQUIRED`].
    pub confirmation_required: bool,
    /// See [`LEAVE_RETURN_CONFIRMATION_TYPES`].
    pub confirmed_types: Vec<String>,
    /// When it was switched on last; `None` while it is off. A leave that ended before is not asked about.
    pub required_since: Option<chrono::DateTime<chrono::Utc>>,
    /// See [`LEAVE_FOLLOW_UP_DAYS`].
    pub follow_up_days: i64,
}

impl LeaveReturnPolicy {
    /// Is the return from a leave of type `code` confirmed?
    pub fn asks_after(&self, code: &str) -> bool {
        self.confirmation_required && self.confirmed_types.iter().any(|one| one == code)
    }
}

/// The [`LeaveReturnPolicy`] of the transaction's tenant, defaults filled in.
pub async fn leave_return_policy(tx: &mut TenantTx) -> Result<LeaveReturnPolicy, AppError> {
    let stored = load_stored(tx).await?;
    let confirmation_required =
        effective(&stored, LEAVE_RETURN_CONFIRMATION_REQUIRED).as_bool() == Some(true);
    let required_since = if confirmation_required {
        sqlx::query_scalar(
            "SELECT updated_at FROM tenant_settings WHERE tenant_id = $1 AND key = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(LEAVE_RETURN_CONFIRMATION_REQUIRED)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed(
            "read when the return confirmation was switched on",
        ))?
    } else {
        None
    };
    Ok(LeaveReturnPolicy {
        confirmation_required,
        confirmed_types: serde_json::from_value(effective(
            &stored,
            LEAVE_RETURN_CONFIRMATION_TYPES,
        ))
        .unwrap_or_default(),
        required_since,
        follow_up_days: effective(&stored, LEAVE_FOLLOW_UP_DAYS)
            .as_i64()
            .unwrap_or_default(),
    })
}

/// The company's date window of a leave request (T-0254 S1): how many days before and after today a request may
/// start. `None` = no limit. A leave type may replace either value (leave crate).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LeaveRequestWindow {
    pub max_past_days: Option<i64>,
    pub max_future_days: Option<i64>,
}

/// The leave request window of the transaction's tenant, defaults filled in.
pub async fn leave_request_window(tx: &mut TenantTx) -> Result<LeaveRequestWindow, AppError> {
    let stored = load_stored(tx).await?;
    Ok(leave_request_window_of(|key| effective(&stored, key)))
}

fn leave_request_window_of(get: impl Fn(&str) -> Value) -> LeaveRequestWindow {
    let limit = |key: &str| get(key).as_i64().filter(|days| *days >= 0);
    LeaveRequestWindow {
        max_past_days: limit(LEAVE_REQUEST_MAX_PAST_DAYS),
        max_future_days: limit(LEAVE_REQUEST_MAX_FUTURE_DAYS),
    }
}

/// The company's limit for short absences (T-0207).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShortAbsencePolicy {
    /// None = no limit.
    pub month_minutes: Option<i64>,
    /// Above the limit it cannot be sent; otherwise it is only shown.
    pub stop: bool,
}

/// The short absence policy of the transaction's tenant, defaults filled in.
pub async fn short_absence_policy(tx: &mut TenantTx) -> Result<ShortAbsencePolicy, AppError> {
    let stored = load_stored(tx).await?;
    Ok(ShortAbsencePolicy {
        month_minutes: effective(&stored, SHORT_ABSENCE_MONTH_MINUTES)
            .as_i64()
            .filter(|minutes| *minutes > 0),
        stop: effective(&stored, SHORT_ABSENCE_OVER_LIMIT).as_str() == Some("STOP"),
    })
}

/// Where payroll takes attendance from ([`ATTENDANCE_SOURCE`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetAttendanceSource {
    ConfirmedSheet,
    Live,
    None,
}

/// What happens to minutes not worked, or to a day with a missing punch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetDeductionRule {
    /// The company has not chosen: nothing is deducted and payroll keeps its warning.
    Unset,
    None,
    /// The wage of the minutes.
    MinuteRate,
    /// Missing punch only: the wage of a day that somebody settled as not worked (T-0280).
    DayRate,
}

/// Open exceptions when the sheet is confirmed ([`SHEET_OPEN_EXCEPTIONS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetOpenExceptionsRule {
    Warn,
    Stop,
}

/// Money back for an attendance difference ([`ATTENDANCE_DIFFERENCE_RECOVERY`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SheetDifferenceRecovery {
    OneByOne,
    Off,
}

/// The settings the monthly attendance sheet follows (T-0149, spec ux/15 §8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SheetPolicy {
    pub attendance_source: SheetAttendanceSource,
    /// Never UNSET.
    pub late_deduction: SheetDeductionRule,
    /// Late minutes a month that are never deducted.
    pub late_allowance_minutes: i64,
    /// Late minutes of a day are rounded down to this step; 0 = not rounded.
    pub late_rounding_minutes: i64,
    pub early_leave_deduction: SheetDeductionRule,
    pub short_hours_deduction: SheetDeductionRule,
    /// UNSET or NONE.
    pub missing_punch_deduction: SheetDeductionRule,
    pub open_exceptions: SheetOpenExceptionsRule,
    /// 20-28; null = the end of the month.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub close_day: Option<i32>,
    pub difference_recovery: SheetDifferenceRecovery,
}

/// The attendance sheet policy of the transaction's tenant, defaults filled in. Every stored value
/// passed its check, so an unknown text can only be the default.
pub async fn sheet_policy(tx: &mut TenantTx) -> Result<SheetPolicy, AppError> {
    let stored = load_stored(tx).await?;
    Ok(sheet_policy_of(|key| effective(&stored, key)))
}

fn sheet_policy_of(get: impl Fn(&str) -> Value) -> SheetPolicy {
    let is = |key: &str, value: &str| get(key).as_str() == Some(value);
    let rule = |key: &str| {
        if is(key, "MINUTE_RATE") {
            SheetDeductionRule::MinuteRate
        } else if is(key, "DAY_RATE") {
            SheetDeductionRule::DayRate
        } else if is(key, "NONE") {
            SheetDeductionRule::None
        } else {
            SheetDeductionRule::Unset
        }
    };
    let int = |key: &str| get(key).as_i64().unwrap_or_default();
    SheetPolicy {
        attendance_source: if is(ATTENDANCE_SOURCE, "LIVE") {
            SheetAttendanceSource::Live
        } else if is(ATTENDANCE_SOURCE, "NONE") {
            SheetAttendanceSource::None
        } else {
            SheetAttendanceSource::ConfirmedSheet
        },
        late_deduction: rule(LATE_DEDUCTION),
        late_allowance_minutes: int(LATE_ALLOWANCE_MINUTES),
        late_rounding_minutes: int(LATE_ROUNDING_MINUTES),
        early_leave_deduction: rule(EARLY_LEAVE_DEDUCTION),
        short_hours_deduction: rule(SHORT_HOURS_DEDUCTION),
        missing_punch_deduction: rule(MISSING_PUNCH_DEDUCTION),
        open_exceptions: if is(SHEET_OPEN_EXCEPTIONS, "STOP") {
            SheetOpenExceptionsRule::Stop
        } else {
            SheetOpenExceptionsRule::Warn
        },
        close_day: get(SHEET_CLOSE_DAY)
            .as_str()
            .and_then(|day| day.parse().ok()),
        difference_recovery: if is(ATTENDANCE_DIFFERENCE_RECOVERY, "OFF") {
            SheetDifferenceRecovery::Off
        } else {
            SheetDifferenceRecovery::OneByOne
        },
    }
}

/// The typed company settings of the transaction's tenant, defaults filled in.
pub async fn current_settings(tx: &mut TenantTx) -> Result<CompanySettings, AppError> {
    let stored = load_stored(tx).await?;
    let get = |key: &str| effective(&stored, key);
    let text = |key: &str| get(key).as_str().unwrap_or_default().to_owned();
    let int = |key: &str| get(key).as_i64().unwrap_or_default();
    let small = |key: &str| u8::try_from(int(key)).unwrap_or_default();
    let minutes = |key: &str| u32::try_from(int(key)).unwrap_or_default();
    let mut weekend_days: Vec<u8> = get(WEEKEND_DAYS)
        .as_array()
        .map(|days| {
            days.iter()
                .filter_map(|d| d.as_u64().and_then(|d| u8::try_from(d).ok()))
                .collect()
        })
        .unwrap_or_default();
    weekend_days.sort_unstable();
    Ok(CompanySettings {
        timezone: text(TIMEZONE),
        currency: text(CURRENCY),
        default_language: text(DEFAULT_LANGUAGE),
        calendar_display: match get(CALENDAR_DISPLAY).as_str() {
            Some("HIJRI_FIRST") => CalendarDisplay::HijriFirst,
            Some("GREGORIAN_FIRST") => CalendarDisplay::GregorianFirst,
            _ => CalendarDisplay::Both,
        },
        arabic_indic_digits: get(DIGITS).as_str() == Some("ARABIC_INDIC"),
        week_start: small(WEEK_START),
        weekend_days,
        weekly_hours: small(WEEKLY_HOURS),
        session_idle_minutes: minutes(SESSION_IDLE_MINUTES),
        session_absolute_minutes: minutes(SESSION_ABSOLUTE_MINUTES),
        mfa_policy: match get(MFA_POLICY).as_str() {
            Some("ALL_USERS") => MfaPolicy::AllUsers,
            _ => MfaPolicy::Admins,
        },
        password_min_length: minutes(PASSWORD_MIN_LENGTH),
        annual_carry_over_max_days: minutes(ANNUAL_CARRY_OVER_MAX_DAYS),
        annual_availability: if get(ANNUAL_AVAILABILITY).as_str()
            == Some(AnnualAvailability::FullYear.code())
        {
            AnnualAvailability::FullYear
        } else {
            AnnualAvailability::Accrued
        },
        balance_year: match get(BALANCE_YEAR).as_str() {
            Some("CALENDAR") => BalanceYearSetting::Calendar,
            Some("CUSTOM") => get(BALANCE_YEAR_START)
                .as_str()
                .and_then(month_day)
                .map_or(BalanceYearSetting::JoiningDate, |(month, day)| {
                    BalanceYearSetting::Custom { month, day }
                }),
            _ => BalanceYearSetting::JoiningDate,
        },
        annual_year_end: match get(ANNUAL_YEAR_END).as_str() {
            Some("CARRY_ALL") => AnnualYearEnd::CarryAll,
            Some("RESET") => AnnualYearEnd::Reset,
            _ => AnnualYearEnd::CarryUpTo,
        },
        show_birthdays: get(SHOW_BIRTHDAYS).as_bool().unwrap_or(false),
        late_deduction_by_minute: get(LATE_DEDUCTION).as_str() == Some("MINUTE_RATE"),
        late_allowance_minutes: minutes(LATE_ALLOWANCE_MINUTES),
        overtime_day: if get(OVERTIME_DAY_HOURS).as_str() == Some(OvertimeDayRule::Contract.code())
        {
            OvertimeDayRule::Contract
        } else {
            OvertimeDayRule::EightOrContract
        },
        receipt_reminder_days: u16::try_from(int(RECEIPT_REMINDER_DAYS)).unwrap_or(3),
        alert_lead_days: lead_days(&get(ALERT_LEAD_DAYS)),
        alert_custody_ack_days: u16::try_from(int(ALERT_CUSTODY_ACK_DAYS)).unwrap_or(3),
        alert_approval_pending_days: u16::try_from(int(ALERT_APPROVAL_PENDING_DAYS)).unwrap_or(3),
        approval_remind_before_days: u16::try_from(int(APPROVAL_REMIND_BEFORE_DAYS)).unwrap_or(1),
        alert_disabled_kinds: get(ALERT_DISABLED_KINDS)
            .as_array()
            .map(|kinds| {
                kinds
                    .iter()
                    .filter_map(|k| k.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        discipline_statement_window_days: u16::try_from(int(DISCIPLINE_STATEMENT_WINDOW_DAYS))
            .unwrap_or(5),
        discipline_violation_expiry_days: u16::try_from(int(DISCIPLINE_VIOLATION_EXPIRY_DAYS))
            .unwrap_or(180),
        discipline_tell_by_task: get(DISCIPLINE_TELL_BY_TASK).as_bool().unwrap_or(false),
        custody_objection_days: u16::try_from(int(CUSTODY_OBJECTION_DAYS)).unwrap_or(30),
        ramadan_ranges: get(RAMADAN_RANGES)
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|r| r.as_str().and_then(parse_ramadan_range))
                    .collect()
            })
            .unwrap_or_default(),
        notify_on_publish: get(NOTIFY_ON_PUBLISH).as_bool().unwrap_or(true),
        setup_checklist_hidden: get(SETUP_CHECKLIST_HIDDEN).as_bool().unwrap_or(false),
        tasks_remind_before_days: u16::try_from(int(TASKS_REMIND_BEFORE_DAYS)).unwrap_or(1),
        tasks_overdue_repeat_days: u16::try_from(int(TASKS_OVERDUE_REPEAT_DAYS))
            .unwrap_or(3)
            .max(1),
        tasks_escalate_after_days: u16::try_from(int(TASKS_ESCALATE_AFTER_DAYS)).unwrap_or(3),
        tasks_repeat_lead_days: u16::try_from(int(TASKS_REPEAT_LEAD_DAYS)).unwrap_or(3),
    })
}

// --- API services -------------------------------------------------------------------------------

/// One setting as shown on the settings screen.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettingView {
    /// Stable key, e.g. `general.timezone`.
    pub key: String,
    pub group: SettingGroup,
    pub value_type: ValueType,
    /// The effective value (the stored one, or the default).
    pub value: Value,
    pub default_value: Value,
    /// True when no value is stored (the default applies).
    pub is_default: bool,
    /// True when the caller may change this key (its group's change permission, T-0146).
    pub can_change: bool,
    /// Time of the latest audited change of this key; null when never changed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub changed_at: Option<Timestamp>,
    /// Who made the latest change; null when never changed or changed by the system.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub changed_by: Option<SettingChanger>,
}

/// The user who made a change (from the audit log). Names come from his employee record; the
/// tenancy crate cannot read employees, so it leaves them null and the settings hub fills them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettingChanger {
    pub membership_id: Uuid,
    /// Null when the user is not linked to an employee.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub display_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub display_name_en: Option<String>,
}

// --- rights per key group (card T-0146, spec 08 §5.2 D2) -----------------------------------------

/// Leave keys: the leave-module manager.
pub const LEAVE_SETTINGS_CHANGE: Permission = Permission::new("leave.type.manage");
/// Payroll keys: the payroll-component manager.
pub const PAYROLL_SETTINGS_CHANGE: Permission = Permission::new("payroll.component.manage");
/// Attendance-rule keys: the shift manager.
pub const ATTENDANCE_SETTINGS_CHANGE: Permission = Permission::new("time.shift.manage");
/// Disciplinary-procedure keys: the violation-table manager.
pub const DISCIPLINE_SETTINGS_CHANGE: Permission = Permission::new("discipline.rule.manage");
/// Loan policy keys: the loans manager (card T-0154).
pub const LOANS_SETTINGS_CHANGE: Permission = Permission::new("loans.loan.manage");
/// The device binding key: the device manager (card T-0242 slice 3; declared by the attendance crate).
pub const DEVICE_SETTINGS_CHANGE: Permission = Permission::new("time.device.manage");

/// Attendance-rule keys that change pay (late deduction, monthly sheet): a module right changes them
/// only with [`PAYROLL_SETTINGS_CHANGE`] as well (card T-0158, s379-1).
pub const PAY_AFFECTING_KEYS: [&str; 9] = [
    LATE_DEDUCTION,
    LATE_ALLOWANCE_MINUTES,
    SHEET_CLOSE_DAY,
    ATTENDANCE_DIFFERENCE_RECOVERY,
    ATTENDANCE_SOURCE,
    EARLY_LEAVE_DEDUCTION,
    SHORT_HOURS_DEDUCTION,
    MISSING_PUNCH_DEDUCTION,
    LATE_ROUNDING_MINUTES,
];

/// Attendance keys of the self-punch that ONLY the shift manager's right changes, even for a holder of
/// `platform.settings.update` (card T-0242 §6: "a generic settings writer without it → 403").
pub const SHIFT_MANAGER_KEYS: [&str; 3] = [
    SELF_PUNCH_ENABLED,
    SELF_PUNCH_MAX_ACCURACY_M,
    PUNCH_POSITION_RETENTION_DAYS,
];

/// Attendance keys that ONLY a holder of [`DEVICE_SETTINGS_CHANGE`] changes, besides the right of their group (card
/// T-0242 S3: "`time.device_binding.mode` writable only with `time.device.manage`").
pub const DEVICE_MANAGER_KEYS: [&str; 1] = [DEVICE_BINDING_MODE];

/// The module permission that also changes the keys of `group` (no new codes, spec 08 D2). Groups
/// without one are changed with `platform.settings.update` only — SECURITY among them.
pub fn change_permission(group: SettingGroup) -> Permission {
    match group {
        SettingGroup::Leave => LEAVE_SETTINGS_CHANGE,
        SettingGroup::Payroll => PAYROLL_SETTINGS_CHANGE,
        SettingGroup::Attendance => ATTENDANCE_SETTINGS_CHANGE,
        SettingGroup::Discipline => DISCIPLINE_SETTINGS_CHANGE,
        SettingGroup::Loans => LOANS_SETTINGS_CHANGE,
        SettingGroup::Company => COMPANY_UPDATE,
        SettingGroup::General
        | SettingGroup::Dates
        | SettingGroup::WorkDays
        | SettingGroup::Security
        | SettingGroup::Today
        | SettingGroup::Alerts
        | SettingGroup::Setup => SETTINGS_UPDATE,
    }
}

/// True when the caller holds `permission` for the whole company (scope ALL). Never logs a denial:
/// it only decides what is shown.
pub async fn holds(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
) -> Result<bool, AppError> {
    if tx.tenant() != caller.principal.tenant {
        tracing::error!("permission lookup in a transaction of another tenant");
        return Err(AppError::internal());
    }
    let grants = caller
        .access
        .grants(tx, &caller.principal, permission)
        .await?;
    Ok(grants.covers(&caller.principal, &Target::Tenant))
}

/// What the caller may do with the keys of each group. `platform.settings.update` keeps changing
/// every key it changed before T-0146 (orch rule: nobody loses a right the spec does not take);
/// a module permission adds the keys of its own group only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SettingRights {
    pub settings_read: bool,
    pub settings_update: bool,
    pub leave: bool,
    pub payroll: bool,
    pub attendance: bool,
    pub discipline: bool,
    pub loans: bool,
    /// [`DEVICE_SETTINGS_CHANGE`] (T-0242 slice 3).
    pub devices: bool,
}

impl SettingRights {
    /// Looks the rights up in the caller's tenant transaction.
    pub async fn of(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<Self, AppError> {
        Ok(SettingRights {
            settings_read: holds(tx, caller, SETTINGS_READ).await?,
            settings_update: holds(tx, caller, SETTINGS_UPDATE).await?,
            leave: holds(tx, caller, LEAVE_SETTINGS_CHANGE).await?,
            payroll: holds(tx, caller, PAYROLL_SETTINGS_CHANGE).await?,
            attendance: holds(tx, caller, ATTENDANCE_SETTINGS_CHANGE).await?,
            discipline: holds(tx, caller, DISCIPLINE_SETTINGS_CHANGE).await?,
            loans: holds(tx, caller, LOANS_SETTINGS_CHANGE).await?,
            devices: holds(tx, caller, DEVICE_SETTINGS_CHANGE).await?,
        })
    }

    fn module(&self, group: SettingGroup) -> bool {
        match group {
            SettingGroup::Leave => self.leave,
            SettingGroup::Payroll => self.payroll,
            SettingGroup::Attendance => self.attendance,
            SettingGroup::Discipline => self.discipline,
            SettingGroup::Loans => self.loans,
            _ => false,
        }
    }

    /// The keys of `group` may be changed. Company profile keys never (own endpoint).
    pub fn can_change(&self, group: SettingGroup) -> bool {
        group != SettingGroup::Company && (self.settings_update || self.module(group))
    }

    /// `key` may be changed: the right of its group, and for a key that changes pay
    /// ([`PAY_AFFECTING_KEYS`]) also the payroll-component right unless the caller holds
    /// `platform.settings.update` (card T-0158, s379-1).
    /// A self-punch key ([`SHIFT_MANAGER_KEYS`]) needs the shift manager's right in every case (T-0242), the device
    /// binding key ([`DEVICE_MANAGER_KEYS`]) the device manager's.
    pub fn can_change_key(&self, def: &SettingDef) -> bool {
        self.can_change(def.group)
            && (self.settings_update || self.payroll || !PAY_AFFECTING_KEYS.contains(&def.key))
            && (self.attendance || !SHIFT_MANAGER_KEYS.contains(&def.key))
            && (self.devices || !DEVICE_MANAGER_KEYS.contains(&def.key))
    }

    /// The keys of `group` may be read: `platform.settings.read`, or a change right on the group.
    pub fn can_read(&self, group: SettingGroup) -> bool {
        group != SettingGroup::Company && (self.settings_read || self.can_change(group))
    }

    pub fn reads_any(&self) -> bool {
        SETTINGS.iter().any(|def| self.can_read(def.group))
    }

    pub fn changes_any(&self) -> bool {
        SETTINGS.iter().any(|def| self.can_change(def.group))
    }
}

/// The audit actions of a settings change (their `after_data` is `{key: value}`).
pub const CHANGE_ACTIONS: [Action; 2] = [SETTING_UPDATE, SECURITY_SETTING_UPDATE];

/// The latest audited change of every key that was ever changed (who-changed lives in the audit
/// log, migration 0008 rule). Names are left null (see [`SettingChanger`]).
pub async fn latest_changes(
    tx: &mut TenantTx,
) -> Result<BTreeMap<String, (Timestamp, Option<SettingChanger>)>, AppError> {
    let latest = audit::latest::latest_per_field(tx, "tenant_setting", &CHANGE_ACTIONS).await?;
    Ok(latest
        .into_iter()
        .map(|(key, change)| {
            let by = change.membership_id.map(|membership_id| SettingChanger {
                membership_id,
                display_name_ar: None,
                display_name_en: None,
            });
            (key, (change.at, by))
        })
        .collect())
}

/// One change of a settings update. `value: null` (or no `value`) restores the default.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettingChange {
    pub key: String,
    #[serde(default)]
    pub value: Option<Value>,
}

/// Every setting of the screen (not the `company.*` profile keys), without change meta. Needs
/// `platform.settings.read`. For services that read whole groups (alerts); the API lists with
/// [`list_visible_settings`].
pub async fn list_settings(
    database: &Database,
    caller: &Caller<'_>,
) -> Result<Vec<SettingView>, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, SETTINGS_READ).await?;
    let stored = load_stored(&mut tx).await?;
    tx.commit().await?;
    Ok(views(&stored))
}

/// The settings of every group the caller may read ([`SettingRights::can_read`]), with
/// `can_change` and the latest change (names null). 403 when no group is readable.
pub async fn list_visible_settings(
    database: &Database,
    caller: &Caller<'_>,
) -> Result<Vec<SettingView>, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    let rights = SettingRights::of(&mut tx, caller).await?;
    if !rights.reads_any() {
        tracing::info!("access denied: no settings group readable");
        return Err(AccessDenied.into());
    }
    let stored = load_stored(&mut tx).await?;
    let latest = latest_changes(&mut tx).await?;
    tx.commit().await?;
    Ok(views(&stored)
        .into_iter()
        .filter(|view| rights.can_read(view.group))
        .map(|mut view| {
            view.can_change = definition(&view.key).is_some_and(|def| rights.can_change_key(def));
            if let Some((at, by)) = latest.get(&view.key) {
                view.changed_at = Some(*at);
                view.changed_by.clone_from(by);
            }
            view
        })
        .collect())
}

/// Applies `changes` atomically: all valid or none, one audit event per changed key, in the same
/// transaction. Needs, per key, the change right of its group ([`SettingRights::can_change`]):
/// no right on any group → 403 before validation; a key outside the caller's rights → 403 with
/// field error `changes[i].key` NOT_ALLOWED, nothing changed. Returns every setting after the change.
pub async fn update_settings(
    database: &Database,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    changes: &[SettingChange],
) -> Result<Vec<SettingView>, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    let rights = SettingRights::of(&mut tx, caller).await?;
    if !rights.changes_any() {
        tracing::info!("access denied: no settings group changeable");
        return Err(AccessDenied.into());
    }
    validate_changes(changes)?;
    check_rights(&rights, changes)?;
    let mut stored = load_stored_for_update(&mut tx).await?;
    let before = stored.clone();
    for change in changes {
        // Setting the default value IS restoring the default: no row is kept for it, so a
        // stored row always means "differs from the default".
        let value = change.value.clone().filter(|value| {
            Some(value)
                != definition(&change.key)
                    .map(SettingDef::default_value)
                    .as_ref()
        });
        match value {
            Some(value) => stored.insert(change.key.clone(), value),
            None => stored.remove(&change.key),
        };
    }
    check_consistency(&stored, changes)?;

    let actor = Actor::from_principal(&caller.principal);
    for change in changes {
        let key = change.key.as_str();
        if before.get(key) == stored.get(key) {
            continue; // nothing changes: no write, no audit event
        }
        write_value(&mut tx, key, stored.get(key)).await?;
        audit::record(
            &mut tx,
            &actor,
            meta,
            AuditEvent {
                action: audit_action(key),
                entity_type: "tenant_setting",
                entity_id: None,
                before: Some(single(key, effective(&before, key))),
                after: Some(single(key, effective(&stored, key))),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(views(&stored))
}

/// The keys another module changes through its own endpoint and permission (card T-0173 S1). They
/// are in group COMPANY, so the settings API neither lists nor changes them.
pub const OWN_ENDPOINT_KEYS: [&str; 5] = [
    EMAIL_ENABLED,
    EMAIL_KIND_LIST,
    EMAIL_TRANSPORT,
    EMAIL_DIGEST_HOUR,
    EMAIL_WEEKLY_DAY,
];

/// The values of `keys` (stored, or the default) in the transaction's tenant, in the same order.
/// Only [`OWN_ENDPOINT_KEYS`]; the owning module checks its own permission first.
pub async fn own_endpoint_values(tx: &mut TenantTx, keys: &[&str]) -> Result<Vec<Value>, AppError> {
    if !keys.iter().all(|key| OWN_ENDPOINT_KEYS.contains(key)) {
        tracing::error!("read of a key that has no own endpoint");
        return Err(AppError::internal());
    }
    let stored = load_stored(tx).await?;
    Ok(keys.iter().map(|key| effective(&stored, key)).collect())
}

/// Writes [`OWN_ENDPOINT_KEYS`] for the module that owns them, AFTER it checked its own
/// permission, in its transaction. Each value is checked by its definition (400 with the key as the
/// field); a value equal to the default restores the default. One `tenancy.setting.update` audit
/// event per changed key, like every other setting.
pub async fn write_own_endpoint_keys(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    changes: &[(&str, Value)],
) -> Result<(), AppError> {
    let mut problems = Vec::new();
    for (key, value) in changes {
        match definition(key).filter(|_| OWN_ENDPOINT_KEYS.contains(key)) {
            None => {
                tracing::error!("write of a key that has no own endpoint");
                return Err(AppError::internal());
            }
            Some(def) => {
                if let Err(code) = def.check(value) {
                    problems.push(field_error(*key, code));
                }
            }
        }
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let before = load_stored_for_update(tx).await?;
    for (key, value) in changes {
        let new = Some(value.clone())
            .filter(|value| Some(value) != definition(key).map(SettingDef::default_value).as_ref());
        if before.get(*key) == new.as_ref() {
            continue;
        }
        write_value(tx, key, new.as_ref()).await?;
        audit::record(
            tx,
            actor,
            meta,
            AuditEvent {
                action: SETTING_UPDATE,
                entity_type: "tenant_setting",
                entity_id: None,
                before: Some(single(key, effective(&before, key))),
                after: Some(single(key, value.clone())),
            },
        )
        .await?;
    }
    Ok(())
}

/// The audit action of a change to `key`: a security alert for security settings.
pub fn audit_action(key: &str) -> Action {
    match definition(key) {
        Some(def) if def.group == SettingGroup::Security => SECURITY_SETTING_UPDATE,
        _ => SETTING_UPDATE,
    }
}

// --- storage (shared with the company profile) --------------------------------------------------

pub(crate) type Stored = BTreeMap<String, Value>;

/// `{key: value}` — the audit before/after of one setting.
pub(crate) fn single(key: &str, value: Value) -> Value {
    let mut object = serde_json::Map::new();
    object.insert(key.to_owned(), value);
    Value::Object(object)
}

/// The stored (non-default) values of the transaction's tenant.
pub(crate) async fn load_stored(tx: &mut TenantTx) -> Result<Stored, AppError> {
    let rows = sqlx::query("SELECT key, value FROM tenant_settings WHERE tenant_id = $1")
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("load settings"))?;
    to_stored(rows)
}

/// Class key (first half) of the per-tenant advisory lock that serializes settings writers. The
/// second half is `hashtext(tenant_id::text)`; a hash collision only serializes two tenants.
pub const SETTINGS_WRITE_LOCK_CLASS: i32 = 0x5e77_0001;

/// Same as [`load_stored`] for writers: first takes the tenant's settings write lock (held until
/// the transaction ends), so concurrent writers run one after the other and each validates the
/// cross-setting rules (e.g. week start is not a weekend day) against the latest committed values.
/// `FOR UPDATE` alone is not enough: a key still at its default has no row to lock.
pub(crate) async fn load_stored_for_update(tx: &mut TenantTx) -> Result<Stored, AppError> {
    sqlx::query("SELECT pg_advisory_xact_lock($1, hashtext($2::uuid::text))")
        .bind(SETTINGS_WRITE_LOCK_CLASS)
        .bind(tx.tenant().tenant_id.as_uuid())
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock settings"))?;
    let rows =
        sqlx::query("SELECT key, value FROM tenant_settings WHERE tenant_id = $1 FOR UPDATE")
            .bind(tx.tenant().tenant_id.as_uuid())
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("load settings"))?;
    to_stored(rows)
}

fn to_stored(rows: Vec<sqlx::postgres::PgRow>) -> Result<Stored, AppError> {
    let mut stored = Stored::new();
    for row in rows {
        let key: String = row
            .try_get("key")
            .map_err(query_failed("read setting key"))?;
        let value: Value = row
            .try_get("value")
            .map_err(query_failed("read setting value"))?;
        // A key or value the code no longer accepts falls back to the default (never trusted).
        if definition(&key).is_some_and(|def| def.check(&value).is_ok()) {
            stored.insert(key, value);
        }
    }
    Ok(stored)
}

/// The stored value, or the default.
pub(crate) fn effective(stored: &Stored, key: &str) -> Value {
    stored
        .get(key)
        .cloned()
        .or_else(|| definition(key).map(SettingDef::default_value))
        .unwrap_or(Value::Null)
}

/// Stores `value` for `key` (insert or update), or deletes the row when `value` is `None`.
pub(crate) async fn write_value(
    tx: &mut TenantTx,
    key: &str,
    value: Option<&Value>,
) -> Result<(), AppError> {
    let tenant_id = *tx.tenant().tenant_id.as_uuid();
    match (value, definition(key)) {
        (Some(value), Some(def)) => {
            sqlx::query(
                "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (tenant_id, key) DO UPDATE SET value = EXCLUDED.value",
            )
            .bind(tenant_id)
            .bind(key)
            .bind(def.value_type.db_name())
            .bind(value)
            .execute(&mut **tx)
            .await
            .map_err(query_failed("write setting"))?;
        }
        (None, _) => {
            sqlx::query("DELETE FROM tenant_settings WHERE tenant_id = $1 AND key = $2")
                .bind(tenant_id)
                .bind(key)
                .execute(&mut **tx)
                .await
                .map_err(query_failed("reset setting"))?;
        }
        (Some(_), None) => {
            tracing::error!("write of an unknown setting key");
            return Err(AppError::internal());
        }
    }
    Ok(())
}

fn views(stored: &Stored) -> Vec<SettingView> {
    SETTINGS
        .iter()
        .filter(|def| def.group != SettingGroup::Company)
        .map(|def| SettingView {
            key: def.key.to_owned(),
            group: def.group,
            value_type: def.value_type,
            value: effective(stored, def.key),
            default_value: def.default_value(),
            is_default: !stored.contains_key(def.key),
            can_change: false,
            changed_at: None,
            changed_by: None,
        })
        .collect()
}

/// Every (known, deduplicated) key must be one the caller may change ([`SettingRights::can_change_key`]).
fn check_rights(rights: &SettingRights, changes: &[SettingChange]) -> Result<(), AppError> {
    let problems: Vec<_> = changes
        .iter()
        .enumerate()
        .filter(|(_, change)| {
            definition(&change.key).is_some_and(|def| !rights.can_change_key(def))
        })
        .map(|(index, _)| field_error(format!("changes[{index}].key"), "NOT_ALLOWED"))
        .collect();
    if problems.is_empty() {
        return Ok(());
    }
    tracing::info!("access denied: a setting outside the caller's groups");
    let mut error = AppError::from(AccessDenied);
    error.details = problems;
    Err(error)
}

fn validate_changes(changes: &[SettingChange]) -> Result<(), AppError> {
    let mut problems = Vec::new();
    if changes.is_empty() {
        problems.push(field_error("changes", "EMPTY"));
    }
    let mut seen = HashSet::new();
    for (index, change) in changes.iter().enumerate() {
        let key_field = format!("changes[{index}].key");
        let Some(def) = definition(&change.key).filter(|d| d.group != SettingGroup::Company) else {
            problems.push(field_error(key_field, "UNKNOWN_SETTING"));
            continue;
        };
        if !seen.insert(def.key) {
            problems.push(field_error(key_field, "DUPLICATE"));
            continue;
        }
        if let Some(value) = &change.value
            && let Err(code) = def.check(value)
        {
            problems.push(field_error(format!("changes[{index}].value"), code));
        } else if def.key == LEAVE_HALF_DAY_ENABLED
            && !HALF_DAY_ATTENDANCE_READY
            && change.value == Some(Value::Bool(true))
        {
            problems.push(field_error(
                format!("changes[{index}].value"),
                HALF_DAY_NEEDS_S2,
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// Rules across keys, checked on the values as they will be after the change.
fn check_consistency(stored: &Stored, changes: &[SettingChange]) -> Result<(), AppError> {
    let idle = effective(stored, SESSION_IDLE_MINUTES).as_i64();
    let absolute = effective(stored, SESSION_ABSOLUTE_MINUTES).as_i64();
    let week_start = effective(stored, WEEK_START).as_i64();
    let weekend = effective(stored, WEEKEND_DAYS);
    let mut problems = Vec::new();
    let blame = |keys: &[&str], problems: &mut Vec<_>| {
        // Point at the changed key that took part (the first one in the request).
        if let Some(index) = changes.iter().position(|c| keys.contains(&c.key.as_str())) {
            problems.push(field_error(
                format!("changes[{index}].value"),
                "INCONSISTENT",
            ));
        }
    };
    if idle > absolute {
        blame(
            &[SESSION_IDLE_MINUTES, SESSION_ABSOLUTE_MINUTES],
            &mut problems,
        );
    }
    let week_start_is_weekend = weekend
        .as_array()
        .is_some_and(|days| days.iter().any(|d| d.as_i64() == week_start));
    if week_start_is_weekend {
        blame(&[WEEK_START, WEEKEND_DAYS], &mut problems);
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

// --- value checks ---------------------------------------------------------------------------------

fn one_of(value: &Value, allowed: &[&str]) -> Result<(), &'static str> {
    match value.as_str() {
        Some(text) if allowed.contains(&text) => Ok(()),
        _ => Err("INVALID_VALUE"),
    }
}

fn punch_reminder_minutes_check(value: &Value) -> Result<(), &'static str> {
    let (min, max) = PUNCH_REMINDER_MINUTES_RANGE;
    int_in(value, min, max)
}

fn int_in(value: &Value, min: i64, max: i64) -> Result<(), &'static str> {
    match value.as_i64() {
        Some(n) if (min..=max).contains(&n) => Ok(()),
        Some(_) => Err("OUT_OF_RANGE"),
        None => Err("INVALID_VALUE"),
    }
}

/// IANA zone id shape (`Area/Location[/Sub]`, e.g. `Asia/Riyadh`), at most 64 characters. The
/// zone database itself is not embedded: an unknown but well-formed id is accepted.
fn check_timezone(value: &Value) -> Result<(), &'static str> {
    let Some(zone) = value.as_str() else {
        return Err("INVALID_VALUE");
    };
    let parts: Vec<&str> = zone.split('/').collect();
    let part_ok = |part: &&str| {
        part.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
    };
    if zone.len() <= 64 && (2..=3).contains(&parts.len()) && parts.iter().all(part_ok) {
        Ok(())
    } else {
        Err("INVALID_VALUE")
    }
}

/// One `YYYY-MM-DD/YYYY-MM-DD` Ramadan range (`from <= to`, at most 40 days).
pub fn parse_ramadan_range(text: &str) -> Option<(chrono::NaiveDate, chrono::NaiveDate)> {
    let (from, to) = text.split_once('/')?;
    let parse = |t: &str| {
        (t.len() == 10)
            .then(|| chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").ok())
            .flatten()
    };
    let (from, to) = (parse(from)?, parse(to)?);
    (from <= to && (to - from).num_days() < 40).then_some((from, to))
}

/// Up to 20 valid, non-overlapping Ramadan ranges.
fn check_ramadan_ranges(value: &Value) -> Result<(), &'static str> {
    let Some(items) = value.as_array() else {
        return Err("INVALID_VALUE");
    };
    if items.len() > RAMADAN_RANGES_MAX_COUNT {
        return Err("OUT_OF_RANGE");
    }
    let mut ranges = Vec::new();
    for item in items {
        let range = item
            .as_str()
            .and_then(parse_ramadan_range)
            .ok_or("INVALID_VALUE")?;
        ranges.push(range);
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[1].0 <= pair[0].1) {
        return Err("DUPLICATE");
    }
    Ok(())
}

/// 0 to 6 distinct ISO weekdays (a company has at least one working day).
fn check_weekend_days(value: &Value) -> Result<(), &'static str> {
    let Some(days) = value.as_array() else {
        return Err("INVALID_VALUE");
    };
    let mut seen = HashSet::new();
    for day in days {
        match day.as_i64() {
            Some(d) if (1..=7).contains(&d) => {
                if !seen.insert(d) {
                    return Err("DUPLICATE");
                }
            }
            Some(_) => return Err("OUT_OF_RANGE"),
            None => return Err("INVALID_VALUE"),
        }
    }
    if days.len() > 6 {
        return Err("OUT_OF_RANGE");
    }
    Ok(())
}

/// 1–5 distinct whole days, each 1–365 (an empty list is refused: the alerts need a lead).
fn check_lead_days(value: &Value) -> Result<(), &'static str> {
    let Some(days) = value.as_array() else {
        return Err("INVALID_VALUE");
    };
    if days.is_empty() || days.len() > ALERT_LEAD_DAYS_MAX_COUNT {
        return Err("OUT_OF_RANGE");
    }
    let (min, max) = ALERT_LEAD_DAYS_RANGE;
    let mut seen = HashSet::new();
    for day in days {
        match day.as_i64() {
            Some(d) if (min..=max).contains(&d) => {
                if !seen.insert(d) {
                    return Err("DUPLICATE");
                }
            }
            Some(_) => return Err("OUT_OF_RANGE"),
            None => return Err("INVALID_VALUE"),
        }
    }
    Ok(())
}

/// Distinct daily-scan kind codes. NOT_SWITCHABLE for the bank-account change alert; INVALID_VALUE
/// for any other code (personal event kinds are never switchable).
fn check_disabled_kinds(value: &Value) -> Result<(), &'static str> {
    let Some(kinds) = value.as_array() else {
        return Err("INVALID_VALUE");
    };
    let mut seen = HashSet::new();
    for kind in kinds {
        match kind.as_str() {
            Some(code) if ALERT_NOT_SWITCHABLE_KINDS.contains(&code) => {
                return Err("NOT_SWITCHABLE");
            }
            Some(code) if ALERT_SWITCHABLE_KINDS.contains(&code) => {
                if !seen.insert(code) {
                    return Err("DUPLICATE");
                }
            }
            _ => return Err("INVALID_VALUE"),
        }
    }
    Ok(())
}

/// The lead days of a checked list, largest first.
fn lead_days(value: &Value) -> Vec<u16> {
    let mut days: Vec<u16> = value
        .as_array()
        .map(|days| {
            days.iter()
                .filter_map(|d| d.as_u64().and_then(|d| u16::try_from(d).ok()))
                .collect()
        })
        .unwrap_or_default();
    days.sort_unstable_by(|a, b| b.cmp(a));
    days.dedup();
    days
}

/// Empty (not set), or up to [`PRIVACY_CONTACT_MAX`] characters without control characters.
fn check_privacy_contact(value: &Value) -> Result<(), &'static str> {
    let Some(text) = value.as_str() else {
        return Err("INVALID_VALUE");
    };
    if text.chars().any(char::is_control) {
        Err("INVALID_VALUE")
    } else if text.chars().count() > PRIVACY_CONTACT_MAX {
        Err("OUT_OF_RANGE")
    } else {
        Ok(())
    }
}

/// 1 to 200 characters, not only spaces, no control characters (same bounds as `tenants.name_*`).
pub(crate) fn check_display_name(value: &Value) -> Result<(), &'static str> {
    let Some(name) = value.as_str() else {
        return Err("INVALID_VALUE");
    };
    let length = name.chars().count();
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        Err("INVALID_VALUE")
    } else if length > 200 {
        Err("OUT_OF_RANGE")
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punch_position_retention_and_privacy_contacts() {
        let retention =
            definition(PUNCH_POSITION_RETENTION_DAYS).map(|def| (def.group, def.default_value()));
        assert_eq!(retention, Some((SettingGroup::Attendance, json!(180))));
        let check = |key: &str, value: Value| definition(key).map(|def| def.check(&value));
        assert_eq!(
            check(PUNCH_POSITION_RETENTION_DAYS, json!(29)),
            Some(Err("OUT_OF_RANGE"))
        );
        assert_eq!(
            check(PUNCH_POSITION_RETENTION_DAYS, json!(30)),
            Some(Ok(()))
        );
        assert_eq!(
            check(PUNCH_POSITION_RETENTION_DAYS, json!(180)),
            Some(Ok(()))
        );
        assert_eq!(
            check(PUNCH_POSITION_RETENTION_DAYS, json!(181)),
            Some(Err("OUT_OF_RANGE"))
        );
        assert_eq!(
            check(PUNCH_POSITION_RETENTION_DAYS, json!("90")),
            Some(Err("INVALID_VALUE"))
        );
        assert_eq!(retention_days_of(&json!(90)), 90);
        assert_eq!(retention_days_of(&json!(500)), 180);
        assert_eq!(retention_days_of(&Value::Null), 180);
        for key in [PRIVACY_CONTACT, PRIVACY_DPO_CONTACT] {
            assert_eq!(
                definition(key).map(|def| def.group),
                Some(SettingGroup::General)
            );
            assert_eq!(check(key, json!("")), Some(Ok(())));
            assert_eq!(check(key, json!("privacy@example.test")), Some(Ok(())));
            assert_eq!(
                check(key, json!("x".repeat(201))),
                Some(Err("OUT_OF_RANGE"))
            );
            assert_eq!(check(key, json!("a\u{7}b")), Some(Err("INVALID_VALUE")));
            assert_eq!(check(key, json!(5)), Some(Err("INVALID_VALUE")));
        }
    }

    #[test]
    fn alert_lead_days_are_checked_and_sorted() {
        assert_eq!(check_lead_days(&json!([60, 30, 7])), Ok(()));
        assert_eq!(check_lead_days(&json!([1])), Ok(()));
        assert_eq!(check_lead_days(&json!([365, 1])), Ok(()));
        assert_eq!(check_lead_days(&json!([])), Err("OUT_OF_RANGE"));
        assert_eq!(
            check_lead_days(&json!([1, 2, 3, 4, 5, 6])),
            Err("OUT_OF_RANGE")
        );
        assert_eq!(check_lead_days(&json!([0])), Err("OUT_OF_RANGE"));
        assert_eq!(check_lead_days(&json!([366])), Err("OUT_OF_RANGE"));
        assert_eq!(check_lead_days(&json!([30, 30])), Err("DUPLICATE"));
        assert_eq!(check_lead_days(&json!(["30"])), Err("INVALID_VALUE"));
        assert_eq!(check_lead_days(&json!(30)), Err("INVALID_VALUE"));
        assert_eq!(lead_days(&json!([7, 60, 30])), vec![60, 30, 7]);
        assert_eq!(check_disabled_kinds(&json!([])), Ok(()));
        assert_eq!(
            check_disabled_kinds(&json!(["DOCUMENT_EXPIRING", "APPROVAL_PENDING_LONG"])),
            Ok(())
        );
        assert_eq!(
            check_disabled_kinds(&json!(["BANK_ACCOUNT_CHANGED"])),
            Err("NOT_SWITCHABLE")
        );
        assert_eq!(
            check_disabled_kinds(&json!(["LETTER_READY"])),
            Err("INVALID_VALUE")
        );
        assert_eq!(
            check_disabled_kinds(&json!(["CONTRACT_ENDING", "CONTRACT_ENDING"])),
            Err("DUPLICATE")
        );
        assert_eq!(check_disabled_kinds(&json!("x")), Err("INVALID_VALUE"));
        let wait = definition(ALERT_CUSTODY_ACK_DAYS).unwrap();
        assert_eq!(wait.check(&json!(0)), Err("OUT_OF_RANGE"));
        assert_eq!(wait.check(&json!(91)), Err("OUT_OF_RANGE"));
        assert_eq!(wait.default_value(), json!(3));
    }

    #[test]
    fn every_default_passes_its_own_check_except_unset_profile_names() {
        for def in SETTINGS {
            let default = def.default_value();
            if def.key.starts_with("company.") {
                assert_eq!(default, Value::Null);
            } else {
                assert_eq!(def.check(&default), Ok(()), "{}", def.key);
            }
        }
    }

    /// T-0173: the e-mail keys have their own endpoint (group COMPANY), and their checks.
    #[test]
    fn email_keys_are_own_endpoint_keys_with_checks() {
        for key in OWN_ENDPOINT_KEYS {
            assert_eq!(
                definition(key).unwrap().group,
                SettingGroup::Company,
                "{key}"
            );
        }
        let kinds = definition(EMAIL_KIND_LIST).unwrap();
        assert_eq!(kinds.check(&json!([])), Ok(()));
        assert_eq!(kinds.check(&json!(["LETTER_READY"])), Ok(()));
        assert_eq!(kinds.check(&json!(["NOPE"])), Err("INVALID_VALUE"));
        assert_eq!(
            kinds.check(&json!(["LETTER_READY", "LETTER_READY"])),
            Err("DUPLICATE")
        );
        let hour = definition(EMAIL_DIGEST_HOUR).unwrap();
        assert_eq!(hour.check(&json!(23)), Ok(()));
        assert_eq!(hour.check(&json!(24)), Err("OUT_OF_RANGE"));
        let day = definition(EMAIL_WEEKLY_DAY).unwrap();
        assert_eq!(day.check(&json!(6)), Ok(()));
        assert_eq!(day.check(&json!(7)), Err("OUT_OF_RANGE"));
        assert_eq!(
            definition(EMAIL_TRANSPORT).unwrap().check(&json!("SMTP")),
            Err("INVALID_VALUE")
        );
    }

    /// T-0149: nothing is deducted until the company chooses, and every stored value is read back.
    #[test]
    fn sheet_policy_defaults_and_choices() {
        let default = |key: &str| {
            SETTINGS
                .iter()
                .find(|def| def.key == key)
                .map(SettingDef::default_value)
                .unwrap()
        };
        assert_eq!(
            sheet_policy_of(default),
            SheetPolicy {
                attendance_source: SheetAttendanceSource::ConfirmedSheet,
                late_deduction: SheetDeductionRule::None,
                late_allowance_minutes: 0,
                late_rounding_minutes: 0,
                early_leave_deduction: SheetDeductionRule::Unset,
                short_hours_deduction: SheetDeductionRule::Unset,
                missing_punch_deduction: SheetDeductionRule::Unset,
                open_exceptions: SheetOpenExceptionsRule::Warn,
                close_day: None,
                difference_recovery: SheetDifferenceRecovery::OneByOne,
            }
        );
        let chosen = sheet_policy_of(|key| match key {
            ATTENDANCE_SOURCE => json!("LIVE"),
            LATE_ROUNDING_MINUTES => json!(10),
            EARLY_LEAVE_DEDUCTION | LATE_DEDUCTION => json!("MINUTE_RATE"),
            SHORT_HOURS_DEDUCTION | MISSING_PUNCH_DEDUCTION => json!("NONE"),
            SHEET_OPEN_EXCEPTIONS => json!("STOP"),
            SHEET_CLOSE_DAY => json!("25"),
            ATTENDANCE_DIFFERENCE_RECOVERY => json!("OFF"),
            other => default(other),
        });
        assert_eq!(chosen.attendance_source, SheetAttendanceSource::Live);
        assert_eq!(chosen.late_rounding_minutes, 10);
        assert_eq!(chosen.late_deduction, SheetDeductionRule::MinuteRate);
        assert_eq!(chosen.early_leave_deduction, SheetDeductionRule::MinuteRate);
        assert_eq!(chosen.short_hours_deduction, SheetDeductionRule::None);
        assert_eq!(chosen.missing_punch_deduction, SheetDeductionRule::None);
        assert_eq!(chosen.open_exceptions, SheetOpenExceptionsRule::Stop);
        assert_eq!(chosen.close_day, Some(25));
        assert_eq!(chosen.difference_recovery, SheetDifferenceRecovery::Off);
    }

    /// T-0254 S1: no window by default (nothing changes on upgrade); 0 is a limit, -1 none.
    #[test]
    fn leave_request_window_defaults_and_choices() {
        let default = |key: &str| {
            SETTINGS
                .iter()
                .find(|def| def.key == key)
                .map(SettingDef::default_value)
                .unwrap()
        };
        assert_eq!(
            leave_request_window_of(default),
            LeaveRequestWindow::default()
        );
        let chosen = leave_request_window_of(|key| match key {
            LEAVE_REQUEST_MAX_PAST_DAYS => json!(0),
            LEAVE_REQUEST_MAX_FUTURE_DAYS => json!(90),
            other => default(other),
        });
        assert_eq!(
            chosen,
            LeaveRequestWindow {
                max_past_days: Some(0),
                max_future_days: Some(90),
            }
        );
    }

    #[test]
    fn keys_are_unique_and_match_the_table_check() {
        let mut keys = HashSet::new();
        for def in SETTINGS {
            assert!(keys.insert(def.key), "duplicate {}", def.key);
            assert!(def.key.len() <= 100);
            for segment in def.key.split('.') {
                assert!(segment.as_bytes()[0].is_ascii_lowercase(), "{}", def.key);
                assert!(
                    segment
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                    "{}",
                    def.key
                );
            }
        }
    }

    #[test]
    fn value_checks() {
        let cases: [(&str, Value, Result<(), &str>); 99] = [
            (LEAVE_RETURN_CONFIRMATION_TYPES, json!([]), Ok(())),
            (
                LEAVE_RETURN_CONFIRMATION_TYPES,
                json!(["annual", "own_2"]),
                Ok(()),
            ),
            (
                LEAVE_RETURN_CONFIRMATION_TYPES,
                json!(["annual", "annual"]),
                Err("INVALID_VALUE"),
            ),
            (
                LEAVE_RETURN_CONFIRMATION_TYPES,
                json!(["Annual leave"]),
                Err("INVALID_VALUE"),
            ),
            (LEAVE_RETURN_CONFIRMATION_REQUIRED, json!(true), Ok(())),
            (
                LEAVE_RETURN_CONFIRMATION_REQUIRED,
                json!(1),
                Err("INVALID_VALUE"),
            ),
            (LEAVE_FOLLOW_UP_DAYS, json!(0), Ok(())),
            (LEAVE_FOLLOW_UP_DAYS, json!(30), Ok(())),
            (LEAVE_FOLLOW_UP_DAYS, json!(31), Err("OUT_OF_RANGE")),
            (LEAVE_HALF_DAY_ENABLED, json!(true), Ok(())),
            (LEAVE_HALF_DAY_ENABLED, json!("on"), Err("INVALID_VALUE")),
            (LEAVE_REQUEST_MAX_PAST_DAYS, json!(-1), Ok(())),
            (LEAVE_REQUEST_MAX_PAST_DAYS, json!(0), Ok(())),
            (LEAVE_REQUEST_MAX_PAST_DAYS, json!(3650), Ok(())),
            (LEAVE_REQUEST_MAX_PAST_DAYS, json!(-2), Err("OUT_OF_RANGE")),
            (
                LEAVE_REQUEST_MAX_FUTURE_DAYS,
                json!(3651),
                Err("OUT_OF_RANGE"),
            ),
            (
                LEAVE_REQUEST_MAX_FUTURE_DAYS,
                json!("30"),
                Err("INVALID_VALUE"),
            ),
            (CASH_EXEMPTION_REFERENCE, json!(""), Ok(())),
            (CASH_EXEMPTION_REFERENCE, json!("M-1448/12"), Ok(())),
            (
                CASH_EXEMPTION_REFERENCE,
                json!(" M-1"),
                Err("INVALID_VALUE"),
            ),
            (CASH_EXEMPTION_DATE, json!(""), Ok(())),
            (CASH_EXEMPTION_DATE, json!("2026-12-01"), Ok(())),
            (
                CASH_EXEMPTION_DATE,
                json!("2026-13-01"),
                Err("INVALID_VALUE"),
            ),
            (SICK_PAPER_LESS_CHOSEN, json!("yes"), Err("INVALID_VALUE")),
            (OVERTIME_WHOLE_FORMULA, json!(true), Ok(())),
            (OVERTIME_WHOLE_FORMULA, json!("yes"), Err("INVALID_VALUE")),
            (ANNUAL_AVAILABILITY, json!("ACCRUED"), Ok(())),
            (BALANCE_YEAR, json!("CUSTOM"), Ok(())),
            (BALANCE_YEAR, json!("FISCAL"), Err("INVALID_VALUE")),
            (BALANCE_YEAR_START, json!("04-01"), Ok(())),
            (BALANCE_YEAR_START, json!("02-29"), Err("INVALID_VALUE")),
            (BALANCE_YEAR_START, json!("4-1"), Err("INVALID_VALUE")),
            (ANNUAL_YEAR_END, json!("RESET"), Ok(())),
            (ANNUAL_YEAR_END, json!("LAPSE"), Err("INVALID_VALUE")),
            (ANNUAL_AVAILABILITY, json!("FULL_YEAR"), Ok(())),
            (
                ANNUAL_AVAILABILITY,
                json!("full_year"),
                Err("INVALID_VALUE"),
            ),
            (RECEIPT_REMINDER_DAYS, json!(30), Ok(())),
            (RECEIPT_REMINDER_DAYS, json!(0), Err("OUT_OF_RANGE")),
            (SHORT_ABSENCE_MONTH_MINUTES, json!(0), Ok(())),
            (SHORT_ABSENCE_MONTH_MINUTES, json!(240), Ok(())),
            (
                SHORT_ABSENCE_MONTH_MINUTES,
                json!(6_001),
                Err("OUT_OF_RANGE"),
            ),
            (SHORT_ABSENCE_OVER_LIMIT, json!("STOP"), Ok(())),
            (
                SHORT_ABSENCE_OVER_LIMIT,
                json!("NONE"),
                Err("INVALID_VALUE"),
            ),
            (OVERTIME_TIME_OFF_VALID_DAYS, json!(90), Ok(())),
            (OVERTIME_TIME_OFF_VALID_DAYS, json!(0), Err("OUT_OF_RANGE")),
            (
                OVERTIME_TIME_OFF_VALID_DAYS,
                json!(366),
                Err("OUT_OF_RANGE"),
            ),
            (OVERTIME_DAY_HOURS, json!("EIGHT_OR_CONTRACT"), Ok(())),
            (OVERTIME_DAY_HOURS, json!("CONTRACT"), Ok(())),
            (OVERTIME_DAY_HOURS, json!(8), Err("INVALID_VALUE")),
            (SHEET_CLOSE_DAY, json!("MONTH_END"), Ok(())),
            (SHEET_CLOSE_DAY, json!("25"), Ok(())),
            (SHEET_CLOSE_DAY, json!("29"), Err("INVALID_VALUE")),
            (SHEET_CLOSE_DAY, json!(25), Err("INVALID_VALUE")),
            (ATTENDANCE_DIFFERENCE_RECOVERY, json!("OFF"), Ok(())),
            (ATTENDANCE_SOURCE, json!("LIVE"), Ok(())),
            (ATTENDANCE_SOURCE, json!("SHEET"), Err("INVALID_VALUE")),
            (EARLY_LEAVE_DEDUCTION, json!("MINUTE_RATE"), Ok(())),
            (EARLY_LEAVE_DEDUCTION, json!("DAY"), Err("INVALID_VALUE")),
            (SHORT_HOURS_DEDUCTION, json!("NONE"), Ok(())),
            (SHORT_HOURS_DEDUCTION, json!(1), Err("INVALID_VALUE")),
            (MISSING_PUNCH_DEDUCTION, json!("NONE"), Ok(())),
            // A day somebody settled as not worked, never minutes (T-0280).
            (MISSING_PUNCH_DEDUCTION, json!("DAY_RATE"), Ok(())),
            (LATE_DEDUCTION, json!("DAY_RATE"), Err("INVALID_VALUE")),
            (
                MISSING_PUNCH_DEDUCTION,
                json!("MINUTE_RATE"),
                Err("INVALID_VALUE"),
            ),
            (SHEET_OPEN_EXCEPTIONS, json!("STOP"), Ok(())),
            (SHEET_OPEN_EXCEPTIONS, json!("BLOCK"), Err("INVALID_VALUE")),
            (LATE_ROUNDING_MINUTES, json!(0), Ok(())),
            (LATE_ROUNDING_MINUTES, json!(15), Ok(())),
            (LATE_ROUNDING_MINUTES, json!(7), Err("OUT_OF_RANGE")),
            (LATE_ROUNDING_MINUTES, json!(-5), Err("OUT_OF_RANGE")),
            (LATE_ROUNDING_MINUTES, json!("5"), Err("INVALID_VALUE")),
            (
                ATTENDANCE_DIFFERENCE_RECOVERY,
                json!("ALWAYS"),
                Err("INVALID_VALUE"),
            ),
            (RAMADAN_RANGES, json!(["2027-02-08/2027-03-09"]), Ok(())),
            (
                RAMADAN_RANGES,
                json!(["2027-02-08/2027-04-09"]),
                Err("INVALID_VALUE"),
            ),
            (
                RAMADAN_RANGES,
                json!(["2027-03-09/2027-02-08"]),
                Err("INVALID_VALUE"),
            ),
            (
                RAMADAN_RANGES,
                json!(["2027-02-08/2027-03-09", "2027-03-01/2027-03-05"]),
                Err("DUPLICATE"),
            ),
            (NOTIFY_ON_PUBLISH, json!("no"), Err("INVALID_VALUE")),
            (SHOW_BIRTHDAYS, json!(true), Ok(())),
            (SHOW_BIRTHDAYS, json!("yes"), Err("INVALID_VALUE")),
            (ANNUAL_CARRY_OVER_MAX_DAYS, json!(0), Ok(())),
            (ANNUAL_CARRY_OVER_MAX_DAYS, json!(366), Ok(())),
            (ANNUAL_CARRY_OVER_MAX_DAYS, json!(367), Err("OUT_OF_RANGE")),
            (ANNUAL_CARRY_OVER_MAX_DAYS, json!(-1), Err("OUT_OF_RANGE")),
            (TIMEZONE, json!("Asia/Riyadh"), Ok(())),
            (TIMEZONE, json!("America/Argentina/Buenos_Aires"), Ok(())),
            (TIMEZONE, json!("riyadh"), Err("INVALID_VALUE")),
            (TIMEZONE, json!("Asia/Riyadh; DROP"), Err("INVALID_VALUE")),
            (CURRENCY, json!("USD"), Err("INVALID_VALUE")),
            (DEFAULT_LANGUAGE, json!("en"), Ok(())),
            (WEEK_START, json!(0), Err("OUT_OF_RANGE")),
            (WEEK_START, json!("7"), Err("INVALID_VALUE")),
            (WEEKEND_DAYS, json!([]), Ok(())),
            (WEEKEND_DAYS, json!([5, 5]), Err("DUPLICATE")),
            (
                WEEKEND_DAYS,
                json!([1, 2, 3, 4, 5, 6, 7]),
                Err("OUT_OF_RANGE"),
            ),
            (WEEKEND_DAYS, json!([8]), Err("OUT_OF_RANGE")),
            (SESSION_IDLE_MINUTES, json!(4), Err("OUT_OF_RANGE")),
            (SESSION_IDLE_MINUTES, json!(30.5), Err("INVALID_VALUE")),
            (PASSWORD_MIN_LENGTH, json!(11), Err("OUT_OF_RANGE")),
            (MFA_POLICY, json!("ALL_USERS"), Ok(())),
        ];
        for (key, value, expected) in cases {
            assert_eq!(
                definition(key).unwrap().check(&value),
                expected,
                "{key} {value}"
            );
        }
    }

    #[test]
    fn session_bounds_follow_spec_g4() {
        // Spec platform-core §13 G4: idle 5–60 min, absolute 1–24 h. Last allowed value ok,
        // next value OUT_OF_RANGE (PR #180 B1).
        let cases: [(&str, i64, Result<(), &str>); 8] = [
            (SESSION_IDLE_MINUTES, 4, Err("OUT_OF_RANGE")),
            (SESSION_IDLE_MINUTES, 5, Ok(())),
            (SESSION_IDLE_MINUTES, 60, Ok(())),
            (SESSION_IDLE_MINUTES, 61, Err("OUT_OF_RANGE")),
            (SESSION_ABSOLUTE_MINUTES, 59, Err("OUT_OF_RANGE")),
            (SESSION_ABSOLUTE_MINUTES, 60, Ok(())),
            (SESSION_ABSOLUTE_MINUTES, 1440, Ok(())),
            (SESSION_ABSOLUTE_MINUTES, 1441, Err("OUT_OF_RANGE")),
        ];
        for (key, value, expected) in cases {
            assert_eq!(
                definition(key).unwrap().check(&json!(value)),
                expected,
                "{key} {value}"
            );
        }
    }

    #[test]
    fn security_settings_are_audited_as_security_alerts() {
        for def in SETTINGS {
            let action = audit_action(def.key);
            if def.group == SettingGroup::Security {
                assert_eq!(action, SECURITY_SETTING_UPDATE, "{}", def.key);
                assert_eq!(action.category(), audit::SECURITY_ALERT);
            } else {
                assert_eq!(action, SETTING_UPDATE, "{}", def.key);
            }
        }
        for key in [SESSION_IDLE_MINUTES, SESSION_ABSOLUTE_MINUTES, MFA_POLICY] {
            assert_eq!(audit_action(key), SECURITY_SETTING_UPDATE, "{key}");
        }
    }

    #[test]
    fn each_group_has_the_change_permission_of_spec_08() {
        use SettingGroup as G;
        let expected = [
            (G::General, "platform.settings.update"),
            (G::Dates, "platform.settings.update"),
            (G::WorkDays, "platform.settings.update"),
            (G::Security, "platform.settings.update"),
            (G::Today, "platform.settings.update"),
            (G::Alerts, "platform.settings.update"),
            (G::Setup, "platform.settings.update"),
            (G::Leave, "leave.type.manage"),
            (G::Payroll, "payroll.component.manage"),
            (G::Attendance, "time.shift.manage"),
            (G::Discipline, "discipline.rule.manage"),
            (G::Loans, "loans.loan.manage"),
        ];
        for (group, code) in expected {
            assert_eq!(change_permission(group).to_string(), code, "{group:?}");
        }
        assert_eq!(definition(LATE_DEDUCTION).unwrap().group, G::Attendance);
        assert_eq!(definition(OVERTIME_DAY_HOURS).unwrap().group, G::Payroll);
        assert_eq!(
            definition(LATE_ALLOWANCE_MINUTES).unwrap().group,
            G::Attendance
        );
        assert_eq!(definition(SETUP_CHECKLIST_HIDDEN).unwrap().group, G::Setup);
    }

    #[test]
    fn rights_matrix_per_group() {
        use SettingGroup as G;
        let groups = [
            G::General,
            G::Dates,
            G::WorkDays,
            G::Security,
            G::Leave,
            G::Today,
            G::Payroll,
            G::Alerts,
            G::Discipline,
            G::Attendance,
            G::Setup,
        ];
        // `platform.settings.update` keeps every group it had before T-0146.
        let admin = SettingRights {
            settings_read: true,
            settings_update: true,
            ..SettingRights::default()
        };
        for group in groups {
            assert!(
                admin.can_change(group) && admin.can_read(group),
                "{group:?}"
            );
        }
        assert!(!admin.can_change(G::Company) && !admin.can_read(G::Company));

        // A payroll officer: only the payroll keys, read and change (spec 08 §9 check 2).
        let payroll = SettingRights {
            payroll: true,
            ..SettingRights::default()
        };
        for group in groups {
            let mine = group == G::Payroll;
            assert_eq!(payroll.can_change(group), mine, "{group:?}");
            assert_eq!(payroll.can_read(group), mine, "{group:?}");
        }
        let error = check_rights(
            &payroll,
            &[
                SettingChange {
                    key: LATE_ALLOWANCE_MINUTES.into(),
                    value: None,
                },
                SettingChange {
                    key: WEEKEND_DAYS.into(),
                    value: Some(json!([5, 6])),
                },
            ],
        )
        .unwrap_err();
        assert_eq!(error.code, kernel::ErrorCode::Forbidden);
        let fields: Vec<(String, String)> = error
            .details
            .into_iter()
            .map(|d| (d.field, d.code))
            .collect();
        assert_eq!(
            fields,
            [
                ("changes[0].key".into(), "NOT_ALLOWED".into()),
                ("changes[1].key".into(), "NOT_ALLOWED".into()),
            ]
        );

        // Read alone changes nothing; a module right adds exactly its own group.
        let reader = SettingRights {
            settings_read: true,
            ..SettingRights::default()
        };
        assert!(reader.reads_any() && !reader.changes_any());
        for (rights, group) in [
            (
                SettingRights {
                    leave: true,
                    ..SettingRights::default()
                },
                G::Leave,
            ),
            (
                SettingRights {
                    attendance: true,
                    ..SettingRights::default()
                },
                G::Attendance,
            ),
            (
                SettingRights {
                    discipline: true,
                    ..SettingRights::default()
                },
                G::Discipline,
            ),
        ] {
            for other in groups {
                assert_eq!(
                    rights.can_change(other),
                    other == group,
                    "{group:?} {other:?}"
                );
            }
            // Security keys never follow a module permission (stricter audit action stays).
            assert!(!rights.can_change(G::Security));
        }
        assert!(!SettingRights::default().reads_any());
    }

    #[test]
    fn pay_affecting_attendance_keys_also_need_the_payroll_right() {
        let def = |key: &str| *definition(key).unwrap();
        let shift_manager = SettingRights {
            attendance: true,
            ..SettingRights::default()
        };
        // The shift manager changes the attendance group, but not the keys that change pay.
        assert!(shift_manager.can_change(SettingGroup::Attendance));
        for key in PAY_AFFECTING_KEYS {
            assert_eq!(def(key).group, SettingGroup::Attendance, "{key}");
            assert!(!shift_manager.can_change_key(&def(key)), "{key}");
        }
        assert!(shift_manager.can_change_key(&def(NOTIFY_ON_PUBLISH)));
        let error = check_rights(
            &shift_manager,
            &[
                SettingChange {
                    key: NOTIFY_ON_PUBLISH.into(),
                    value: Some(json!(false)),
                },
                SettingChange {
                    key: LATE_DEDUCTION.into(),
                    value: Some(json!("MINUTE_RATE")),
                },
            ],
        )
        .unwrap_err();
        let fields: Vec<String> = error.details.into_iter().map(|d| d.field).collect();
        assert_eq!(fields, ["changes[1].key"]);

        // With the payroll-component right as well, or as settings admin: allowed.
        for rights in [
            SettingRights {
                attendance: true,
                payroll: true,
                ..SettingRights::default()
            },
            SettingRights {
                settings_update: true,
                ..SettingRights::default()
            },
        ] {
            for key in PAY_AFFECTING_KEYS {
                assert!(rights.can_change_key(&def(key)), "{key}");
            }
        }
        // The payroll right alone never opens the attendance group.
        let payroll = SettingRights {
            payroll: true,
            ..SettingRights::default()
        };
        assert!(!payroll.can_change_key(&def(LATE_DEDUCTION)));
    }

    #[test]
    fn self_punch_keys_need_the_shift_manager_right_even_for_a_settings_admin() {
        let def = |key: &str| *definition(key).unwrap();
        let settings_admin = SettingRights {
            settings_update: true,
            ..SettingRights::default()
        };
        let shift_manager = SettingRights {
            attendance: true,
            ..SettingRights::default()
        };
        for key in SHIFT_MANAGER_KEYS {
            assert_eq!(def(key).group, SettingGroup::Attendance, "{key}");
            assert!(!settings_admin.can_change_key(&def(key)), "{key}");
            assert!(shift_manager.can_change_key(&def(key)), "{key}");
        }
        assert!(settings_admin.can_change_key(&def(NOTIFY_ON_PUBLISH)));
        assert_eq!(def(SELF_PUNCH_ENABLED).default_value(), json!(false));
        assert_eq!(def(SELF_PUNCH_MAX_ACCURACY_M).default_value(), json!(100));
        for (value, ok) in [(19, false), (20, true), (500, true), (501, false)] {
            assert_eq!(
                def(SELF_PUNCH_MAX_ACCURACY_M).check(&json!(value)).is_ok(),
                ok,
                "{value}"
            );
        }
        assert!(def(SELF_PUNCH_ENABLED).check(&json!("yes")).is_err());
        // T-0244 S6: off unless the company turns it on, and not a pay rule.
        assert_eq!(def(SHEET_REVIEW_BY_CHAIN).default_value(), json!(false));
        assert!(def(SHEET_REVIEW_BY_CHAIN).check(&json!("ON")).is_err());
        assert!(!PAY_AFFECTING_KEYS.contains(&SHEET_REVIEW_BY_CHAIN));
    }

    #[test]
    fn punch_reminders_are_off_by_default_and_take_minutes() {
        let def = |key: &str| *definition(key).unwrap();
        for key in PUNCH_REMINDER_KEYS {
            assert_eq!(def(key).group, SettingGroup::Attendance, "{key}");
            assert_eq!(def(key).default_value(), json!(0), "{key}");
            for (value, ok) in [(-1, false), (0, true), (120, true), (121, false)] {
                assert_eq!(def(key).check(&json!(value)).is_ok(), ok, "{key} {value}");
            }
            assert_eq!(def(key).check(&json!("5")), Err("INVALID_VALUE"), "{key}");
        }
        assert!(!PunchReminderMinutes::default().any());
    }

    #[test]
    fn the_binding_mode_needs_the_device_right_and_knows_three_values() {
        let def = *definition(DEVICE_BINDING_MODE).unwrap();
        assert_eq!(def.group, SettingGroup::Attendance);
        assert_eq!(def.default_value(), json!("OFF"));
        for (value, ok) in [
            (json!("OFF"), true),
            (json!("BLOCK_PUNCH"), true),
            (json!("BLOCK_APP"), true),
            (json!("block_app"), false),
            (json!(true), false),
        ] {
            assert_eq!(def.check(&value).is_ok(), ok, "{value}");
        }
        let hr_without_devices = SettingRights {
            settings_update: true,
            attendance: true,
            ..SettingRights::default()
        };
        assert!(!hr_without_devices.can_change_key(&def));
        let device_manager = SettingRights {
            attendance: true,
            devices: true,
            ..SettingRights::default()
        };
        assert!(device_manager.can_change_key(&def));
        // The device right alone opens no attendance key.
        let devices_only = SettingRights {
            devices: true,
            ..SettingRights::default()
        };
        assert!(!devices_only.can_change_key(&def));
        assert_eq!(
            DeviceBindingMode::from_code("BLOCK_PUNCH"),
            Some(DeviceBindingMode::BlockPunch)
        );
        assert_eq!(DeviceBindingMode::from_code("ON"), None);
    }

    #[test]
    fn roster_notification_is_an_attendance_rule() {
        assert_eq!(
            definition(NOTIFY_ON_PUBLISH).unwrap().group,
            SettingGroup::Attendance
        );
        assert_eq!(
            definition(RAMADAN_RANGES).unwrap().group,
            SettingGroup::WorkDays
        );
    }

    #[test]
    fn change_validation_names_fields_not_values() {
        let changes = [
            SettingChange {
                key: "general.timezone".into(),
                value: Some(json!(1)),
            },
            SettingChange {
                key: "Not A Key".into(),
                value: None,
            },
            SettingChange {
                key: COMPANY_DISPLAY_NAME_AR.into(),
                value: Some(json!("x")),
            },
            SettingChange {
                key: "general.timezone".into(),
                value: None,
            },
        ];
        let details = validate_changes(&changes).unwrap_err().details;
        let got: Vec<(String, String)> = details.into_iter().map(|d| (d.field, d.code)).collect();
        assert_eq!(
            got,
            [
                ("changes[0].value".into(), "INVALID_VALUE".into()),
                ("changes[1].key".into(), "UNKNOWN_SETTING".into()),
                ("changes[2].key".into(), "UNKNOWN_SETTING".into()),
                ("changes[3].key".into(), "DUPLICATE".into()),
            ]
        );
        assert!(validate_changes(&[]).is_err());
    }

    #[test]
    fn half_day_leave_cannot_be_switched_on_before_attendance_reads_it() {
        let change = |value: Option<Value>| {
            [SettingChange {
                key: LEAVE_HALF_DAY_ENABLED.into(),
                value,
            }]
        };
        let details = validate_changes(&change(Some(json!(true))))
            .unwrap_err()
            .details;
        let got: Vec<(String, String)> = details.into_iter().map(|d| (d.field, d.code)).collect();
        assert_eq!(
            got,
            [("changes[0].value".to_owned(), HALF_DAY_NEEDS_S2.to_owned())]
        );
        // Off and back to the default stay possible.
        assert!(validate_changes(&change(Some(json!(false)))).is_ok());
        assert!(validate_changes(&change(None)).is_ok());
    }

    #[test]
    fn cross_key_rules() {
        // With the G4 bounds idle (≤ 60) can no longer exceed absolute (≥ 60) through the API;
        // the rule stays as defence in depth and is tested on a raw map.
        let mut stored = Stored::new();
        stored.insert(SESSION_IDLE_MINUTES.into(), json!(60));
        stored.insert(SESSION_ABSOLUTE_MINUTES.into(), json!(30));
        let changes = [SettingChange {
            key: SESSION_ABSOLUTE_MINUTES.into(),
            value: Some(json!(60)),
        }];
        assert!(check_consistency(&stored, &changes).is_err());

        let mut stored = Stored::new();
        stored.insert(WEEKEND_DAYS.into(), json!([7]));
        let changes = [SettingChange {
            key: WEEKEND_DAYS.into(),
            value: Some(json!([7])),
        }];
        assert!(
            check_consistency(&stored, &changes).is_err(),
            "week start (Sunday) is a weekend day"
        );
        assert!(check_consistency(&Stored::new(), &[]).is_ok());
    }

    #[test]
    fn display_names() {
        assert_eq!(check_display_name(&json!("Synthetic Trading Co.")), Ok(()));
        assert_eq!(check_display_name(&json!("   ")), Err("INVALID_VALUE"));
        assert_eq!(check_display_name(&json!("a\nb")), Err("INVALID_VALUE"));
        assert_eq!(
            check_display_name(&json!("x".repeat(201))),
            Err("OUT_OF_RANGE")
        );
    }
}
