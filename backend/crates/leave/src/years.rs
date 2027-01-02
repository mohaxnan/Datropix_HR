//! The leave year of a balance and what happens at its end (T-0252 S3, migration 0082).
//!
//! - The company cuts its leave years by the hire date's anniversary (default, the service year), by the calendar year,
//!   or from a chosen day (settings `leave.balance_year` + `leave.balance_year_start`); one employee may have his own
//!   ([`set_own`], table `leave_employee_balance_years`).
//! - At each year end an ACCRUAL balance carries everything, carries up to N days (`leave.annual_carry_over_max_days`),
//!   or nothing (setting `leave.annual_year_end`); the rest lapses ([`law::year_ends`]).
//! - The daily job [`YEAR_END_JOB`] writes one line per balance and passed year end (`leave_year_end_lines`, written
//!   once): the balance history. A written line is history: its date cuts the years and its lapsed days stand, whatever
//!   the settings say later. Year ends not written yet (the job runs at night) are computed with today's settings.
//!
//! Whether the law protects some days from lapsing (Art. 109 to 111) is a question for the lawyer (card T-0252, issue
//! `2026-12-25_T-0252-s3_year-end-lapse-legal-question.md`); until it is answered the rules apply as the company sets
//! them, as the carry-over cap did before.
//!
//! - HR corrects a written year end with a correction line ([`correct`], table `leave_year_end_corrections`, 0083),
//!   never an edit: the line and every correction stay, the newest correction is what the balance reads (T-0116 d669-1).
//! - The job writes only the year ends that pass while it runs (from the day its schedule was registered, q669-2): the
//!   older ones stay computed with today's settings, as before S3. It is registered when the company changes a leave
//!   setting, when an ACCRUAL leave is approved, and when an employee gets his own year. A schedule registered before
//!   that day was kept in its payload counts from the day it was registered (q681-2 / d681-4).
//! - A request that starts before a written year end and is approved after it (it was pending when the line was
//!   written, or it was entered later) counts in its own leave year, below a lapse already written. So that the
//!   employee never loses those days twice, the decision job writes an automatic correction of each written year end
//!   the request reaches ([`approved_late`], q681-1): the lapse it would have had if the request had been approved
//!   before the line was written. A line with a PENDING request before it is flagged ([`LeaveYearEndLine`]).
//! - The daily job, HR's correction and a late approval take one lock per company over its year ends (d681-3).
//!
//! Permissions: `leave.request.read` on the employee to read his year and lines, `leave.type.manage` on him to set his
//! own year or correct a year end (never one's own: [`OWN_BALANCE_YEAR`]).

use std::collections::{BTreeMap, HashMap};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use db::TenantTx;
use jobs::{
    BoxFuture, CronSchedule, JobContext, JobFailure, JobHandler, JobKind, Retry, ScheduleName,
    ScheduleSpec,
};
use kernel::{AppError, CivilDate, Timestamp};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tenancy::settings::{AnnualYearEnd, BalanceYearSetting, CompanySettings};
use uuid::Uuid;

use crate::law::{BalanceRule, BalanceYear, YearEndRule};
use crate::privacy::PrivateLeave;
use crate::types::current_versions;
use crate::{LEAVE_MANAGE, LEAVE_READ, Leave, ensure_setup, query_failed, require_on_employee};

pub const BALANCE_YEAR_SET: Action = Action::new("leave.balance_year.set");
pub const YEAR_END_CORRECT: Action = Action::new("leave.year_end.correct");
/// The reason of a correction: 3 to 300 characters (trimmed).
const MAX_REASON: usize = 300;
const MIN_REASON: usize = 3;
/// Detail code: the caller's own leave year.
pub const OWN_BALANCE_YEAR: &str = "OWN_BALANCE_YEAR";
pub const YEAR_END_JOB: JobKind = JobKind::from_static("leave.year_end.record");
pub const SCHEDULE: ScheduleName = ScheduleName::from_static("leave.year_end");
/// Every night at 02:10 (Saudi time).
pub const CRON: &str = "10 2 * * *";
/// Employees who left within this many days still get their passed year ends written.
const ENDED_WITHIN_DAYS: i64 = 366;

/// How a written year end was decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeaveYearEndRule {
    CarryAll,
    CarryUpTo,
    Reset,
}

