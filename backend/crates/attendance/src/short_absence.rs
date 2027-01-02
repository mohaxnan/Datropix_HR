//! Short absences (card T-0207): an employee, or HR for him, asks to be away for some hours of ONE
//! work day, or for the whole of it (T-0237). Asking writes the absence and its approvals request (type [`APPROVAL_TYPE_CODE`]) in one
//! transaction; the decision comes back through [`crate::decision`].
//!
//! - Approved: the monthly sheet does not count those hours as late, early leave or short hours
//!   ([`crate::compute::Away`]). On a confirmed day that becomes a difference. Payroll reads both
//!   the same way (T-0149 part 3, [`crate::report::ComputedDay::settled`]).
//! - The whole day is asked for as such (`whole_day`), and only when his excuse policy allows it. Approved: the day
//!   without a punch is an absence that deducts nothing and that nobody has to answer; no leave balance is used. A
//!   leave on that day wins. Hours that only add up to the whole day are refused, and a day without a single punch
//!   stays an absence when only hours of it were approved.
//! - The company sets a limit of minutes per month, which warns or stops. Requests that wait count.
//! - While it waits it is cancelled in its approval request. Once approved, the employee takes it back
//!   before it begins, HR ([`SHEET_MANAGE`]) at any time, nobody his own after it began.
//! - Reasons are free text under RLS: never logged, in a notice, in the audit log or in the request.
//! - Since T-0237 slice 2 the employee's excuse policy is read ([`crate::policies::excuse_verdict`]): the kind
//!   the hours make on the schedule (late arrival, early leave, middle of the day), the reason kind (personal or
//!   work) and the limits of that reason alone. A company without excuse policies is as before.
//! - Before the decision the request shows what an approval changes ([`ShortAbsenceDayEffect`]): the minutes of
//!   the day before and after, and the month so far. The figures are kept with the request and written again
//!   when the approval is applied. Minutes only: payroll prices them.

use std::collections::HashMap;

use access::Caller;
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::BuiltinType;
use approvals::requests::SubmitInput;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use db::TenantTx;
use jobs::{DomainEvent, EventType};
use kernel::{AppError, CivilDate, ErrorCode, FieldError, PageInfo, PageRequest, Timestamp};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::book::{load_book, unit_chains};
use crate::compute::{Away, DayStatus, OpenMode, PlanKind};
use crate::corrections::{decode_cursor, resolve_employee};
use crate::half_leave::day_leave;
use crate::policies::{
    ExcuseAsk, ExcuseKind, ExcusePolicyProblem, ExcuseReasonKind, ExcuseRemaining, ExcuseUsage,
    excuse_remaining, excuse_verdict,
};
use crate::report::{ComputedDay, compute_days_as_if};
use crate::roster_requests::{OpenRequest, RosterRequestKind};
use crate::sheet::{FactDays, SheetDifferenceCause, SheetShortAbsence, fact_changed};
use crate::zones::{LocationZones, may_be_on_work_date};
use crate::{
    ATTENDANCE_READ, AbsenceCalendar, Attendance, CORRECTION_SUBMIT, MODULE, PayrollLocks,
    SHEET_MANAGE, SheetPorts, ensure_setup, field_error, invalid, query_failed,
    require_on_employee,
};

/// The approvals request type of short absences.
pub const APPROVAL_TYPE_CODE: &str = "short_absence";
pub const SUBMITTED: Action = Action::new("time.short_absence.submit");
pub const DECIDED: Action = Action::new("time.short_absence.decide");
pub const WITHDRAWN: Action = Action::new("time.short_absence.withdraw");
/// A waiting absence was closed because the shift of its day was removed in the roster (T-0262 S3).
pub const CLOSED: Action = Action::new("time.short_absence.close");
/// How far ahead it can be asked for: the schedule of the day must be known.
pub const MAX_DAYS_AHEAD: i64 = 62;
const ENTITY_TYPE: &str = "time_short_absence";
const MAX_REASON: usize = 500;
/// The state change of a record, as the task engine reads it (`tasks::engine::RECORD_STATE_CHANGED`).
const RECORD_STATE_CHANGED: EventType = EventType::from_static("record.state_changed");

macro_rules! absence_columns {
    () => {
        "id, employee_id, work_date, starts_at, ends_at, minutes, month_minutes, limit_minutes, reason, status, \
         approval_request_id, requested_by_membership_id, decided_at, withdrawn_at, withdrawn_by_membership_id, \
         withdraw_reason, created_at, kind, reason_kind, policy_id, effect"
    };
}

/// The built-in approvals type. Default path: the direct manager (2 days, then HR administrators).
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "استئذان",
        name_en: "Short absence",
        default_steps: vec![StepSpec {
            actor: StepActor::DirectManager,
            membership_id: None,
            role_code: None,
            manager_level: Some(1),
            sla_days: 2,
            on_timeout: OnTimeout::Escalate,
            if_no_actor: None,
            reassign_to_membership_id: None,
        }],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ShortAbsenceStatus {
    /// In approval (or returned to the requester for changes).
    Pending,
    Approved,
    Rejected,
    /// Cancelled before it was decided.
    Cancelled,
    /// Approved, then taken back.
    Withdrawn,
}

impl ShortAbsenceStatus {
    pub const ALL: [ShortAbsenceStatus; 5] = [
        ShortAbsenceStatus::Pending,
        ShortAbsenceStatus::Approved,
        ShortAbsenceStatus::Rejected,
        ShortAbsenceStatus::Cancelled,
        ShortAbsenceStatus::Withdrawn,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            ShortAbsenceStatus::Pending => "PENDING",
            ShortAbsenceStatus::Approved => "APPROVED",
            ShortAbsenceStatus::Rejected => "REJECTED",
            ShortAbsenceStatus::Cancelled => "CANCELLED",
            ShortAbsenceStatus::Withdrawn => "WITHDRAWN",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.db_value() == value)
    }
}

/// A new short absence.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ShortAbsenceInput {
    /// The employee; omit for yourself (your user must be linked to an employee).
    pub employee_id: Option<Uuid>,
    /// The work day: past, or at most 62 days ahead.
    pub work_date: CivilDate,
    /// Its Saudi date is the work date or the next day (night shift); the same for `ends_at`. Both are required for
    /// hours, and left out with `whole_day`.
    #[serde(default)]
    pub starts_at: Option<Timestamp>,
    #[serde(default)]
    pub ends_at: Option<Timestamp>,
    /// The whole work day instead of hours of it: the kind FULL_DAY of the excuse policy.
    #[serde(default)]
    pub whole_day: bool,
    /// 1–500 characters.
    pub reason: String,
    /// PERSONAL when left out. The employee's excuse policy limits each reason kind separately.
    #[serde(default)]
    pub reason_kind: Option<ExcuseReasonKind>,
}

/// The minutes of one day that count against him.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShortAbsenceDayFigures {
    /// No punch at all on a work day: the day is an absence, whatever hours are approved inside it. False when the
    /// whole day is approved: nothing is deducted for it.
    pub absent: bool,
    pub late_minutes: i64,
    pub early_leave_minutes: i64,
    /// Scheduled minutes not worked.
    pub short_minutes: i64,
    /// Minutes that approved short absences cover: allowed, and not in the three numbers above.
    pub allowed_minutes: i64,
    /// Of the late, early-leave and short minutes, those the company's attendance rules take from pay (each
    /// only when its rule deducts; before the month's late allowance). Minutes, not money: payroll prices them.
    pub deducted_minutes: i64,
}

