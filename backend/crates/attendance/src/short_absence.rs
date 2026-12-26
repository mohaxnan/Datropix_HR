//! Short absences (card T-0207): an employee, or HR for him, asks to be away for some hours of ONE
//! work day. Asking writes the absence and its approvals request (type [`APPROVAL_TYPE_CODE`]) in one
//! transaction; the decision comes back through [`crate::decision`].
//!
//! - Approved: the monthly sheet does not count those hours as late, early leave or short hours
//!   ([`crate::compute::Away`]). On a confirmed day that becomes a difference. Payroll reads both
//!   the same way (T-0149 part 3, [`crate::report::ComputedDay::settled`]).
//! - A whole day is a leave, not a short absence. A day without a single punch stays an absence,
//!   whatever was approved.
//! - The company sets a limit of minutes per month, which warns or stops. Requests that wait count.
//! - While it waits it is cancelled in its approval request. Once approved, the employee takes it back
//!   before it begins, HR ([`SHEET_MANAGE`]) at any time, nobody his own after it began.
//! - Reasons are free text under RLS: never logged, in a notice, in the audit log or in the request.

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
use crate::compute::{Away, OpenMode, PlanKind};
use crate::corrections::{decode_cursor, resolve_employee};
use crate::sheet::{FactDays, SheetDifferenceCause, SheetShortAbsence, fact_changed};
use crate::zones::{LocationZones, may_be_on_work_date};
use crate::{
    ATTENDANCE_READ, AbsenceCalendar, Attendance, CORRECTION_SUBMIT, MODULE, SHEET_MANAGE,
    ensure_setup, field_error, invalid, query_failed, require_on_employee,
};

/// The approvals request type of short absences.
pub const APPROVAL_TYPE_CODE: &str = "short_absence";
pub const SUBMITTED: Action = Action::new("time.short_absence.submit");
pub const DECIDED: Action = Action::new("time.short_absence.decide");
pub const WITHDRAWN: Action = Action::new("time.short_absence.withdraw");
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
         withdraw_reason, created_at"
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
    /// Its Saudi date is the work date or the next day (night shift); the same for `ends_at`.
    pub starts_at: Timestamp,
    pub ends_at: Timestamp,
    /// 1–500 characters.
    pub reason: String,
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
    /// Rest day, holiday, approved leave, no work pattern, exempt from punching, or not employed.
    NotAWorkDay,
    OutsideWorkHours,
    /// Nothing of the day is left: ask for a leave.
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
    let on_leave = leaves
        .iter()
        .any(|l| l.employee_id == employee.id && l.start <= date && date <= l.end);
    let book = load_book(tx).await?;
    if on_leave || book.exempt(employee.id, date) {
        return Ok(None);
    }
    let units = unit_chains(tx, std::slice::from_ref(employee)).await?;
    let chain = units.get(&employee.id).map_or(&[][..], Vec::as_slice);
    let resolved = book.resolve(employee.id, chain, date, false);
    let zones = LocationZones::of(tx, &[employee.id]).await?;
    let plan = book.plan(&resolved, date, book.ramadan(employee.id, date));
    let (plan, window) = zones.day(employee.id, plan, date);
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
                .collect();
            let whole = spans.iter().map(|s| (s.to - s.from).num_minutes()).sum();
            Day { spans, whole }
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
            }
        }
    }))
}