impl LeaveYearEndRule {
    const fn db_value(self) -> &'static str {
        match self {
            LeaveYearEndRule::CarryAll => "CARRY_ALL",
            LeaveYearEndRule::CarryUpTo => "CARRY_UP_TO",
            LeaveYearEndRule::Reset => "RESET",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "CARRY_ALL" => Some(LeaveYearEndRule::CarryAll),
            "CARRY_UP_TO" => Some(LeaveYearEndRule::CarryUpTo),
            "RESET" => Some(LeaveYearEndRule::Reset),
            _ => None,
        }
    }
}

/// One written year end of a balance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveYearEndLine {
    pub leave_type_code: String,
    /// The first day of the next leave year.
    pub year_end: CivilDate,
    /// Hundredths of a day the balance held at the year end.
    pub held_x100: i64,
    pub kept_x100: i64,
    pub lapsed_x100: i64,
    pub rule: LeaveYearEndRule,
    /// The carry-over cap, for `CARRY_UP_TO`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub cap_days: Option<i32>,
    pub written_at: Timestamp,
    /// HR's corrections, newest first; the newest is what the balance reads (the line itself never changes).
    pub corrections: Vec<LeaveYearEndCorrection>,
    /// A PENDING request of this balance starts before this year end: if it is approved, the line gets an automatic
    /// correction (q681-1). Always sent (not required in the contract so that older clients stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub pending_request_before: bool,
}

/// One correction of a written year end (T-0116 d669-1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveYearEndCorrection {
    /// The lapsed days that stand from this correction on.
    pub lapsed_x100: i64,
    /// The line's held days less `lapsed_x100`.
    pub kept_x100: i64,
    pub reason: String,
    /// HR's membership; null for an automatic correction.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub corrected_by_membership_id: Option<Uuid>,
    /// The approved leave request whose late approval wrote this correction (q681-1); null for HR's.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub leave_request_id: Option<Uuid>,
    pub corrected_at: Timestamp,
}

/// Correct a written year end. 400 `year_end` NOT_FOUND (no line for this type and date, or a private type outside the
/// reader's circle), `lapsed_x100` OUT_OF_RANGE (below 0 or above what the line held), `reason` INVALID_VALUE (3–300
/// characters), `employee_id` OWN_BALANCE_YEAR (never one's own).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LeaveYearEndCorrectionInput {
    pub leave_type_code: String,
    pub year_end: CivilDate,
    pub lapsed_x100: i64,
    pub reason: String,
}

/// An employee's leave year and the year ends written for him.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeBalanceYear {
    pub employee_id: Uuid,
    /// The company's (setting `leave.balance_year`).
    pub company: BalanceYear,
    /// His own, in place of the company's; null = the company's.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub own: Option<BalanceYear>,
    /// The first day of the leave year he is in today, and of the next one.
    pub year_start: CivilDate,
    pub next_year_start: CivilDate,
    /// Newest first: the balance history of his year ends.
    pub lines: Vec<LeaveYearEndLine>,
}

/// Set (or with null remove) an employee's own leave year.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeBalanceYearInput {
    /// `CUSTOM` needs a month and a day every year has (February at most 28): 400 `own` INVALID_VALUE.
    #[serde(default)]
    pub own: Option<BalanceYear>,
}

// --- what the balance reads ------------------------------------------------------------------------

/// The leave years and year-end rule of a set of employees, with the year ends already written.
#[derive(Debug, Clone)]
pub(crate) struct YearPolicy {
    company: BalanceYear,
    own: HashMap<Uuid, BalanceYear>,
    pub(crate) rule: YearEndRule,
    recorded: HashMap<(Uuid, String), BTreeMap<NaiveDate, i64>>,
}

impl YearPolicy {
    pub(crate) fn year_of(&self, employee_id: Uuid) -> BalanceYear {
        self.own.get(&employee_id).copied().unwrap_or(self.company)
    }

    /// The written year ends of one balance (date → lapsed hundredths).
    pub(crate) fn recorded(&self, employee_id: Uuid, code: &str) -> BTreeMap<NaiveDate, i64> {
        self.recorded
            .get(&(employee_id, code.to_owned()))
            .cloned()
            .unwrap_or_default()
    }