/// What approving a short absence changes, in minutes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShortAbsenceDayEffect {
    /// The day as it is counted without this request; null while the day is not over (nothing is counted yet).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub before: Option<ShortAbsenceDayFigures>,
    /// The day with this request approved; null while the day is not over.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub after: Option<ShortAbsenceDayFigures>,
    /// Minutes of his other short absences in the month of the day, waiting or approved.
    pub month_excuse_minutes: i64,
    /// His late minutes in the month of the day so far (days that are over), without this request.
    pub month_late_minutes: i64,
    /// When these figures were counted: when it was asked for, and again when the approval was applied.
    pub as_of: Timestamp,
}

/// The excuse policy that applies to the employee and what it leaves of the reason kind asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShortAbsenceExcusePolicy {
    /// Null: the company has no excuse policy yet (nothing is limited).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub policy_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name: Option<String>,
    /// What is left for this reason kind before this request.
    pub remaining: ExcuseRemaining,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShortAbsence {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub work_date: CivilDate,
    pub starts_at: Timestamp,
    pub ends_at: Timestamp,
    /// The scheduled minutes it covers, as counted when it was asked for.
    pub minutes: i64,
    /// The minutes asked for in that month with this one, when it was asked for.
    pub month_minutes: i64,
    /// The company's monthly limit at that time; null = no limit.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub limit_minutes: Option<i64>,
    /// `month_minutes` is above the limit.
    pub over_limit: bool,
    pub reason: String,
    pub status: ShortAbsenceStatus,
    /// The approvals request (decide / cancel / history at `/v1/approvals/requests/{id}`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub requested_by_membership_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    /// WITHDRAWN only.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub withdrawal: Option<ShortAbsenceWithdrawal>,
    pub created_at: Timestamp,
    /// What the hours are on the schedule of the day. Null on a request from before policies were read. The
    /// four fields from here are always sent (not required in the contract so that older mocks stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub kind: Option<ExcuseKind>,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub reason_kind: Option<ExcuseReasonKind>,
    /// The excuse policy that was read when it was asked for; null when the company had none.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub policy_id: Option<Uuid>,
    /// What an approval changes. PENDING read alone (`getShortAbsence`): counted now. Otherwise as kept: when it
    /// was asked for, and for an approved one when the approval was applied.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub effect: Option<ShortAbsenceDayEffect>,
}

/// Who took an approved short absence back, when and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShortAbsenceWithdrawal {
    pub withdrawn_at: Timestamp,
    pub withdrawn_by_membership_id: Uuid,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShortAbsencePage {
    pub items: Vec<ShortAbsence>,
    pub page: PageInfo,
}

/// Take an approved short absence back.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ShortAbsenceWithdrawInput {
    /// 3–300 characters; the employee can read it.
    pub reason: String,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct ShortAbsenceFilter {
    /// One employee (scope-checked); omit for the whole company (company-wide read), otherwise your own.
    pub employee_id: Option<Uuid>,
    pub status: Option<ShortAbsenceStatus>,
}

/// What is asked for, before it is sent.
#[derive(Debug, Clone, Copy)]
pub struct PreviewQuery {
    pub employee_id: Option<Uuid>,
    pub work_date: CivilDate,
    pub hours: Option<(Timestamp, Timestamp)>,
    /// The whole work day; `hours` is then None.
    pub whole_day: bool,
    pub reason_kind: ExcuseReasonKind,
}

/// The day, the company's limit, and whether the request would be accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShortAbsencePreview {
    pub employee_id: Uuid,
    pub work_date: CivilDate,
    /// The work periods of the day; one wide window when the pattern has no fixed times. Empty when it
    /// is no work day for him.
    pub periods: Vec<ShortAbsencePeriod>,
    /// The scheduled minutes the hours cover; null without hours, or when they cover none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub minutes: Option<i64>,
    /// Minutes already approved or waiting in the month of the day, without this one.
    pub month_minutes: i64,
    /// Null = no limit.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub limit_minutes: Option<i64>,
    /// With this one the month is above the limit.
    pub over_limit: bool,
    /// What happens above the limit, also before it is reached: true = the request is refused, false =
    /// the company only warns, or has no limit (T-0230).
    #[serde(default)]
    pub limit_stops: bool,
    /// Why sending it would be refused; null = it would be accepted.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem: Option<ShortAbsenceProblem>,
    pub effect: ShortAbsenceEffect,
    /// What the hours are on the schedule of the day; null without hours. The fields from here are always sent
    /// (not required in the contract so that older mocks stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub kind: Option<ExcuseKind>,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub reason_kind: ExcuseReasonKind,
    /// His excuse policy and what is left of this reason kind; null when it is no work day for him, or when the
    /// company has excuse policies and none covers him.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub policy: Option<ShortAbsenceExcusePolicy>,
    /// Why his excuse policy would refuse it; null = it allows it. Beside `problem`: either one refuses.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub policy_problem: Option<ExcusePolicyProblem>,
    /// What an approval would change; null without hours that cover scheduled time.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub day_effect: Option<ShortAbsenceDayEffect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ShortAbsencePeriod {
    pub starts_at: Timestamp,
    pub ends_at: Timestamp,
}

/// Why a short absence cannot be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ShortAbsenceProblem {
    /// Rest day, holiday, approved leave, no work pattern, exempt from punching, or not employed. For the whole day
    /// also a pattern of hours per week: a day of it has no hours of its own.
    NotAWorkDay,
    OutsideWorkHours,
    /// The hours leave nothing of the day: ask for the whole day (`whole_day`), or for a leave.
    WholeDay,
    /// Another one of his waits or is approved for a part of these hours.
    Overlaps,
    /// Above the monthly limit, and the company stops there.
    MonthlyLimit,
}

impl ShortAbsenceProblem {
    fn refusal(self) -> AppError {
        match self {
            ShortAbsenceProblem::NotAWorkDay => invalid("work_date", "NOT_A_WORK_DAY"),
            ShortAbsenceProblem::OutsideWorkHours => invalid("starts_at", "OUTSIDE_WORK_HOURS"),
            ShortAbsenceProblem::WholeDay => invalid("ends_at", "WHOLE_DAY"),
            ShortAbsenceProblem::Overlaps => refused(
                ErrorCode::Conflict,
                ("starts_at", "OVERLAPS"),
                "Another short absence already covers a part of these hours.",
            ),
            ShortAbsenceProblem::MonthlyLimit => refused(
                ErrorCode::Conflict,
                ("minutes", "MONTHLY_LIMIT"),
                "This is above the company's monthly limit for short absences.",
            ),
        }
    }
}

/// The refusal of the excuse policy. A limit says what is left of it.
fn policy_refusal(problem: ExcusePolicyProblem, left: ExcuseRemaining) -> AppError {
    let over = |pair: (&str, &str), left: Option<i64>, of_what: &str| {
        let message = format!(
            "Above what the attendance policy allows: {} {of_what} left.",
            left.unwrap_or(0)
        );
        refused(ErrorCode::Conflict, pair, &message)
    };
    match problem {
        ExcusePolicyProblem::NoPolicy => invalid("employee_id", "NO_POLICY"),
        ExcusePolicyProblem::KindNotAllowed => invalid("starts_at", "KIND_NOT_ALLOWED"),
        ExcusePolicyProblem::ReasonNotAllowed => invalid("reason_kind", "REASON_NOT_ALLOWED"),
        ExcusePolicyProblem::TooFarBack => invalid("work_date", "TOO_FAR_BACK"),
        ExcusePolicyProblem::OverDailyMinutes => over(
            ("minutes", "OVER_DAILY_MINUTES"),
            left.daily_minutes,
            "minutes of the day are",
        ),
        ExcusePolicyProblem::OverMonthlyRequests => over(
            ("reason_kind", "OVER_MONTHLY_REQUESTS"),
            left.monthly_requests,
            "requests of the month are",
        ),
        ExcusePolicyProblem::OverMonthlyMinutes => over(
            ("minutes", "OVER_MONTHLY_MINUTES"),
            left.monthly_minutes,
            "minutes of the month are",
        ),
    }
}

