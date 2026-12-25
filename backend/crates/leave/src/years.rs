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
//! Permissions: `leave.request.read` on the employee to read his year and lines, `leave.type.manage` on him to set his
//! own year (never one's own: [`OWN_BALANCE_YEAR`]).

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

/// Reads the policy of `employee_ids` in three statements (settings, own years, written lines).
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
    let lines: Vec<(Uuid, String, NaiveDate, i64)> = sqlx::query_as(
        "SELECT employee_id, leave_type_code, year_end, lapsed_x100 FROM leave_year_end_lines \
         WHERE tenant_id = $1 AND employee_id = ANY($2)",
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
    let last_written = lines
        .iter()
        .map(|line| line.year_end.as_naive())
        .filter(|day| *day <= today)
        .max();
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

async fn lines_of(tx: &mut TenantTx, employee_id: Uuid) -> Result<Vec<LeaveYearEndLine>, AppError> {
    let rows: Vec<LineRow> = sqlx::query_as(
        "SELECT leave_type_code, year_end, held_x100, kept_x100, lapsed_x100, rule, cap_days, created_at \
         FROM leave_year_end_lines WHERE tenant_id = $1 AND employee_id = $2 \
         ORDER BY year_end DESC, leave_type_code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list leave year-end lines"))?;
    rows.into_iter()
        .map(
            |(code, year_end, held, kept, lapsed, rule, cap_days, written_at)| {
                Ok(LeaveYearEndLine {
                    leave_type_code: code,
                    year_end: CivilDate::from_naive(year_end),
                    held_x100: held,
                    kept_x100: kept,
                    lapsed_x100: lapsed,
                    rule: LeaveYearEndRule::from_db(&rule).ok_or_else(AppError::internal)?,
                    cap_days,
                    written_at: Timestamp::from_datetime(written_at),
                })
            },
        )
        .collect()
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
    let spec = ScheduleSpec {
        name: SCHEDULE,
        kind: YEAR_END_JOB,
        payload: json!({}),
        cron: CronSchedule::saudi(CRON)?,
        retry: Retry::UpTo(3),
    };
    jobs::upsert_schedule(tx, &spec, now).await?;
    Ok(())
}

/// Writes every passed year end of every ACCRUAL balance that has no line yet, up to `today`: employees employed now
/// or who left within a year. Idempotent (one line per balance and year end). A year end with a PENDING request of the
/// balance starting before it waits until that request is decided (a line is final; review q669-1). Returns the lines
/// written.
pub async fn record_year_ends(tx: &mut TenantTx, today: NaiveDate) -> Result<usize, AppError> {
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
    let due = crate::balances::year_ends_due(tx, &employees, &types, today).await?;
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
            let written = record_year_ends(&mut tx, today).await.map_err(|error| {
                tracing::error!(code = ?error.code, "leave year-end job failed");
                JobFailure::retry("leave year-end job failed")
            })?;
            tx.commit().await?;
            tracing::info!(written, "leave year-end job done");
            Ok(())
        })
    }
}