    /// The cap shown with lapsed days (`not_counted`): the carry-over days, 0 for a reset.
    pub(crate) fn cap_days(&self) -> i32 {
        match self.rule {
            YearEndRule::CarryUpTo { days } => i32::try_from(days).unwrap_or(i32::MAX),
            YearEndRule::Reset | YearEndRule::CarryAll => 0,
        }
    }
}

/// The company's leave year as the law module names it.
fn company_year(settings: &CompanySettings) -> BalanceYear {
    match settings.balance_year {
        BalanceYearSetting::JoiningDate => BalanceYear::JoiningDate,
        BalanceYearSetting::Calendar => BalanceYear::Calendar,
        BalanceYearSetting::Custom { month, day } => {
            BalanceYear::custom(month, day).unwrap_or(BalanceYear::JoiningDate)
        }
    }
}

fn rule_of(settings: &CompanySettings) -> YearEndRule {
    match settings.annual_year_end {
        AnnualYearEnd::CarryAll => YearEndRule::CarryAll,
        AnnualYearEnd::Reset => YearEndRule::Reset,
        AnnualYearEnd::CarryUpTo => YearEndRule::CarryUpTo {
            days: settings.annual_carry_over_max_days,
        },
    }
}

/// Reads the policy of `employee_ids` in three statements (settings, own years, written lines with their newest
/// correction).
pub(crate) async fn policy_of(
    tx: &mut TenantTx,
    employee_ids: &[Uuid],
) -> Result<YearPolicy, AppError> {
    let settings = tenancy::current_settings(tx).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let own_rows: Vec<(Uuid, String, Option<i16>, Option<i16>)> = sqlx::query_as(
        "SELECT employee_id, balance_year, start_month, start_day FROM leave_employee_balance_years \
         WHERE tenant_id = $1 AND employee_id = ANY($2)",
    )
    .bind(tenant)
    .bind(employee_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read employee leave years"))?;
    let mut own = HashMap::with_capacity(own_rows.len());
    for (employee, kind, month, day) in own_rows {
        own.insert(employee, stored_year(&kind, month, day)?);
    }
    // The newest correction of a line, if any, is what stands (d669-1).
    let lines: Vec<(Uuid, String, NaiveDate, i64)> = sqlx::query_as(
        "SELECT l.employee_id, l.leave_type_code, l.year_end, coalesce(c.lapsed_x100, l.lapsed_x100) \
         FROM leave_year_end_lines l \
         LEFT JOIN LATERAL (SELECT lapsed_x100 FROM leave_year_end_corrections x \
             WHERE x.tenant_id = l.tenant_id AND x.employee_id = l.employee_id \
               AND x.leave_type_code = l.leave_type_code AND x.year_end = l.year_end \
             ORDER BY x.created_at DESC, x.id DESC LIMIT 1) c ON true \
         WHERE l.tenant_id = $1 AND l.employee_id = ANY($2)",
    )
    .bind(tenant)
    .bind(employee_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read leave year-end lines"))?;
    let mut recorded: HashMap<(Uuid, String), BTreeMap<NaiveDate, i64>> = HashMap::new();
    for (employee, code, year_end, lapsed) in lines {
        recorded
            .entry((employee, code))
            .or_default()
            .insert(year_end, lapsed);
    }
    Ok(YearPolicy {
        company: company_year(&settings),
        own,
        rule: rule_of(&settings),
        recorded,
    })
}

fn stored_year(kind: &str, month: Option<i16>, day: Option<i16>) -> Result<BalanceYear, AppError> {
    match (kind, month, day) {
        ("JOINING_DATE", _, _) => Ok(BalanceYear::JoiningDate),
        ("CALENDAR", _, _) => Ok(BalanceYear::Calendar),
        ("CUSTOM", Some(month), Some(day)) => u32::try_from(month)
            .ok()
            .zip(u32::try_from(day).ok())
            .and_then(|(month, day)| BalanceYear::custom(month, day))
            .ok_or_else(AppError::internal),
        _ => Err(AppError::internal()),
    }
}

// --- one employee ----------------------------------------------------------------------------------

/// Needs `leave.request.read` on the employee.
pub async fn of_employee(
    leave: &Leave,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<EmployeeBalanceYear, AppError> {
    let today = leave.today();
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = require_on_employee(&mut tx, caller, LEAVE_READ, employee_id).await?;
    let view = view_of(&mut tx, caller, &employee, today).await?;
    tx.commit().await?;
    Ok(view)
}

/// Needs `leave.type.manage` on the employee; never one's own (400 `employee_id` [`OWN_BALANCE_YEAR`]). Written year
/// ends stay as they are; the new year counts after the last of them. Audited (old and new).
pub async fn set_own(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &EmployeeBalanceYearInput,
) -> Result<EmployeeBalanceYear, AppError> {
    let today = leave.today();
    if let Some(BalanceYear::Custom { month, day }) = input.own
        && BalanceYear::custom(month, day).is_none()
    {
        return Err(crate::invalid("own", "INVALID_VALUE"));
    }
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = require_on_employee(&mut tx, caller, LEAVE_MANAGE, employee_id).await?;
    let mine =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id).await?;
    if mine == Some(employee.id) {
        return Err(crate::invalid("employee_id", OWN_BALANCE_YEAR));
    }
    ensure_setup(&mut tx).await?;
    ensure_schedule(&mut tx).await?;
    let before = policy_of(&mut tx, &[employee.id])
        .await?
        .own
        .get(&employee.id)
        .copied();
    let tenant = *tx.tenant().tenant_id.as_uuid();
    match input.own {
        None => {
            sqlx::query(
                "DELETE FROM leave_employee_balance_years WHERE tenant_id = $1 AND employee_id = $2",
            )
            .bind(tenant)
            .bind(employee.id)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("remove employee leave year"))?;
        }
        Some(year) => {
            let (kind, month, day) = year_columns(year);
            sqlx::query(
                "INSERT INTO leave_employee_balance_years (tenant_id, employee_id, balance_year, start_month, \
                 start_day) VALUES ($1, $2, $3, $4, $5) \
                 ON CONFLICT (tenant_id, employee_id) DO UPDATE SET balance_year = EXCLUDED.balance_year, \
                 start_month = EXCLUDED.start_month, start_day = EXCLUDED.start_day",
            )
            .bind(tenant)
            .bind(employee.id)
            .bind(kind)
            .bind(month)
            .bind(day)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("write employee leave year"))?;
        }
    }
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: BALANCE_YEAR_SET,
            entity_type: "employee",
            entity_id: Some(employee.id),
            before: Some(json!({ "own": before })),
            after: Some(json!({ "own": input.own })),
        },
    )
    .await?;
    let view = view_of(&mut tx, caller, &employee, today).await?;
    tx.commit().await?;
    Ok(view)
}