/// What the hours are on the schedule of the day: from its start = a late arrival, to its end = an early leave,
/// otherwise out in the middle of the day. `spans` are the work periods of the day.
fn kind_of(spans: &[Away], hours: &Away) -> ExcuseKind {
    let start = spans.iter().map(|span| span.from).min();
    let end = spans.iter().map(|span| span.to).max();
    if start.is_some_and(|start| hours.from <= start) {
        ExcuseKind::LateArrival
    } else if end.is_some_and(|end| hours.to >= end) {
        ExcuseKind::EarlyLeave
    } else {
        ExcuseKind::MidDay
    }
}

fn refused(code: ErrorCode, (field, detail): (&str, &str), message: &str) -> AppError {
    AppError {
        code,
        message: message.to_owned(),
        details: vec![field_error(field, detail)],
    }
}

/// What an approval does on that day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ShortAbsenceEffect {
    /// The month is open: its attendance sheet does not count the hours.
    Sheet,
    /// The sheet is confirmed: HR decides the difference in a later month.
    LaterDifference,
    /// The pay run was sent and the month was never confirmed: nothing changes by itself.
    PayRunClosed,
}

// --- the checks -----------------------------------------------------------------------------------

/// The scheduled time of one day.
struct Day {
    spans: Vec<Away>,
    /// The minutes of work in it.
    whole: i64,
    /// The week has the hours, not the day.
    of_week: bool,
}

/// What is asked for.
#[derive(Debug, Clone, Copy)]
enum Ask {
    Hours(Away),
    WholeDay,
}

/// Hours to be away on a day; `whole_day` = all of its work, whatever its schedule becomes (T-0237).
#[derive(Debug, Clone, Copy)]
pub(crate) struct AskedAway {
    pub hours: Away,
    pub whole_day: bool,
}

impl AskedAway {
    fn of(ask: Ask, day: Option<&Day>) -> Option<Self> {
        match ask {
            Ask::Hours(hours) => Some(AskedAway {
                hours,
                whole_day: false,
            }),
            Ask::WholeDay => {
                let spans = &day?.spans;
                let from = spans.iter().map(|span| span.from).min()?;
                let to = spans.iter().map(|span| span.to).max()?;
                Some(AskedAway {
                    hours: Away { from, to },
                    whole_day: true,
                })
            }
        }
    }
}

/// None when he has nothing to be away from on `date`.
async fn schedule_of(
    module: &Attendance,
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    date: NaiveDate,
) -> Result<Option<Day>, AppError> {
    if date < employee.hire_date || employee.end_date.is_some_and(|end| date > end) {
        return Ok(None);
    }
    let calendar = module.calendar.as_ref();
    if calendar
        .holidays_of(tx, &[employee.id], date, date)
        .await?
        .on(employee.id, date)
    {
        return Ok(None);
    }
    let leaves = calendar
        .approved_leave(tx, &[employee.id], date, date)
        .await?;
    let book = load_book(tx).await?;
    if book.exempt(employee.id, date) {
        return Ok(None);
    }
    let units = unit_chains(tx, std::slice::from_ref(employee)).await?;
    let chain = units.get(&employee.id).map_or(&[][..], Vec::as_slice);
    let resolved = book.resolve(employee.id, chain, date, false);
    let zones = LocationZones::of(tx, &[employee.id]).await?;
    let plan = book.plan(&resolved, date, book.ramadan(employee.id, date));
    let (plan, window) = zones.day(employee.id, plan, date);
    // T-0253 S2: a leave day has nothing to be away from; on a half-day leave only the other half has.
    let leave = day_leave(&leaves, employee.id, date, plan.as_ref());
    if leave.whole {
        return Ok(None);
    }
    let Some(plan) = plan.filter(|plan| plan.work_day) else {
        return Ok(None);
    };
    Ok(Some(match &plan.kind {
        PlanKind::Fixed(periods) => {
            let spans: Vec<Away> = periods
                .iter()
                .map(|period| {
                    let (from, to) = period.bounds_at(date, plan.offset);
                    Away { from, to }
                })
                .flat_map(|span| without(span, leave.away))
                .collect();
            let whole = spans.iter().map(|s| (s.to - s.from).num_minutes()).sum();
            Day {
                spans,
                whole,
                of_week: false,
            }
        }
        PlanKind::Open(open) => {
            let (from, to) = window;
            let whole = match open.mode {
                OpenMode::Daily => open.required_minutes,
                // The week has the hours, not the day: one day cannot take all of them.
                OpenMode::Weekly => open.required_minutes.min(24 * 60),
            };
            Day {
                spans: vec![Away { from, to }],
                whole,
                of_week: open.mode == OpenMode::Weekly,
            }
        }
    }))
}

/// `span` without the hours of a half-day leave: what is left before and after them.
fn without(span: Away, leave: Option<Away>) -> Vec<Away> {
    let Some(leave) = leave else {
        return vec![span];
    };
    let before = Away {
        from: span.from,
        to: span.to.min(leave.from),
    };
    let after = Away {
        from: span.from.max(leave.to),
        to: span.to,
    };
    [before, after]
        .into_iter()
        .filter(|part| part.from < part.to)
        .collect()
}

struct Checked {
    /// The hours asked for; None without any, and for a whole day that is no work day.
    asked: Option<AskedAway>,
    periods: Vec<ShortAbsencePeriod>,
    minutes: Option<i64>,
    /// Of the month, without this one.
    month_minutes: i64,
    limit_minutes: Option<i64>,
    limit_stops: bool,
    problem: Option<ShortAbsenceProblem>,
    kind: Option<ExcuseKind>,
    policy: Option<ShortAbsenceExcusePolicy>,
    policy_problem: Option<ExcusePolicyProblem>,
}

impl Checked {
    fn over_limit(&self) -> bool {
        let with_this = self.month_minutes + self.minutes.unwrap_or(0);
        over(with_this, self.limit_minutes)
    }
}

/// The limit itself is allowed.
fn over(minutes: i64, limit: Option<i64>) -> bool {
    limit.is_some_and(|limit| minutes > limit)
}