struct Checked {
    periods: Vec<ShortAbsencePeriod>,
    minutes: Option<i64>,
    /// Of the month, without this one.
    month_minutes: i64,
    limit_minutes: Option<i64>,
    limit_stops: bool,
    problem: Option<ShortAbsenceProblem>,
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
    hours: Option<Away>,
) -> Result<Checked, AppError> {
    let policy = tenancy::settings::short_absence_policy(tx).await?;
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
        periods: Vec::new(),
        minutes: None,
        month_minutes,
        limit_minutes: policy.month_minutes,
        limit_stops: policy.stop && policy.month_minutes.is_some(),
        problem: None,
    };
    let Some(day) = schedule_of(module, tx, employee, date).await? else {
        checked.problem = Some(ShortAbsenceProblem::NotAWorkDay);
        return Ok(checked);
    };
    checked.periods = day
        .spans
        .iter()
        .map(|span| ShortAbsencePeriod {
            starts_at: Timestamp::from_datetime(span.from),
            ends_at: Timestamp::from_datetime(span.to),
        })
        .collect();
    let Some(hours) = hours else {
        return Ok(checked);
    };
    let minutes: i64 = day
        .spans
        .iter()
        .map(|span| span.minutes_in(hours.from, hours.to))
        .sum();
    checked.minutes = (minutes > 0).then_some(minutes);
    checked.problem = if minutes == 0 {
        Some(ShortAbsenceProblem::OutsideWorkHours)
    } else if overlaps {
        Some(ShortAbsenceProblem::Overlaps)
    } else if day_minutes + minutes >= day.whole {
        Some(ShortAbsenceProblem::WholeDay)
    } else if policy.stop && checked.over_limit() {
        Some(ShortAbsenceProblem::MonthlyLimit)
    } else {
        None
    };
    Ok(checked)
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
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, query.employee_id).await?;
    let zones = LocationZones::of(&mut tx, &[employee.id]).await?;
    own_work_date(&zones, employee.id, date, hours.as_ref())?;
    ensure_setup(&mut tx).await?;
    let checked = check(module, &mut tx, &employee, date, hours).await?;
    let (entity, confirmed) = crate::sheet::sheet_of_day(&mut tx, &employee, date).await?;
    let month = date.with_day(1).unwrap_or(date);
    let run = module
        .payroll_locks
        .run_state(&mut tx, entity, month, false)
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
    let hours = match hours_of(module, date, Some((input.starts_at, input.ends_at))) {
        Ok(Some(hours)) if reason_ok => hours,
        other => {
            let mut problems = other.err().unwrap_or_default();
            if !reason_ok {
                problems.push(field_error("reason", "INVALID_VALUE"));
            }
            return Err(AppError::validation(problems));
        }
    };
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, input.employee_id).await?;
    let zones = LocationZones::of(&mut tx, &[employee.id]).await?;
    own_work_date(&zones, employee.id, date, Some(&hours))?;
    ensure_setup(&mut tx).await?;
    // Two requests about one employee are counted one after the other.
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('time.short_absence:' || $1::text, 0))",
    )
    .bind(employee.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("lock short absences of an employee"))?;
    let checked = check(module, &mut tx, &employee, date, Some(hours)).await?;
    if let Some(problem) = checked.problem {
        return Err(problem.refusal());
    }
    let minutes = checked.minutes.ok_or_else(AppError::internal)?;
    let month_minutes = checked.month_minutes + minutes;
    let small = |value: i64| i32::try_from(value).map_err(|_| AppError::internal());
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO time_short_absences (tenant_id, employee_id, work_date, starts_at, ends_at, minutes, \
         month_minutes, limit_minutes, reason, requested_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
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
        "employee_id": employee.id, "work_date": input.work_date, "starts_at": input.starts_at,
        "ends_at": input.ends_at, "minutes": minutes, "month_minutes": month_minutes,
        "approval_request_id": approval.id,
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
    let absence = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, ATTENDANCE_READ, absence.employee_id).await?;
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
    Box::pin(reach_the_sheet(module.calendar.as_ref(), &mut tx, &absence)).await?;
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
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    absence: &ShortAbsence,
) -> Result<(), AppError> {
    let day = absence.work_date.as_naive();
    let fact = FactDays {
        employee_id: absence.employee_id,
        from: day,
        to: day,
    };
    fact_changed(calendar, tx, &[fact], SheetDifferenceCause::ShortAbsence).await
}

// --- for the decision job and the sheet -----------------------------------------------------------

/// Applies the decision of `request` (job [`crate::decision`]). False: no waiting absence of this
/// request, so an event that comes twice does nothing.
pub(crate) async fn decide(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    (id, request): (Uuid, Uuid),
    status: ShortAbsenceStatus,
) -> Result<bool, AppError> {
    let moved: Option<Uuid> = sqlx::query_scalar(
        "UPDATE time_short_absences SET status = $4, decided_at = now() \
         WHERE tenant_id = $1 AND id = $2 AND approval_request_id = $3 AND status = 'PENDING' RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(request)
    .bind(status.db_value())
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("decide short absence"))?;
    if moved.is_none() {
        return Ok(false);
    }
    if status == ShortAbsenceStatus::Approved {
        let absence = load(tx, id).await?.ok_or_else(AppError::internal)?;
        reach_the_sheet(calendar, tx, &absence).await?;
    }
    let before = json!({ "status": ShortAbsenceStatus::Pending });
    let change = (Some(before), json!({ "status": status }));
    let meta = RequestMeta::default();
    record(tx, &Actor::System, &meta, DECIDED, id, change).await?;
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
    fn the_limit_itself_is_allowed() {
        assert!(!over(240, None));
        assert!(!over(240, Some(240)));
        assert!(over(241, Some(240)));
    }
}