fn year_columns(year: BalanceYear) -> (&'static str, Option<i16>, Option<i16>) {
    match year {
        BalanceYear::JoiningDate => ("JOINING_DATE", None, None),
        BalanceYear::Calendar => ("CALENDAR", None, None),
        BalanceYear::Custom { month, day } => {
            ("CUSTOM", i16::try_from(month).ok(), i16::try_from(day).ok())
        }
    }
}

/// The year of `employee` on `today` (after his written year ends, as the balance counts) and his lines: none of a
/// private type for a reader outside its circle (T-0247 B10, as the balance list; review q669 B1).
async fn view_of(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee: &EmployeeFacts,
    today: NaiveDate,
) -> Result<EmployeeBalanceYear, AppError> {
    let policy = policy_of(tx, &[employee.id]).await?;
    let all = lines_of(tx, employee.id).await?;
    // The year is cut by every written line, also those of a type the reader may not see (q669-9).
    let last_written = all
        .iter()
        .map(|line| line.year_end.as_naive())
        .filter(|day| *day <= today)
        .max();
    let mut private = PrivateLeave::load(tx).await?;
    let mut lines = Vec::with_capacity(all.len());
    for line in all {
        if private
            .shows(tx, caller, employee.id, &line.leave_type_code)
            .await?
        {
            lines.push(line);
        }
    }
    let year = policy.year_of(employee.id);
    let year_start = {
        let mut start = last_written.unwrap_or(employee.hire_date);
        loop {
            let next = year.next_start(employee.hire_date, start);
            if next > today || next == NaiveDate::MAX {
                break start;
            }
            start = next;
        }
    };
    Ok(EmployeeBalanceYear {
        employee_id: employee.id,
        company: policy.company,
        own: policy.own.get(&employee.id).copied(),
        year_start: CivilDate::from_naive(year_start),
        next_year_start: CivilDate::from_naive(year.next_start(employee.hire_date, year_start)),
        lines,
    })
}