async fn check(
    module: &Attendance,
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    date: NaiveDate,
    ask: Option<Ask>,
    reason: ExcuseReasonKind,
) -> Result<Checked, AppError> {
    let policy = tenancy::settings::short_absence_policy(tx).await?;
    let day = schedule_of(module, tx, employee, date).await?;
    let asked = ask.and_then(|ask| AskedAway::of(ask, day.as_ref()));
    let hours = asked.map(|asked| asked.hours);
    let month = date.with_day(1).unwrap_or(date);
    // What counts in the month, what he has on this day, and whether one of them meets these hours
    // (one of the day before may end after midnight).
    let (month_minutes, day_minutes, overlaps): (i64, i64, bool) = sqlx::query_as(
        "SELECT COALESCE(SUM(minutes) FILTER (WHERE work_date >= $4 AND work_date < ($4 + interval '1 month')::date), 0)::bigint, \
         COALESCE(SUM(minutes) FILTER (WHERE work_date = $3), 0)::bigint, \
         COALESCE(bool_or(starts_at < $6 AND ends_at > $5), false) \
         FROM time_short_absences WHERE tenant_id = $1 AND employee_id = $2 AND status IN ('PENDING', 'APPROVED') \
         AND work_date >= $4::date - 1 AND work_date <= ($4::date + interval '1 month')::date",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(date)
    .bind(month)
    .bind(hours.map(|h| h.from))
    .bind(hours.map(|h| h.to))
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read short absences of a month"))?;
    let mut checked = Checked {
        asked,
        periods: Vec::new(),
        minutes: None,
        month_minutes,
        limit_minutes: policy.month_minutes,
        limit_stops: policy.stop && policy.month_minutes.is_some(),
        problem: None,
        kind: None,
        policy: None,
        policy_problem: None,
    };
    let Some(day) = day else {
        checked.problem = Some(ShortAbsenceProblem::NotAWorkDay);
        return Ok(checked);
    };
    // His excuse policy, and what he already has of the SAME reason kind (waiting or approved).
    let excuse = crate::policies::excuse_for(tx, employee, date).await?;
    let used = usage(tx, employee.id, (date, month), reason).await?;
    match excuse.rules() {
        Some(rules) => {
            checked.policy = Some(ShortAbsenceExcusePolicy {
                policy_id: excuse.id(),
                name: excuse.name().map(str::to_owned),
                remaining: excuse_remaining(rules.limits_of(reason), used),
            });
        }
        None => checked.policy_problem = Some(ExcusePolicyProblem::NoPolicy),
    }
    checked.periods = day
        .spans
        .iter()
        .map(|span| ShortAbsencePeriod {
            starts_at: Timestamp::from_datetime(span.from),
            ends_at: Timestamp::from_datetime(span.to),
        })
        .collect();
    let Some(AskedAway { hours, whole_day }) = asked else {
        return Ok(checked);
    };
    let minutes: i64 = if whole_day {
        day.whole
    } else {
        day.spans
            .iter()
            .map(|span| span.minutes_in(hours.from, hours.to))
            .sum()
    };
    checked.minutes = (minutes > 0).then_some(minutes);
    checked.problem = if whole_day && day.of_week {
        Some(ShortAbsenceProblem::NotAWorkDay)
    } else if minutes == 0 {
        Some(ShortAbsenceProblem::OutsideWorkHours)
    } else if overlaps || (whole_day && day_minutes > 0) {
        Some(ShortAbsenceProblem::Overlaps)
    } else if !whole_day && day_minutes + minutes >= day.whole {
        Some(ShortAbsenceProblem::WholeDay)
    } else if policy.stop && checked.over_limit() {
        Some(ShortAbsenceProblem::MonthlyLimit)
    } else {
        None
    };
    if minutes > 0 {
        let kind = if whole_day {
            ExcuseKind::FullDay
        } else {
            kind_of(&day.spans, &hours)
        };
        checked.kind = Some(kind);
        if let Some(rules) = excuse.rules() {
            let ask = ExcuseAsk {
                kind,
                reason,
                minutes,
                days_back: (module.today() - date).num_days().max(0),
            };
            checked.policy_problem = excuse_verdict(rules, ask, used);
        }
    }
    Ok(checked)
}

/// What he has of one reason kind, waiting or approved: in the month of `date` and on `date`. A request from
/// before reason kinds existed counts as personal.
async fn usage(
    tx: &mut TenantTx,
    employee: Uuid,
    (date, month): (NaiveDate, NaiveDate),
    reason: ExcuseReasonKind,
) -> Result<ExcuseUsage, AppError> {
    let (month_requests, month_minutes, day_minutes): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*)::bigint, COALESCE(SUM(minutes), 0)::bigint, \
         COALESCE(SUM(minutes) FILTER (WHERE work_date = $3), 0)::bigint \
         FROM time_short_absences WHERE tenant_id = $1 AND employee_id = $2 AND status IN ('PENDING', 'APPROVED') \
         AND COALESCE(reason_kind, 'PERSONAL') = $5 \
         AND work_date >= $4 AND work_date < ($4 + interval '1 month')::date",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(date)
    .bind(month)
    .bind(reason.db_value())
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read short absences of a reason kind"))?;
    Ok(ExcuseUsage {
        month_requests,
        month_minutes,
        day_minutes,
    })
}

/// The figures of one computed day; `policy` says which minutes the company deducts.
fn figures(day: &ComputedDay, policy: &tenancy::settings::SheetPolicy) -> ShortAbsenceDayFigures {
    let result = day.settled();
    let counted = |rule: tenancy::settings::SheetDeductionRule, minutes: i64| {
        // Nothing is deducted for an exempt day (T-0284).
        if rule == tenancy::settings::SheetDeductionRule::MinuteRate && !day.deduction_exempt {
            minutes
        } else {
            0
        }
    };
    ShortAbsenceDayFigures {
        absent: result.status == DayStatus::Absent && !result.absence_excused,
        late_minutes: result.late_minutes,
        early_leave_minutes: result.early_leave_minutes,
        short_minutes: result.short_minutes,
        allowed_minutes: result.excused_minutes,
        deducted_minutes: counted(policy.late_deduction, result.late_minutes)
            + counted(policy.early_leave_deduction, result.early_leave_minutes)
            + counted(policy.short_hours_deduction, result.short_minutes),
    }
}

/// What [`effect_of`] asks leave and payroll.
fn ports(module: &Attendance) -> (&dyn AbsenceCalendar, &dyn PayrollLocks) {
    (module.calendar.as_ref(), module.payroll_locks.as_ref())
}

/// What approving `asked` on `date` changes, at `now`: the day as it is counted and as it would be, and the
/// month so far. `except` = the request itself, left out of the month's other excuses. With `asked` = None the
/// day is read as it stands (an absence that is already approved).
async fn effect_of(
    (calendar, payroll): (&dyn AbsenceCalendar, &dyn PayrollLocks),
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    (date, asked): (NaiveDate, Option<AskedAway>),
    except: Option<Uuid>,
    now: DateTime<Utc>,
) -> Result<ShortAbsenceDayEffect, AppError> {
    let month = date.with_day(1).unwrap_or(date);
    let month_end = month
        .checked_add_months(chrono::Months::new(1))
        .and_then(|next| next.pred_opt())
        .unwrap_or(month);
    // Only days that are over are counted: a day still running has no result yet.
    let today = approvals::saudi_date(now);
    let last = today.pred_opt().unwrap_or(today).min(month_end);
    let people = std::slice::from_ref(employee);
    // The minutes his pay group takes, as his sheet counts them.
    let (sheet, _) = crate::sheet::sheet_of_day(payroll, tx, employee, date).await?;
    let rules = crate::sheet::policy_at(payroll, tx, (employee.id, sheet), now).await?;
    let as_it_is = compute_days_as_if(calendar, tx, people, (month, last), Some(now), None).await?;
    let as_it_is = as_it_is.get(&employee.id).map_or(&[][..], Vec::as_slice);
    let of_day = |days: &[ComputedDay]| {
        days.iter()
            .find(|day| day.date == date)
            .map(|day| figures(day, &rules))
    };
    let before = of_day(as_it_is);
    let after = match (asked, before) {
        (Some(asked), Some(_)) => {
            let also = Some((employee.id, date, asked));
            let as_if =
                compute_days_as_if(calendar, tx, people, (month, last), Some(now), also).await?;
            of_day(as_if.get(&employee.id).map_or(&[][..], Vec::as_slice))
        }
        (_, before) => before,
    };
    let month_excuse_minutes: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(minutes), 0)::bigint FROM time_short_absences \
         WHERE tenant_id = $1 AND employee_id = $2 AND status IN ('PENDING', 'APPROVED') \
         AND work_date >= $3 AND work_date < ($3 + interval '1 month')::date AND ($4::uuid IS NULL OR id <> $4)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(month)
    .bind(except)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read other short absences of a month"))?;
    Ok(ShortAbsenceDayEffect {
        before,
        after,
        month_excuse_minutes,
        month_late_minutes: as_it_is.iter().map(|day| day.settled().late_minutes).sum(),
        as_of: Timestamp::from_datetime(now),
    })
}

/// The hours as sent, or the field errors.
fn hours_of(
    module: &Attendance,
    date: NaiveDate,
    hours: Option<(Timestamp, Timestamp)>,
) -> Result<Option<Away>, Vec<FieldError>> {
    let mut problems = Vec::new();
    if date > module.today() + Duration::days(MAX_DAYS_AHEAD) {
        problems.push(field_error("work_date", "TOO_FAR_AHEAD"));
    }
    let hours = hours.map(|(from, to)| Away {
        from: from.as_datetime(),
        to: to.as_datetime(),
    });
    if let Some(hours) = &hours {
        if hours.to <= hours.from {
            problems.push(field_error("ends_at", "BEFORE_START"));
        }
        for (field, at) in [("starts_at", hours.from), ("ends_at", hours.to)] {
            // In no time zone on the work date; the employee's own zone: [`own_work_date`].
            if !may_be_on_work_date(at, date) {
                problems.push(field_error(field, "OUTSIDE_WORK_DATE"));
            }
        }
    }
    if problems.is_empty() {
        Ok(hours)
    } else {
        Err(problems)
    }
}

/// The hours on the work date (or the night after it) in the employee's own local dates.
fn own_work_date(
    zones: &LocationZones,
    employee: Uuid,
    date: NaiveDate,
    hours: Option<&Away>,
) -> Result<(), AppError> {
    let Some(hours) = hours else {
        return Ok(());
    };
    let problems: Vec<FieldError> = [("starts_at", hours.from), ("ends_at", hours.to)]
        .into_iter()
        .filter(|(_, at)| !zones.on_work_date(employee, *at, date))
        .map(|(field, _)| field_error(field, "OUTSIDE_WORK_DATE"))
        .collect();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// [`approvals::TakenBack`]: the absences among these requests that were taken back (T-0230).
#[derive(Debug, Clone, Copy, Default)]
pub struct TakenBackAbsences;

impl approvals::TakenBack for TakenBackAbsences {
    fn request_type_code(&self) -> &'static str {
        APPROVAL_TYPE_CODE
    }

    fn taken_back<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        request_ids: &'a [Uuid],
    ) -> approvals::org::OrgFuture<'a, HashMap<Uuid, DateTime<Utc>>> {
        Box::pin(async move {
            let rows: Vec<(Uuid, DateTime<Utc>)> = sqlx::query_as(
                "SELECT approval_request_id, withdrawn_at FROM time_short_absences \
                 WHERE tenant_id = $1 AND approval_request_id = ANY($2) AND withdrawn_at IS NOT NULL",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(request_ids)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read short absences taken back"))?;
            Ok(rows.into_iter().collect())
        })
    }
}

// --- services -------------------------------------------------------------------------------------

/// What would happen, without sending anything. The rights of [`submit`].
pub async fn preview(
    module: &Attendance,
    caller: &Caller<'_>,
    query: &PreviewQuery,
) -> Result<ShortAbsencePreview, AppError> {
    let date = query.work_date.as_naive();
    let hours = hours_of(module, date, query.hours).map_err(AppError::validation)?;
    let ask = if query.whole_day {
        Some(Ask::WholeDay)
    } else {
        hours.map(Ask::Hours)
    };
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, query.employee_id).await?;
    let zones = LocationZones::of(&mut tx, &[employee.id]).await?;
    own_work_date(&zones, employee.id, date, hours.as_ref())?;
    ensure_setup(&mut tx).await?;
    let checked = check(module, &mut tx, &employee, date, ask, query.reason_kind).await?;
    let day_effect = match checked.asked.filter(|_| checked.minutes.is_some()) {
        Some(asked) => {
            let asked = (date, Some(asked));
            let (ports, now) = (ports(module), module.now());
            Some(Box::pin(effect_of(ports, &mut tx, &employee, asked, None, now)).await?)
        }
        None => None,
    };
    let locks = module.payroll_locks.as_ref();
    let (sheet, confirmed) = crate::sheet::sheet_of_day(locks, &mut tx, &employee, date).await?;
    let run = locks
        .sheet_run_state(&mut tx, sheet.of, sheet.month, false)
        .await?;
    tx.commit().await?;
    Ok(ShortAbsencePreview {
        employee_id: employee.id,
        work_date: query.work_date,
        over_limit: checked.over_limit(),
        periods: checked.periods,
        minutes: checked.minutes,
        month_minutes: checked.month_minutes,
        limit_minutes: checked.limit_minutes,
        limit_stops: checked.limit_stops,
        problem: checked.problem,
        effect: if confirmed {
            ShortAbsenceEffect::LaterDifference
        } else if run.closed() {
            ShortAbsenceEffect::PayRunClosed
        } else {
            ShortAbsenceEffect::Sheet
        },
        kind: checked.kind,
        reason_kind: query.reason_kind,
        policy: checked.policy,
        policy_problem: checked.policy_problem,
        day_effect,
    })
}