type LineRow = (
    String,
    NaiveDate,
    i64,
    i64,
    i64,
    String,
    Option<i32>,
    DateTime<Utc>,
);
type CorrectionRow = (
    String,
    NaiveDate,
    i64,
    String,
    Option<Uuid>,
    Option<Uuid>,
    DateTime<Utc>,
);

async fn lines_of(tx: &mut TenantTx, employee_id: Uuid) -> Result<Vec<LeaveYearEndLine>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let rows: Vec<LineRow> = sqlx::query_as(
        "SELECT leave_type_code, year_end, held_x100, kept_x100, lapsed_x100, rule, cap_days, created_at \
         FROM leave_year_end_lines WHERE tenant_id = $1 AND employee_id = $2 \
         ORDER BY year_end DESC, leave_type_code",
    )
    .bind(tenant)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list leave year-end lines"))?;
    let corrections: Vec<CorrectionRow> = sqlx::query_as(
        "SELECT leave_type_code, year_end, lapsed_x100, reason, corrected_by_membership_id, leave_request_id, \
         created_at FROM leave_year_end_corrections WHERE tenant_id = $1 AND employee_id = $2 \
         ORDER BY created_at DESC, id DESC",
    )
    .bind(tenant)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list leave year-end corrections"))?;
    // The earliest start of a PENDING request per type: a line after it may still get an automatic correction.
    let pending: Vec<(String, NaiveDate)> = sqlx::query_as(
        "SELECT leave_type_code, min(start_date) FROM leave_requests \
         WHERE tenant_id = $1 AND employee_id = $2 AND status = 'PENDING' GROUP BY leave_type_code",
    )
    .bind(tenant)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read pending leave starts"))?;
    let first_pending: HashMap<String, NaiveDate> = pending.into_iter().collect();
    rows.into_iter()
        .map(
            |(code, year_end, held, kept, lapsed, rule, cap_days, written_at)| {
                let corrections = corrections
                    .iter()
                    .filter(|one| one.0 == code && one.1 == year_end)
                    .map(
                        |(_, _, lapsed, reason, by, request, at)| LeaveYearEndCorrection {
                            lapsed_x100: *lapsed,
                            kept_x100: held - lapsed,
                            reason: reason.clone(),
                            corrected_by_membership_id: *by,
                            leave_request_id: *request,
                            corrected_at: Timestamp::from_datetime(*at),
                        },
                    )
                    .collect();
                let pending_request_before = first_pending
                    .get(&code)
                    .is_some_and(|first| *first < year_end);
                Ok(LeaveYearEndLine {
                    leave_type_code: code,
                    year_end: CivilDate::from_naive(year_end),
                    held_x100: held,
                    kept_x100: kept,
                    lapsed_x100: lapsed,
                    rule: LeaveYearEndRule::from_db(&rule).ok_or_else(AppError::internal)?,
                    cap_days,
                    written_at: Timestamp::from_datetime(written_at),
                    corrections,
                    pending_request_before,
                })
            },
        )
        .collect()
}