/// For oneself: `time.correction.submit`; for another employee: `time.correction.submit_on_behalf`
/// with a scope covering him. The approvals permissions apply as well. Audited.
pub async fn submit(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &ShortAbsenceInput,
) -> Result<ShortAbsence, AppError> {
    let date = input.work_date.as_naive();
    let reason = input.reason.trim();
    let reason_ok = (1..=MAX_REASON).contains(&reason.chars().count());
    let sent = input.starts_at.zip(input.ends_at);
    let (hours, mut problems) = match hours_of(module, date, sent) {
        Ok(hours) => (hours, Vec::new()),
        Err(problems) => (None, problems),
    };
    for (field, at) in [("starts_at", input.starts_at), ("ends_at", input.ends_at)] {
        match (input.whole_day, at) {
            (true, Some(_)) => problems.push(field_error(field, "NOT_WITH_WHOLE_DAY")),
            (false, None) => problems.push(field_error(field, "REQUIRED")),
            _ => {}
        }
    }
    if !reason_ok {
        problems.push(field_error("reason", "INVALID_VALUE"));
    }
    let ask = match hours {
        _ if !problems.is_empty() => return Err(AppError::validation(problems)),
        Some(hours) => Ask::Hours(hours),
        None => Ask::WholeDay,
    };
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, input.employee_id).await?;
    let zones = LocationZones::of(&mut tx, &[employee.id]).await?;
    own_work_date(&zones, employee.id, date, hours.as_ref())?;
    ensure_setup(&mut tx).await?;
    // Two requests about one employee are counted one after the other.
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('time.short_absence:' || $1::text, 0))",
    )
    .bind(employee.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("lock short absences of an employee"))?;
    let reason_kind = input.reason_kind.unwrap_or_default();
    let checked = check(module, &mut tx, &employee, date, Some(ask), reason_kind).await?;
    if let Some(problem) = checked.problem {
        return Err(problem.refusal());
    }
    if let Some(problem) = checked.policy_problem {
        let left = checked
            .policy
            .as_ref()
            .map(|policy| policy.remaining)
            .unwrap_or_default();
        return Err(policy_refusal(problem, left));
    }
    let minutes = checked.minutes.ok_or_else(AppError::internal)?;
    let kind = checked.kind.ok_or_else(AppError::internal)?;
    let away = checked.asked.ok_or_else(AppError::internal)?;
    let hours = away.hours;
    let policy_id = checked.policy.as_ref().and_then(|policy| policy.policy_id);
    // What an approval would change, as the approver is shown it.
    let asked = (date, Some(away));
    let now = module.now();
    let effect = Box::pin(effect_of(
        ports(module),
        &mut tx,
        &employee,
        asked,
        None,
        now,
    ))
    .await?;
    let effect = serde_json::to_value(effect).map_err(|_| AppError::internal())?;
    let month_minutes = checked.month_minutes + minutes;
    let small = |value: i64| i32::try_from(value).map_err(|_| AppError::internal());
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO time_short_absences (tenant_id, employee_id, work_date, starts_at, ends_at, minutes, \
         month_minutes, limit_minutes, reason, requested_by_membership_id, kind, reason_kind, policy_id, effect) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(date)
    .bind(hours.from)
    .bind(hours.to)
    .bind(small(minutes)?)
    .bind(small(month_minutes)?)
    .bind(checked.limit_minutes.map(small).transpose()?)
    .bind(reason)
    .bind(caller.principal.membership_id)
    .bind(kind.db_value())
    .bind(reason_kind.db_value())
    .bind(policy_id)
    .bind(effect)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert short absence"))?;
    // The hours as the employee reads them: in his own zone.
    let offset = zones.offset(employee.id, date);
    let clock = |at: DateTime<Utc>| at.with_timezone(&offset).format("%H:%M").to_string();
    let mut facts = json!({
        "work_date": input.work_date.to_string(), "from_time": clock(hours.from), "to_time": clock(hours.to),
        "minutes": minutes, "month_minutes": month_minutes,
    });
    if let Some(limit) = checked.limit_minutes {
        facts["limit_minutes"] = json!(limit);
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
    sqlx::query(
        "UPDATE time_short_absences SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(approval.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("link approval request"))?;
    let after = json!({
        "employee_id": employee.id, "work_date": input.work_date, "starts_at": Timestamp::from_datetime(hours.from),
        "ends_at": Timestamp::from_datetime(hours.to), "minutes": minutes, "month_minutes": month_minutes,
        "approval_request_id": approval.id, "kind": kind, "policy_id": policy_id,
        "work_related": reason_kind == ExcuseReasonKind::Work,
    });
    let actor = Actor::from_principal(&caller.principal);
    record(&mut tx, &actor, meta, SUBMITTED, id, (None, after)).await?;
    let created = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `time.attendance.read` covering the employee. 404 for an unknown id.
pub async fn get(
    module: &Attendance,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<ShortAbsence, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ATTENDANCE_READ).await?;
    let mut absence = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let employee =
        require_on_employee(&mut tx, caller, ATTENDANCE_READ, absence.employee_id).await?;
    if absence.status == ShortAbsenceStatus::Pending {
        // Whoever decides reads the day as it is now, not as it was when it was asked for.
        let asked = AskedAway {
            hours: Away {
                from: absence.starts_at.as_datetime(),
                to: absence.ends_at.as_datetime(),
            },
            whole_day: absence.kind == Some(ExcuseKind::FullDay),
        };
        let asked = (absence.work_date.as_naive(), Some(asked));
        let now = module.now();
        let live = Box::pin(effect_of(
            ports(module),
            &mut tx,
            &employee,
            asked,
            Some(id),
            now,
        ))
        .await?;
        absence.effect = Some(live);
    }
    tx.commit().await?;
    Ok(absence)
}

/// Needs `time.attendance.read`: on the employee when filtered; company-wide for the whole company;
/// otherwise the caller's own. Newest work date first.
pub async fn list(
    module: &Attendance,
    caller: &Caller<'_>,
    filter: ShortAbsenceFilter,
    page: &PageRequest,
) -> Result<ShortAbsencePage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, ATTENDANCE_READ).await?;
    let employee = match filter.employee_id {
        Some(id) => {
            require_on_employee(&mut tx, caller, ATTENDANCE_READ, id).await?;
            Some(id)
        }
        None if grants.has_all() => None,
        None => {
            let me = caller.principal.membership_id;
            let own = people::directory::employee_of_membership(&mut tx, me).await?;
            if own.is_none() {
                tx.commit().await?;
                return Ok(ShortAbsencePage {
                    items: Vec::new(),
                    page: PageInfo::last(),
                });
            }
            own
        }
    };
    let (after_date, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        "SELECT ",
        absence_columns!(),
        " FROM time_short_absences WHERE tenant_id = $1 \
           AND ($2::uuid IS NULL OR employee_id = $2) AND ($3::text IS NULL OR status = $3) \
           AND ($4::date IS NULL OR (work_date, id) < ($4, $5)) \
         ORDER BY work_date DESC, id DESC LIMIT $6"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(filter.status.map(ShortAbsenceStatus::db_value))
    .bind(after_date)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list short absences"))?;
    tx.commit().await?;
    let mut items = rows
        .iter()
        .map(to_absence)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read short absence"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = items.len() > limit;
    items.truncate(limit);
    let page = match items.last() {
        Some(last) if more => PageInfo::more(format!("{}_{}", last.work_date, last.id.simple()))
            .map_err(|_| AppError::internal())?,
        _ => PageInfo::last(),
    };
    Ok(ShortAbsencePage { items, page })
}

/// Takes an APPROVED absence back: the hours count again as if it had never been approved. His own,
/// before it begins: `time.correction.submit`; anybody else's: `time.sheet.manage` covering him.
/// Pressed again: the same answer, nothing happens twice. Audited; he is told when it was not he.
pub async fn withdraw(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ShortAbsenceWithdrawInput,
) -> Result<ShortAbsence, AppError> {
    let reason = input.reason.trim();
    if !(3..=300).contains(&reason.chars().count()) {
        return Err(invalid("reason", "INVALID_LENGTH"));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ATTENDANCE_READ).await?;
    sqlx::query("SELECT id FROM time_short_absences WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("lock short absence"))?;
    let absence = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let employee =
        require_on_employee(&mut tx, caller, ATTENDANCE_READ, absence.employee_id).await?;
    let own = employee.membership_id == Some(caller.principal.membership_id);
    if own {
        caller.grants(&mut tx, CORRECTION_SUBMIT).await?;
    } else {
        require_on_employee(&mut tx, caller, SHEET_MANAGE, absence.employee_id).await?;
    }
    if absence.status == ShortAbsenceStatus::Withdrawn {
        tx.commit().await?;
        return Ok(absence);
    }
    if absence.status != ShortAbsenceStatus::Approved {
        return Err(refused(
            ErrorCode::Conflict,
            ("status", "NOT_APPROVED"),
            "Only an approved short absence is taken back.",
        ));
    }
    if own && absence.starts_at.as_datetime() <= module.now() {
        return Err(refused(
            ErrorCode::Forbidden,
            ("short_absence_id", "OWN_RECORD"),
            "It has begun. Ask HR to take it back.",
        ));
    }
    sqlx::query(
        "UPDATE time_short_absences SET status = 'WITHDRAWN', withdrawn_at = now(), \
         withdrawn_by_membership_id = $3, withdraw_reason = $4 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(caller.principal.membership_id)
    .bind(reason)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("take short absence back"))?;
    // Boxed: it computes the days again, a large future inside this one.
    Box::pin(reach_the_sheet(module.ports(), &mut tx, &absence)).await?;
    if let Some(request) = absence.approval_request_id {
        // Nobody has to finish what a task rule opened for it.
        let payload = json!({
            "record_type": "REQUEST", "record_id": request, "state": "CANCELLED", "cancelled": true,
        });
        jobs::publish(&mut tx, DomainEvent::new(RECORD_STATE_CHANGED, payload))
            .await
            .map_err(|_| AppError::internal())?;
        if let Some(member) = employee.membership_id.filter(|_| !own) {
            let notice = alerts::Notice::new(
                alerts::NotificationKind::ShortAbsenceWithdrawn,
                alerts::EntityType::ApprovalRequest,
                request,
            )
            .about(Some(employee.id))
            .with(alerts::NotificationParams {
                due_date: Some(absence.work_date),
                ..alerts::NotificationParams::default()
            });
            alerts::notify(&mut tx, &notice, &[member]).await?;
        }
    }
    let before = json!({ "status": absence.status });
    let after = json!({
        "status": ShortAbsenceStatus::Withdrawn, "employee_id": absence.employee_id,
        "work_date": absence.work_date, "minutes": absence.minutes,
    });
    let actor = Actor::from_principal(&caller.principal);
    record(&mut tx, &actor, meta, WITHDRAWN, id, (Some(before), after)).await?;
    let absence = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(absence)
}

/// On a confirmed day the change becomes a difference.
async fn reach_the_sheet(
    ports: SheetPorts<'_>,
    tx: &mut TenantTx,
    absence: &ShortAbsence,
) -> Result<(), AppError> {
    let day = absence.work_date.as_naive();
    let fact = FactDays {
        employee_id: absence.employee_id,
        from: day,
        to: day,
    };
    fact_changed(ports, tx, &[fact], SheetDifferenceCause::ShortAbsence).await
}

// --- for the decision job and the sheet -----------------------------------------------------------

/// Applies the decision of `request` (job [`crate::decision`]). False: no waiting absence of this
/// request, so an event that comes twice does nothing.
pub(crate) async fn decide(
    (calendar, payroll): (&dyn AbsenceCalendar, &dyn PayrollLocks),
    tx: &mut TenantTx,
    (id, request): (Uuid, Uuid),
    status: ShortAbsenceStatus,
) -> Result<bool, AppError> {
    // An approval keeps what it changed, counted while the request still waits (so "before" is without it), at
    // the time the approvals engine decided. A refusal leaves the figures of the request as they were.
    type Waiting = (Uuid, NaiveDate, DateTime<Utc>, DateTime<Utc>, bool);
    let waiting: Option<Waiting> = sqlx::query_as(
        "SELECT employee_id, work_date, starts_at, ends_at, COALESCE(kind = 'FULL_DAY', false) FROM time_short_absences \
         WHERE tenant_id = $1 AND id = $2 AND approval_request_id = $3 AND status = 'PENDING' FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(request)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock short absence to decide"))?;
    let Some((employee_id, date, from, to, whole_day)) = waiting else {
        return Ok(false);
    };
    let mut effect: Option<Value> = None;
    if status == ShortAbsenceStatus::Approved
        && let Some(employee) = people::directory::employee_facts(tx, employee_id).await?
    {
        let now = approvals::requests::decided_at(tx, request)
            .await?
            .unwrap_or_else(Utc::now);
        let hours = Away { from, to };
        let asked = (date, Some(AskedAway { hours, whole_day }));
        let counted = Box::pin(effect_of(
            (calendar, payroll),
            tx,
            &employee,
            asked,
            Some(id),
            now,
        ))
        .await?;
        effect = Some(serde_json::to_value(counted).map_err(|_| AppError::internal())?);
    }
    let moved: Option<Uuid> = sqlx::query_scalar(
        "UPDATE time_short_absences SET status = $4, decided_at = now(), effect = COALESCE($5, effect) \
         WHERE tenant_id = $1 AND id = $2 AND approval_request_id = $3 AND status = 'PENDING' RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(request)
    .bind(status.db_value())
    .bind(effect)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("decide short absence"))?;
    if moved.is_none() {
        return Ok(false);
    }
    if status == ShortAbsenceStatus::Approved {
        let absence = load(tx, id).await?.ok_or_else(AppError::internal)?;
        reach_the_sheet((calendar, payroll), tx, &absence).await?;
    }
    let before = json!({ "status": ShortAbsenceStatus::Pending });
    let change = (Some(before), json!({ "status": status }));
    let meta = RequestMeta::default();
    record(tx, &Actor::System, &meta, DECIDED, id, change).await?;
    Ok(true)
}

/// The waiting and approved short absences from `from` on (until `to`), of `employees` or of everybody: what a roster
/// change may leave without its shift ([`crate::roster_requests`], T-0262 S3).
pub(crate) async fn open_between(
    tx: &mut TenantTx,
    employees: Option<&[Uuid]>,
    from: NaiveDate,
    to: Option<NaiveDate>,
) -> Result<Vec<OpenRequest>, AppError> {
    type OpenRow = (Uuid, Uuid, NaiveDate, String, Option<Uuid>, Option<Uuid>);
    let rows: Vec<OpenRow> = sqlx::query_as(
        "SELECT id, employee_id, work_date, status, approval_request_id, requested_by_membership_id \
         FROM time_short_absences WHERE tenant_id = $1 AND ($2::uuid[] IS NULL OR employee_id = ANY($2)) \
           AND work_date >= $3 AND ($4::date IS NULL OR work_date <= $4) AND status IN ('PENDING', 'APPROVED')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read open short absences of roster days"))?;
    Ok(rows
        .into_iter()
        .map(
            |(id, employee_id, work_date, status, approval_request_id, requested_by)| OpenRequest {
                id,
                kind: RosterRequestKind::ShortAbsence,
                employee_id,
                work_date,
                pending: status == "PENDING",
                approval_request_id,
                requested_by,
            },
        )
        .collect())
}

/// Closes a waiting request whose shift was removed in the roster: CANCELLED, audited with `reason` and who
/// changed the roster. Its approval request was cancelled by the caller. False: it no longer waited.
pub(crate) async fn close_removed(
    tx: &mut TenantTx,
    (actor, meta): (&Actor, &RequestMeta),
    request: &OpenRequest,
    reason: &'static str,
) -> Result<bool, AppError> {
    let moved: Option<Uuid> = sqlx::query_scalar(
        "UPDATE time_short_absences SET status = 'CANCELLED', decided_at = now() \
         WHERE tenant_id = $1 AND id = $2 AND status = 'PENDING' RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request.id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("close short absences of a removed shift"))?;
    if moved.is_none() {
        return Ok(false);
    }
    let before = json!({ "status": "PENDING" });
    let after = json!({
        "status": "CANCELLED", "reason": reason, "employee_id": request.employee_id,
        "work_date": request.work_date,
    });
    record(tx, actor, meta, CLOSED, request.id, (Some(before), after)).await?;
    Ok(true)
}

/// The approved hours per employee and day.
pub(crate) async fn approved(
    tx: &mut TenantTx,
    employees: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<HashMap<(Uuid, NaiveDate), Vec<Away>>, AppError> {
    let rows: Vec<(Uuid, NaiveDate, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT employee_id, work_date, starts_at, ends_at FROM time_short_absences \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND work_date BETWEEN $3 AND $4 AND status = 'APPROVED' \
         ORDER BY starts_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read approved short absences"))?;
    let mut map: HashMap<(Uuid, NaiveDate), Vec<Away>> = HashMap::new();
    for (employee, date, from, to) in rows {
        map.entry((employee, date))
            .or_default()
            .push(Away { from, to });
    }
    Ok(map)
}

/// The work days somebody was allowed to be away from as a whole (T-0237), and those he was and is not any more.
#[derive(Debug, Default)]
pub(crate) struct WholeDays(HashMap<(Uuid, NaiveDate), bool>);

impl WholeDays {
    pub(crate) fn approved(&self, employee: Uuid, date: NaiveDate) -> bool {
        self.0.get(&(employee, date)) == Some(&true)
    }

    /// The approval was taken back, and there is no other one.
    pub(crate) fn taken_back(&self, employee: Uuid, date: NaiveDate) -> bool {
        self.0.get(&(employee, date)) == Some(&false)
    }

    /// As if it were approved.
    pub(crate) fn allow(&mut self, employee: Uuid, date: NaiveDate) {
        self.0.insert((employee, date), true);
    }
}

pub(crate) async fn whole_days(
    tx: &mut TenantTx,
    employees: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<WholeDays, AppError> {
    let rows: Vec<(Uuid, NaiveDate, bool)> = sqlx::query_as(
        "SELECT employee_id, work_date, bool_or(status = 'APPROVED') FROM time_short_absences \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND work_date BETWEEN $3 AND $4 AND kind = 'FULL_DAY' \
         AND status IN ('APPROVED', 'WITHDRAWN') GROUP BY employee_id, work_date",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read whole days allowed to be away"))?;
    Ok(WholeDays(
        rows.into_iter()
            .map(|(employee, date, approved)| ((employee, date), approved))
            .collect(),
    ))
}

/// What the rows of a sheet show: the absences that wait or were approved, per employee and day.
pub(crate) async fn on_sheet(
    tx: &mut TenantTx,
    employees: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<HashMap<(Uuid, NaiveDate), Vec<SheetShortAbsence>>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        absence_columns!(),
        " FROM time_short_absences WHERE tenant_id = $1 AND employee_id = ANY($2) \
           AND work_date BETWEEN $3 AND $4 AND status IN ('PENDING', 'APPROVED') ORDER BY starts_at, id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read short absences of a sheet"))?;
    let mut map: HashMap<(Uuid, NaiveDate), Vec<SheetShortAbsence>> = HashMap::new();
    for row in &rows {
        let absence = to_absence(row).map_err(query_failed("read short absence"))?;
        map.entry((absence.employee_id, absence.work_date.as_naive()))
            .or_default()
            .push(SheetShortAbsence {
                id: absence.id,
                approval_request_id: absence.approval_request_id,
                starts_at: absence.starts_at,
                ends_at: absence.ends_at,
                status: absence.status,
            });
    }
    Ok(map)
}

// --- rows -----------------------------------------------------------------------------------------

async fn record(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    (before, after): (Option<Value>, Value),
) -> Result<(), AppError> {
    let event = AuditEvent {
        action,
        entity_type: ENTITY_TYPE,
        entity_id: Some(id),
        before,
        after: Some(after),
    };
    audit::record(tx, actor, meta, event).await?;
    Ok(())
}

async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<ShortAbsence>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        absence_columns!(),
        " FROM time_short_absences WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find short absence"))?;
    row.as_ref()
        .map(to_absence)
        .transpose()
        .map_err(query_failed("read short absence"))
}