/// Needs `leave.type.manage` on the employee; never one's own (400 `employee_id` [`OWN_BALANCE_YEAR`]). Writes a
/// correction line for a written year end (the line stays as the job wrote it); the newest correction is what the
/// balance reads from now on. Audited (the lapse before and after, the reason).
pub async fn correct(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &LeaveYearEndCorrectionInput,
) -> Result<EmployeeBalanceYear, AppError> {
    let today = leave.today();
    let reason = input.reason.trim();
    let reason_chars = reason.chars().count();
    if !(MIN_REASON..=MAX_REASON).contains(&reason_chars) {
        return Err(crate::invalid("reason", "INVALID_VALUE"));
    }
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = require_on_employee(&mut tx, caller, LEAVE_MANAGE, employee_id).await?;
    let mine =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id).await?;
    if mine == Some(employee.id) {
        return Err(crate::invalid("employee_id", OWN_BALANCE_YEAR));
    }
    let not_found = || crate::invalid("year_end", "NOT_FOUND");
    if !crate::is_type_code(&input.leave_type_code)
        || !PrivateLeave::load(&mut tx)
            .await?
            .shows(&mut tx, caller, employee.id, &input.leave_type_code)
            .await?
    {
        return Err(not_found());
    }
    let year_end = input.year_end.as_naive();
    // Two corrections of one line never audit the same "before" (d681-3).
    lock_year_ends(&mut tx).await?;
    let held: Option<i64> = sqlx::query_scalar(
        "SELECT held_x100 FROM leave_year_end_lines \
         WHERE tenant_id = $1 AND employee_id = $2 AND leave_type_code = $3 AND year_end = $4",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(&input.leave_type_code)
    .bind(year_end)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("read leave year-end line"))?;
    let held = held.ok_or_else(not_found)?;
    if input.lapsed_x100 < 0 || input.lapsed_x100 > held.max(0) {
        return Err(crate::invalid("lapsed_x100", "OUT_OF_RANGE"));
    }
    let before = policy_of(&mut tx, &[employee.id])
        .await?
        .recorded(employee.id, &input.leave_type_code)
        .get(&year_end)
        .copied();
    sqlx::query(
        "INSERT INTO leave_year_end_corrections (tenant_id, employee_id, leave_type_code, year_end, lapsed_x100, \
         reason, corrected_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(&input.leave_type_code)
    .bind(year_end)
    .bind(input.lapsed_x100)
    .bind(reason)
    .bind(caller.principal.membership_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("write leave year-end correction"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: YEAR_END_CORRECT,
            entity_type: "employee",
            entity_id: Some(employee.id),
            before: Some(json!({
                "leave_type_code": input.leave_type_code, "year_end": input.year_end, "lapsed_x100": before,
            })),
            after: Some(json!({
                "leave_type_code": input.leave_type_code, "year_end": input.year_end,
                "lapsed_x100": input.lapsed_x100, "reason": reason,
            })),
        },
    )
    .await?;
    let view = view_of(&mut tx, caller, &employee, today).await?;
    tx.commit().await?;
    Ok(view)
}

/// After the company changed its settings: registers the daily job if a leave setting was among them (q669-2), so the
/// year ends that pass from now on are written under the settings chosen. Any error is logged, never returned: the
/// settings are saved already, and the decision job registers the schedule too.
pub async fn settings_changed<'k>(
    leave: &Leave,
    tenant: &kernel::TenantContext,
    keys: impl IntoIterator<Item = &'k str>,
) {
    if !keys.into_iter().any(|key| key.starts_with("leave.")) {
        return;
    }
    let registered = async {
        let mut tx = leave.database.begin_tenant(tenant).await?;
        ensure_schedule(&mut tx).await?;
        crate::returns::ensure_schedule(&mut tx).await?;
        tx.commit().await?;
        Ok::<(), AppError>(())
    }
    .await;
    if let Err(error) = registered {
        tracing::warn!(code = ?error.code, "the leave schedules were not registered after a settings change");
    }
}

// --- the daily job ---------------------------------------------------------------------------------

/// Registers the company's daily schedule if it does not exist yet (in the caller's transaction): the decision job
/// calls it when an ACCRUAL leave is approved, and setting an employee's own year does too.
pub(crate) async fn ensure_schedule(tx: &mut TenantTx) -> Result<(), AppError> {
    if jobs::schedule_exists(tx, &SCHEDULE).await? {
        return Ok(());
    }
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT now()")
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("read the database clock"))?;
    // The first day the job writes year ends of (q669-2): the day it is registered, in Saudi Arabia.
    let from = approvals::saudi_date(now);
    jobs::upsert_schedule(tx, &schedule_spec(from)?, now).await?;
    Ok(())
}

fn schedule_spec(from: NaiveDate) -> Result<ScheduleSpec, AppError> {
    Ok(ScheduleSpec {
        name: SCHEDULE,
        kind: YEAR_END_JOB,
        payload: json!({ "from": from.to_string() }),
        cron: CronSchedule::saudi(CRON)?,
        retry: Retry::UpTo(3),
    })
}

/// The first day of a run whose payload has no `from` (a schedule registered before q669-2; q681-2 / d681-4): the day
/// the schedule was registered (Saudi Arabia), never after `today`; `today` when there is no schedule. The schedule's
/// payload gets that day, so every later run reads the same one. Never every past year end: those stay live.
pub(crate) async fn first_day_without_from(
    tx: &mut TenantTx,
    today: NaiveDate,
) -> Result<NaiveDate, AppError> {
    let Some(created) = jobs::schedule_created_at(tx, &SCHEDULE).await? else {
        return Ok(today);
    };
    let from = approvals::saudi_date(created).min(today);
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT now()")
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("read the database clock"))?;
    jobs::upsert_schedule(tx, &schedule_spec(from)?, now).await?;
    Ok(from)
}