fn to_absence(row: &sqlx::postgres::PgRow) -> Result<ShortAbsence, sqlx::Error> {
    let status: String = row.try_get("status")?;
    let date: NaiveDate = row.try_get("work_date")?;
    let maybe_at = |column: &str| -> Result<Option<Timestamp>, sqlx::Error> {
        let at: Option<DateTime<Utc>> = row.try_get(column)?;
        Ok(at.map(Timestamp::from_datetime))
    };
    let at = |column: &str| -> Result<Timestamp, sqlx::Error> {
        let at: DateTime<Utc> = row.try_get(column)?;
        Ok(Timestamp::from_datetime(at))
    };
    let minutes: i32 = row.try_get("minutes")?;
    let month_minutes: i32 = row.try_get("month_minutes")?;
    let limit_minutes: Option<i32> = row.try_get("limit_minutes")?;
    let (month_minutes, limit_minutes) = (i64::from(month_minutes), limit_minutes.map(i64::from));
    let kind: Option<String> = row.try_get("kind")?;
    let reason_kind: Option<String> = row.try_get("reason_kind")?;
    let effect: Option<Value> = row.try_get("effect")?;
    let withdrawal = match maybe_at("withdrawn_at")? {
        None => None,
        Some(withdrawn_at) => Some(ShortAbsenceWithdrawal {
            withdrawn_at,
            withdrawn_by_membership_id: row.try_get("withdrawn_by_membership_id")?,
            reason: row.try_get("withdraw_reason")?,
        }),
    };
    Ok(ShortAbsence {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        work_date: CivilDate::from_naive(date),
        starts_at: at("starts_at")?,
        ends_at: at("ends_at")?,
        minutes: i64::from(minutes),
        month_minutes,
        limit_minutes,
        over_limit: over(month_minutes, limit_minutes),
        reason: row.try_get("reason")?,
        status: ShortAbsenceStatus::from_db(&status)
            .ok_or_else(|| sqlx::Error::Decode("unknown short absence status".into()))?,
        approval_request_id: row.try_get("approval_request_id")?,
        requested_by_membership_id: row.try_get("requested_by_membership_id")?,
        decided_at: maybe_at("decided_at")?,
        withdrawal,
        created_at: at("created_at")?,
        kind: kind.as_deref().and_then(ExcuseKind::from_db),
        reason_kind: reason_kind.as_deref().and_then(ExcuseReasonKind::from_db),
        policy_id: row.try_get("policy_id")?,
        // Kept figures of a shape this code does not know are left out, not an error.
        effect: effect.and_then(|kept| serde_json::from_value(kept).ok()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_their_wire_text_and_the_default_path_is_valid() {
        for status in ShortAbsenceStatus::ALL {
            assert_eq!(serde_json::to_value(status).unwrap(), status.db_value());
            assert_eq!(ShortAbsenceStatus::from_db(status.db_value()), Some(status));
        }
        assert!(approvals::chain::validate_steps(&approval_type().default_steps).is_ok());
    }

    #[test]
    fn the_hours_of_a_half_day_leave_are_not_hours_he_can_be_excused_from() {
        let at = |hour: u32| DateTime::from_timestamp(i64::from(hour) * 3600, 0).unwrap();
        let span = |from: u32, to: u32| Away {
            from: at(from),
            to: at(to),
        };
        // No half-day leave: the period as it is.
        assert_eq!(without(span(8, 16), None), vec![span(8, 16)]);
        // First half 08-12 on leave: 12-16 is left; second half: 08-12.
        assert_eq!(without(span(8, 16), Some(span(8, 12))), vec![span(12, 16)]);
        assert_eq!(without(span(8, 16), Some(span(12, 16))), vec![span(8, 12)]);
        // A split day 09-13 / 17-21 with the second half (17-21) on leave: the morning stays, the evening goes.
        assert_eq!(without(span(9, 13), Some(span(17, 21))), vec![span(9, 13)]);
        assert!(without(span(17, 21), Some(span(17, 21))).is_empty());
        // A leave in the middle of a period leaves both ends.
        assert_eq!(
            without(span(8, 16), Some(span(10, 12))),
            vec![span(8, 10), span(12, 16)]
        );
    }

    #[test]
    fn the_hours_on_the_schedule_say_the_kind() {
        let at = |hour: u32| DateTime::from_timestamp(i64::from(hour) * 3600, 0).unwrap();
        let span = |from: u32, to: u32| Away {
            from: at(from),
            to: at(to),
        };
        // 9–13 and 17–22.
        let day = [span(9, 13), span(17, 22)];
        assert_eq!(kind_of(&day, &span(9, 10)), ExcuseKind::LateArrival);
        assert_eq!(kind_of(&day, &span(8, 10)), ExcuseKind::LateArrival);
        assert_eq!(kind_of(&day, &span(20, 22)), ExcuseKind::EarlyLeave);
        assert_eq!(kind_of(&day, &span(11, 13)), ExcuseKind::MidDay);
        assert_eq!(kind_of(&day, &span(12, 18)), ExcuseKind::MidDay);
    }

    #[test]
    fn a_limit_refusal_says_what_is_left() {
        let left = ExcuseRemaining {
            monthly_requests: Some(0),
            monthly_minutes: Some(45),
            daily_minutes: None,
        };
        let refusal = policy_refusal(ExcusePolicyProblem::OverMonthlyMinutes, left);
        assert_eq!(refusal.code, ErrorCode::Conflict);
        assert_eq!(refusal.details[0].field, "minutes");
        assert_eq!(refusal.details[0].code, "OVER_MONTHLY_MINUTES");
        assert!(refusal.message.contains("45 minutes of the month are left"));
        let refusal = policy_refusal(ExcusePolicyProblem::OverMonthlyRequests, left);
        assert!(refusal.message.contains("0 requests of the month are left"));
        let refusal = policy_refusal(ExcusePolicyProblem::ReasonNotAllowed, left);
        assert_eq!(refusal.code, ErrorCode::ValidationFailed);
        assert_eq!(refusal.details[0].code, "REASON_NOT_ALLOWED");
    }

    #[test]
    fn the_limit_itself_is_allowed() {
        assert!(!over(240, None));
        assert!(!over(240, Some(240)));
        assert!(over(241, Some(240)));
    }
}