/// One transaction-scoped lock per company over its written year ends (d681-3, q681-1): the daily job, HR's
/// correction and a late approval's correction take it before they read the lines, so none of them works from a line
/// or a request another one is changing (READ COMMITTED: the statements after the lock see what the other committed).
async fn lock_year_ends(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('leave.year_end:' || $1::text, 0))")
        .bind(tx.tenant().tenant_id.as_uuid())
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock the leave year ends"))?;
    Ok(())
}

/// The reason of a correction a late approval writes (q681-1).
const LATE_APPROVAL_REASON: &str =
    "Automatic: a leave request that starts before this year end was approved after it was written";

/// q681-1: `request_id` (of `employee_id`, type `code`, from `start`, taking `taken_x100` hundredths of a
/// day) was just approved, in `tx`, after one or
/// more year ends of its balance were written. Writes one automatic correction per written year end whose lapse goes
/// down once the request counts in its year: the lapse it would have had if the request had been approved before the
/// line was written (the rule never raises a balance and never lets more lapse than was held). The written lines and
/// HR's corrections stay; the newest correction stands as always. Audited per correction (system). Returns how many
/// were written: 0 when no written year end comes after the start, or the type has no ACCRUAL version today.
/// For an extended leave (T-0153) `request_id` is the version that was kept, and `before_x100` what it took.
pub(crate) async fn approved_late(
    tx: &mut TenantTx,
    request_id: Uuid,
    employee_id: Uuid,
    code: &str,
    start: NaiveDate,
    (taken_x100, before_x100): (i64, i64),
) -> Result<usize, AppError> {
    lock_year_ends(tx).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let after_start: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM leave_year_end_lines \
         WHERE tenant_id = $1 AND employee_id = $2 AND leave_type_code = $3 AND year_end > $4)",
    )
    .bind(tenant)
    .bind(employee_id)
    .bind(code)
    .bind(start)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read leave year-end lines"))?;
    if !after_start {
        return Ok(0);
    }
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT now()")
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("read the database clock"))?;
    let today = approvals::saudi_date(now);
    let Some(employee) = people::directory::employee_facts(tx, employee_id).await? else {
        return Ok(0);
    };
    let Some(leave_type) = current_versions(tx, today)
        .await?
        .into_iter()
        .find(|one| one.code == code && one.balance_rule == BalanceRule::Accrual)
    else {
        return Ok(0);
    };
    let changes = crate::balances::lapses_after_late_approval(
        tx,
        &employee,
        &leave_type,
        (start, taken_x100, before_x100),
        today,
    )
    .await?;
    for change in &changes {
        sqlx::query(
            "INSERT INTO leave_year_end_corrections (tenant_id, employee_id, leave_type_code, year_end, lapsed_x100, \
             reason, leave_request_id) VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(tenant)
        .bind(employee_id)
        .bind(code)
        .bind(change.year_end)
        .bind(change.lapsed_x100)
        .bind(LATE_APPROVAL_REASON)
        .bind(request_id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("write leave year-end correction"))?;
        audit::record(
            tx,
            &Actor::System,
            &RequestMeta::default(),
            AuditEvent {
                action: YEAR_END_CORRECT,
                entity_type: "employee",
                entity_id: Some(employee_id),
                before: Some(json!({
                    "leave_type_code": code, "year_end": CivilDate::from_naive(change.year_end), "lapsed_x100": change.before_x100,
                })),
                after: Some(json!({
                    "leave_type_code": code, "year_end": CivilDate::from_naive(change.year_end), "lapsed_x100": change.lapsed_x100,
                    "leave_request_id": request_id,
                })),
            },
        )
        .await?;
    }
    Ok(changes.len())
}

/// One written year end whose lapse a late approval lowers ([`approved_late`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LateLapse {
    pub(crate) year_end: NaiveDate,
    /// The lapse that stood before (the line's, or its newest correction's).
    pub(crate) before_x100: i64,
    pub(crate) lapsed_x100: i64,
}

/// Writes every passed year end of every ACCRUAL balance that has no line yet, up to `today` and from `from` on (the
/// job's first day; None = every one): employees employed now or who left within a year. Idempotent (one line per
/// balance and year end). A year end with a PENDING request of the balance starting before it waits until that request
/// is decided (q669-1), at most 60 days (q669-8); approved after that, the request corrects the line itself
/// ([`approved_late`], q681-1). Returns the lines written.
pub async fn record_year_ends(
    tx: &mut TenantTx,
    today: NaiveDate,
    from: Option<NaiveDate>,
) -> Result<usize, AppError> {
    // Before the requests are read: a decision committed while this run waits is seen (q681-1, d681-3).
    lock_year_ends(tx).await?;
    let types: Vec<_> = current_versions(tx, today)
        .await?
        .into_iter()
        .filter(|one| one.balance_rule == BalanceRule::Accrual)
        .collect();
    if types.is_empty() {
        return Ok(0);
    }
    let employees = people::directory::employees_employed_between(
        tx,
        today - Duration::days(ENDED_WITHIN_DAYS),
        today,
    )
    .await?;
    let found = crate::balances::year_ends_due(tx, &employees, &types, today, from).await?;
    if found.waiting > 0 || found.stale > 0 {
        // Counts only (no ids): HR sees the pending requests in the approvals inbox, and the flagged lines.
        tracing::warn!(
            waiting_balances = found.waiting,
            stale_year_ends = found.stale,
            "leave year ends held back by pending requests"
        );
    }
    let due = found.due;
    let mut written = 0usize;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    for line in &due {
        let rule = match line.rule {
            YearEndRule::CarryAll => LeaveYearEndRule::CarryAll,
            YearEndRule::CarryUpTo { .. } => LeaveYearEndRule::CarryUpTo,
            YearEndRule::Reset => LeaveYearEndRule::Reset,
        };
        let cap_days = match line.rule {
            YearEndRule::CarryUpTo { days } => Some(i32::try_from(days).unwrap_or(i32::MAX)),
            _ => None,
        };
        let inserted = sqlx::query(
            "INSERT INTO leave_year_end_lines (tenant_id, employee_id, leave_type_code, year_end, held_x100, \
             kept_x100, lapsed_x100, rule, cap_days) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             ON CONFLICT (tenant_id, employee_id, leave_type_code, year_end) DO NOTHING",
        )
        .bind(tenant)
        .bind(line.employee_id)
        .bind(&line.code)
        .bind(line.year_end.date)
        .bind(line.year_end.held_x100)
        .bind(line.year_end.held_x100 - line.year_end.lapsed_x100)
        .bind(line.year_end.lapsed_x100)
        .bind(rule.db_value())
        .bind(cap_days)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("write leave year-end line"))?;
        written += usize::try_from(inserted.rows_affected()).unwrap_or_default();
    }
    Ok(written)
}

/// A passed year end without a line ([`record_year_ends`]).
pub(crate) struct DueYearEnd {
    pub(crate) employee_id: Uuid,
    pub(crate) code: String,
    pub(crate) year_end: crate::law::YearEnd,
    pub(crate) rule: YearEndRule,
}

/// One run of [`YEAR_END_JOB`] with its `payload`: from its `from` day, or for a payload without one (q681-2 /
/// d681-4) from [`first_day_without_from`].
pub async fn run_year_ends(
    tx: &mut TenantTx,
    payload: &serde_json::Value,
    today: NaiveDate,
) -> Result<usize, AppError> {
    let from = payload
        .get("from")
        .and_then(serde_json::Value::as_str)
        .and_then(|day| day.parse::<NaiveDate>().ok());
    let from = match from {
        Some(day) => day,
        None => first_day_without_from(tx, today).await?,
    };
    record_year_ends(tx, today, Some(from)).await
}

/// The [`YEAR_END_JOB`] handler: one transaction of the job's tenant, today in Saudi Arabia.
#[derive(Clone)]
pub struct YearEndHandler {
    pub clock: std::sync::Arc<dyn kernel::Clock>,
}

impl JobHandler for YearEndHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            let today = approvals::saudi_date(self.clock.now());
            let mut tx = job.begin().await?;
            let written = run_year_ends(&mut tx, &job.payload, today)
                .await
                .map_err(|error| {
                    tracing::error!(code = ?error.code, "leave year-end job failed");
                    JobFailure::retry("leave year-end job failed")
                })?;
            tx.commit().await?;
            tracing::info!(written, "leave year-end job done");
            Ok(())
        })
    }
}
