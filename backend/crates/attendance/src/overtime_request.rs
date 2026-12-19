//! Overtime requests (card T-0207, slice 2, migration 0064): an employee, or HR for him, asks for the
//! overtime minutes of ONE day, before or after the work. Asking writes the request and its approvals
//! request (type [`APPROVAL_TYPE_CODE`]) in one transaction; the decision comes back through
//! [`crate::decision`].
//!
//! - It never pays anything. Payroll reads the minutes HR accepts on the monthly sheet, as before. An approved
//!   request changes what the sheet OFFERS for the day: the smaller of the approved and the worked minutes
//!   ([`offered`]). So there is no third way into the salary, and no hour can enter twice through one.
//! - Approved or taken back on an open sheet: the earlier answer on that day no longer counts, HR answers
//!   again. On a confirmed sheet it becomes a difference where the answer could change
//!   ([`answer_holds`]).
//! - One waiting or approved request a day, also behind two calls at once (unique index).
//! - While it waits it is cancelled in its approval request. Once approved, the employee takes it back
//!   before the day, HR ([`SHEET_MANAGE`]) at any time.
//! - Reasons are free text under RLS: never logged, in a notice, in the audit log or in the request.

use std::cmp::Ordering;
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
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

use crate::book::{load_book, unit_chains};
use crate::compute::{DayPlan, DayStatus, OpenMode, OvertimeMode, OvertimeRule, PlanKind};
use crate::corrections::{decode_cursor, resolve_employee};
use crate::sheet::{FactDays, SheetDifferenceCause, SheetOvertimeRequest, fact_changed};
use crate::short_absence::MAX_DAYS_AHEAD;
use crate::{
    ATTENDANCE_READ, AbsenceCalendar, Attendance, CORRECTION_SUBMIT, MODULE, SHEET_MANAGE,
    ensure_setup, field_error, invalid, query_failed, require_on_employee,
};

/// The approvals request type of overtime requests.
pub const APPROVAL_TYPE_CODE: &str = "overtime_request";
pub const SUBMITTED: Action = Action::new("time.overtime_request.submit");
pub const DECIDED: Action = Action::new("time.overtime_request.decide");
pub const WITHDRAWN: Action = Action::new("time.overtime_request.withdraw");
const ENTITY_TYPE: &str = "time_overtime_request";
const MAX_REASON: usize = 500;
/// The minutes of a day.
const MAX_MINUTES: i64 = 24 * 60;
/// The state change of a record, as the task engine reads it (`tasks::engine::RECORD_STATE_CHANGED`).
const RECORD_STATE_CHANGED: EventType = EventType::from_static("record.state_changed");

macro_rules! request_columns {
    () => {
        "id, employee_id, work_date, minutes, worked_minutes, reason, status, approval_request_id, \
         requested_by_membership_id, decided_at, withdrawn_at, withdrawn_by_membership_id, withdraw_reason, created_at"
    };
}

/// The built-in approvals type. Default path: the direct manager (2 days, then HR administrators).
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "عمل إضافي",
        name_en: "Overtime",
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

// --- the pure rules -------------------------------------------------------------------------------

/// What HR is offered to accept of `worked` overtime minutes: with an approved request the smaller of the
/// two, without one all of them.
pub(crate) fn offered(approved: Option<i64>, worked: i64) -> i64 {
    approved.map_or(worked, |approved| approved.min(worked))
}

/// An answer that accepted `accepted` of `worked` minutes while `before` were approved still holds now that
/// `now` are. An approval that offers no more than was accepted asks nothing new, and neither does a
/// withdrawal that leaves nothing accepted without its request.
pub(crate) fn answer_holds(
    (before, now): (Option<i64>, Option<i64>),
    accepted: i64,
    worked: i64,
) -> bool {
    let (before, now) = (before.unwrap_or(0), now.unwrap_or(0));
    let by_request = now.min(worked);
    match now.cmp(&before) {
        Ordering::Equal => true,
        Ordering::Greater => accepted >= by_request,
        Ordering::Less => accepted <= by_request,
    }
}

// --- shapes ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OvertimeRequestStatus {
    /// In approval (or returned to the requester for changes).
    Pending,
    Approved,
    Rejected,
    /// Cancelled before it was decided.
    Cancelled,
    /// Approved, then taken back.
    Withdrawn,
}

impl OvertimeRequestStatus {
    pub const ALL: [OvertimeRequestStatus; 5] = [
        OvertimeRequestStatus::Pending,
        OvertimeRequestStatus::Approved,
        OvertimeRequestStatus::Rejected,
        OvertimeRequestStatus::Cancelled,
        OvertimeRequestStatus::Withdrawn,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            OvertimeRequestStatus::Pending => "PENDING",
            OvertimeRequestStatus::Approved => "APPROVED",
            OvertimeRequestStatus::Rejected => "REJECTED",
            OvertimeRequestStatus::Cancelled => "CANCELLED",
            OvertimeRequestStatus::Withdrawn => "WITHDRAWN",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.db_value() == value)
    }
}

/// A new overtime request.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct OvertimeRequestInput {
    /// The employee; omit for yourself (your user must be linked to an employee).
    pub employee_id: Option<Uuid>,
    /// The day of the work: past, or at most 62 days ahead.
    pub work_date: CivilDate,
    /// 1–1440.
    pub minutes: i64,
    /// 1–500 characters.
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OvertimeRequest {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub work_date: CivilDate,
    /// The minutes asked for. What is paid is decided on the monthly sheet.
    pub minutes: i64,
    /// The overtime attendance had counted when it was asked for; null = the day was not over.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub worked_minutes: Option<i64>,
    pub reason: String,
    pub status: OvertimeRequestStatus,
    /// The approvals request (decide / cancel / history at `/v1/approvals/requests/{id}`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub requested_by_membership_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    /// WITHDRAWN only.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub withdrawal: Option<OvertimeRequestWithdrawal>,
    pub created_at: Timestamp,
}

/// Who took an approved overtime request back, when and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OvertimeRequestWithdrawal {
    pub withdrawn_at: Timestamp,
    pub withdrawn_by_membership_id: Uuid,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OvertimeRequestPage {
    pub items: Vec<OvertimeRequest>,
    pub page: PageInfo,
}

/// Take an approved overtime request back.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct OvertimeRequestWithdrawInput {
    /// 3–300 characters; the employee can read it.
    pub reason: String,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct OvertimeRequestFilter {
    /// One employee (scope-checked); omit for the whole company (company-wide read), otherwise your own.
    pub employee_id: Option<Uuid>,
    pub status: Option<OvertimeRequestStatus>,
}

/// What is asked for, before it is sent.
#[derive(Debug, Clone, Copy)]
pub struct OvertimePreviewQuery {
    pub employee_id: Option<Uuid>,
    pub work_date: CivilDate,
    pub minutes: Option<i64>,
}

/// The day, what attendance counted on it, and whether the request would be accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OvertimeRequestPreview {
    pub employee_id: Uuid,
    pub work_date: CivilDate,
    /// The overtime attendance counted on that day so far; null = the day is not over.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub worked_minutes: Option<i64>,
    /// Less than this on a day is not counted as overtime; null when overtime is never counted on it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub min_minutes: Option<i64>,
    /// His work pattern accepts overtime by itself: it is paid without a request and without an answer of HR.
    pub counted_without_request: bool,
    /// Why sending it would be refused; null = it would be accepted.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem: Option<OvertimeRequestProblem>,
    pub effect: OvertimeRequestEffect,
}

/// Why overtime cannot be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OvertimeRequestProblem {
    /// Overtime is never counted for him on that day: not employed, no work pattern, exempt from punching, or
    /// a pattern that counts none.
    NotCounted,
    /// An approved leave covers the day.
    OnLeave,
    /// Less than his pattern counts as overtime.
    BelowMinimum,
    /// Another one of his waits or is approved for that day.
    AlreadyAsked,
}

impl OvertimeRequestProblem {
    fn refusal(self) -> AppError {
        match self {
            OvertimeRequestProblem::NotCounted => invalid("work_date", "NOT_COUNTED"),
            OvertimeRequestProblem::OnLeave => invalid("work_date", "ON_LEAVE"),
            OvertimeRequestProblem::BelowMinimum => invalid("minutes", "BELOW_MINIMUM"),
            OvertimeRequestProblem::AlreadyAsked => refused(
                ErrorCode::Conflict,
                ("work_date", "ALREADY_ASKED"),
                "Another overtime request for this day waits or is approved.",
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

/// How an approved request reaches the salary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OvertimeRequestEffect {
    /// The month is open: HR is offered the approved minutes on its attendance sheet, as far as they were worked.
    Sheet,
    /// The sheet is confirmed: HR decides the difference in a later month.
    LaterDifference,
    /// The pay run was sent and the month was never confirmed: nothing changes by itself.
    PayRunClosed,
    /// The company's salaries do not read the sheet: HR enters overtime in the pay run by hand.
    EnteredByHand,
}

// --- the checks -----------------------------------------------------------------------------------

/// The overtime rule of a day, or why there is none: the cases of [`crate::compute::compute_day`] in its order.
fn rule_of(
    plan: Option<&DayPlan>,
    holiday: bool,
    on_leave: bool,
    exempt: bool,
) -> Result<OvertimeRule, OvertimeRequestProblem> {
    if on_leave && !holiday {
        return Err(OvertimeRequestProblem::OnLeave);
    }
    let Some(plan) = plan.filter(|plan| plan.overtime.mode != OvertimeMode::None) else {
        return Err(OvertimeRequestProblem::NotCounted);
    };
    // The hours of a week have no end on one work day.
    let weekly = matches!(&plan.kind, PlanKind::Open(open) if open.mode == OpenMode::Weekly);
    if !holiday && (exempt || (plan.work_day && weekly)) {
        return Err(OvertimeRequestProblem::NotCounted);
    }
    Ok(plan.overtime)
}

#[derive(Default)]
struct Checked {
    worked_minutes: Option<i64>,
    rule: Option<OvertimeRule>,
    problem: Option<OvertimeRequestProblem>,
}

async fn check(
    module: &Attendance,
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    date: NaiveDate,
    minutes: Option<i64>,
) -> Result<Checked, AppError> {
    let mut checked = Checked::default();
    if date < employee.hire_date || employee.end_date.is_some_and(|end| date > end) {
        checked.problem = Some(OvertimeRequestProblem::NotCounted);
        return Ok(checked);
    }
    if date < module.today() {
        checked.worked_minutes = Some(worked_on(module, tx, employee, date).await?);
    }
    let calendar = module.calendar.as_ref();
    let holiday = calendar.holidays(tx, date, date).await?.contains(&date);
    let leaves = calendar
        .approved_leave(tx, &[employee.id], date, date)
        .await?;
    let on_leave = leaves
        .iter()
        .any(|l| l.employee_id == employee.id && l.start <= date && date <= l.end);
    let book = load_book(tx).await?;
    let units = unit_chains(tx, std::slice::from_ref(employee)).await?;
    let chain = units.get(&employee.id).map_or(&[][..], Vec::as_slice);
    let resolved = book.resolve(employee.id, chain, date, false);
    let plan = book.plan(&resolved, date, book.ramadan(employee.id, date));
    let exempt = book.exempt(employee.id, date);
    let rule = match rule_of(plan.as_ref(), holiday, on_leave, exempt) {
        Ok(rule) => rule,
        Err(problem) => {
            checked.problem = Some(problem);
            return Ok(checked);
        }
    };
    checked.rule = Some(rule);
    let asked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM time_overtime_requests WHERE tenant_id = $1 AND employee_id = $2 \
         AND work_date = $3 AND status IN ('PENDING', 'APPROVED'))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(date)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find overtime request of a day"))?;
    checked.problem = if asked {
        Some(OvertimeRequestProblem::AlreadyAsked)
    } else if minutes.is_some_and(|minutes| minutes < rule.min_minutes) {
        Some(OvertimeRequestProblem::BelowMinimum)
    } else {
        None
    };
    Ok(checked)
}

/// The overtime attendance counts on a day that is over, as the sheet counts it.
async fn worked_on(
    module: &Attendance,
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    date: NaiveDate,
) -> Result<i64, AppError> {
    let days = crate::report::compute(module, tx, std::slice::from_ref(employee), date, date)
        .await?
        .remove(&employee.id)
        .unwrap_or_default();
    Ok(days.first().map_or(0, |day| {
        let result = day.settled();
        if result.status == DayStatus::Absent {
            return 0;
        }
        (result.overtime_minutes + result.unapproved_overtime_minutes).clamp(0, MAX_MINUTES)
    }))
}

/// What is wrong with the day and the minutes themselves.
fn format_errors(module: &Attendance, date: NaiveDate, minutes: Option<i64>) -> Vec<FieldError> {
    let mut problems = Vec::new();
    if date > module.today() + Duration::days(MAX_DAYS_AHEAD) {
        problems.push(field_error("work_date", "TOO_FAR_AHEAD"));
    }
    if minutes.is_some_and(|minutes| !(1..=MAX_MINUTES).contains(&minutes)) {
        problems.push(field_error("minutes", "INVALID_VALUE"));
    }
    problems
}

/// [`approvals::TakenBack`]: the overtime requests among these that were taken back.
#[derive(Debug, Clone, Copy, Default)]
pub struct TakenBackOvertime;

impl approvals::TakenBack for TakenBackOvertime {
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
                "SELECT approval_request_id, withdrawn_at FROM time_overtime_requests \
                 WHERE tenant_id = $1 AND approval_request_id = ANY($2) AND withdrawn_at IS NOT NULL",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(request_ids)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read overtime requests taken back"))?;
            Ok(rows.into_iter().collect())
        })
    }
}

// --- services -------------------------------------------------------------------------------------

/// What would happen, without sending anything. The rights of [`submit`].
pub async fn preview(
    module: &Attendance,
    caller: &Caller<'_>,
    query: &OvertimePreviewQuery,
) -> Result<OvertimeRequestPreview, AppError> {
    let date = query.work_date.as_naive();
    let problems = format_errors(module, date, query.minutes);
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, query.employee_id).await?;
    ensure_setup(&mut tx).await?;
    // Boxed: it computes the day, a large future inside this one.
    let checked = Box::pin(check(module, &mut tx, &employee, date, query.minutes)).await?;
    let source = tenancy::settings::sheet_policy(&mut tx)
        .await?
        .attendance_source;
    let (entity, confirmed) = crate::sheet::sheet_of_day(&mut tx, &employee, date).await?;
    let month = date.with_day(1).unwrap_or(date);
    let run = module
        .payroll_locks
        .run_state(&mut tx, entity, month, false)
        .await?;
    tx.commit().await?;
    Ok(OvertimeRequestPreview {
        employee_id: employee.id,
        work_date: query.work_date,
        worked_minutes: checked.worked_minutes,
        min_minutes: checked.rule.map(|rule| rule.min_minutes),
        counted_without_request: checked.rule.is_some_and(|rule| !rule.needs_assignment),
        problem: checked.problem,
        effect: if source != SheetAttendanceSource::ConfirmedSheet {
            OvertimeRequestEffect::EnteredByHand
        } else if confirmed {
            OvertimeRequestEffect::LaterDifference
        } else if run.closed() {
            OvertimeRequestEffect::PayRunClosed
        } else {
            OvertimeRequestEffect::Sheet
        },
    })
}

/// For oneself: `time.correction.submit`; for another employee: `time.correction.submit_on_behalf`
/// with a scope covering him. The approvals permissions apply as well. Audited.
pub async fn submit(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &OvertimeRequestInput,
) -> Result<OvertimeRequest, AppError> {
    let date = input.work_date.as_naive();
    let reason = input.reason.trim();
    let mut problems = format_errors(module, date, Some(input.minutes));
    if !(1..=MAX_REASON).contains(&reason.chars().count()) {
        problems.push(field_error("reason", "INVALID_VALUE"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, input.employee_id).await?;
    ensure_setup(&mut tx).await?;
    // Two requests about one employee are checked one after the other.
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('time.overtime_request:' || $1::text, 0))",
    )
    .bind(employee.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("lock overtime requests of an employee"))?;
    let minutes = Some(input.minutes);
    let checked = Box::pin(check(module, &mut tx, &employee, date, minutes)).await?;
    if let Some(problem) = checked.problem {
        return Err(problem.refusal());
    }
    let small = |value: i64| i32::try_from(value).map_err(|_| AppError::internal());
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO time_overtime_requests (tenant_id, employee_id, work_date, minutes, worked_minutes, reason, \
         requested_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(date)
    .bind(small(input.minutes)?)
    .bind(checked.worked_minutes.map(small).transpose()?)
    .bind(reason)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert overtime request"))?;
    let mut facts = json!({ "work_date": input.work_date.to_string(), "minutes": input.minutes });
    if let Some(worked) = checked.worked_minutes {
        facts["worked_minutes"] = json!(worked);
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
        "UPDATE time_overtime_requests SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(approval.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("link approval request"))?;
    let after = json!({
        "employee_id": employee.id, "work_date": input.work_date, "minutes": input.minutes,
        "worked_minutes": checked.worked_minutes, "approval_request_id": approval.id,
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
) -> Result<OvertimeRequest, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ATTENDANCE_READ).await?;
    let request = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, ATTENDANCE_READ, request.employee_id).await?;
    tx.commit().await?;
    Ok(request)
}

/// Needs `time.attendance.read`: on the employee when filtered; company-wide for the whole company;
/// otherwise the caller's own. Newest work date first.
pub async fn list(
    module: &Attendance,
    caller: &Caller<'_>,
    filter: OvertimeRequestFilter,
    page: &PageRequest,
) -> Result<OvertimeRequestPage, AppError> {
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
                return Ok(OvertimeRequestPage {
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
        request_columns!(),
        " FROM time_overtime_requests WHERE tenant_id = $1 \
           AND ($2::uuid IS NULL OR employee_id = $2) AND ($3::text IS NULL OR status = $3) \
           AND ($4::date IS NULL OR (work_date, id) < ($4, $5)) \
         ORDER BY work_date DESC, id DESC LIMIT $6"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(filter.status.map(OvertimeRequestStatus::db_value))
    .bind(after_date)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list overtime requests"))?;
    tx.commit().await?;
    let mut items = rows
        .iter()
        .map(to_request)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read overtime request"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = items.len() > limit;
    items.truncate(limit);
    let page = match items.last() {
        Some(last) if more => PageInfo::more(format!("{}_{}", last.work_date, last.id.simple()))
            .map_err(|_| AppError::internal())?,
        _ => PageInfo::last(),
    };
    Ok(OvertimeRequestPage { items, page })
}

/// Takes an APPROVED request back: what was accepted because of it waits for HR again. His own, before the
/// day: `time.correction.submit`; anybody else's: `time.sheet.manage` covering him. Pressed again: the same
/// answer, nothing happens twice. Audited; he is told when it was not he.
pub async fn withdraw(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &OvertimeRequestWithdrawInput,
) -> Result<OvertimeRequest, AppError> {
    let reason = input.reason.trim();
    if !(3..=300).contains(&reason.chars().count()) {
        return Err(invalid("reason", "INVALID_LENGTH"));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ATTENDANCE_READ).await?;
    sqlx::query(
        "SELECT id FROM time_overtime_requests WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("lock overtime request"))?;
    let request = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let employee =
        require_on_employee(&mut tx, caller, ATTENDANCE_READ, request.employee_id).await?;
    let own = employee.membership_id == Some(caller.principal.membership_id);
    if own {
        caller.grants(&mut tx, CORRECTION_SUBMIT).await?;
    } else {
        require_on_employee(&mut tx, caller, SHEET_MANAGE, request.employee_id).await?;
    }
    if request.status == OvertimeRequestStatus::Withdrawn {
        tx.commit().await?;
        return Ok(request);
    }
    if request.status != OvertimeRequestStatus::Approved {
        return Err(refused(
            ErrorCode::Conflict,
            ("status", "NOT_APPROVED"),
            "Only an approved overtime request is taken back.",
        ));
    }
    if own && request.work_date.as_naive() <= module.today() {
        return Err(refused(
            ErrorCode::Forbidden,
            ("overtime_request_id", "OWN_RECORD"),
            "The day has come. Ask HR to take it back.",
        ));
    }
    sqlx::query(
        "UPDATE time_overtime_requests SET status = 'WITHDRAWN', withdrawn_at = now(), \
         withdrawn_by_membership_id = $3, withdraw_reason = $4 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(caller.principal.membership_id)
    .bind(reason)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("take overtime request back"))?;
    // Boxed: it computes the days again, a large future inside this one.
    Box::pin(reach_the_sheet(module.calendar.as_ref(), &mut tx, &request)).await?;
    if let Some(approval) = request.approval_request_id {
        // Nobody has to finish what a task rule opened for it.
        let payload = json!({
            "record_type": "REQUEST", "record_id": approval, "state": "CANCELLED", "cancelled": true,
        });
        jobs::publish(&mut tx, DomainEvent::new(RECORD_STATE_CHANGED, payload))
            .await
            .map_err(|_| AppError::internal())?;
        if let Some(member) = employee.membership_id.filter(|_| !own) {
            let notice = alerts::Notice::new(
                alerts::NotificationKind::OvertimeRequestWithdrawn,
                alerts::EntityType::ApprovalRequest,
                approval,
            )
            .about(Some(employee.id))
            .with(alerts::NotificationParams {
                due_date: Some(request.work_date),
                ..alerts::NotificationParams::default()
            });
            alerts::notify(&mut tx, &notice, &[member]).await?;
        }
    }
    let before = json!({ "status": request.status });
    let after = json!({
        "status": OvertimeRequestStatus::Withdrawn, "employee_id": request.employee_id,
        "work_date": request.work_date, "minutes": request.minutes,
    });
    let actor = Actor::from_principal(&caller.principal);
    record(&mut tx, &actor, meta, WITHDRAWN, id, (Some(before), after)).await?;
    let request = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(request)
}

/// On a confirmed day the change becomes a difference.
async fn reach_the_sheet(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    request: &OvertimeRequest,
) -> Result<(), AppError> {
    let day = request.work_date.as_naive();
    let fact = FactDays {
        employee_id: request.employee_id,
        from: day,
        to: day,
    };
    fact_changed(calendar, tx, &[fact], SheetDifferenceCause::OvertimeRequest).await
}

// --- for the decision job and the sheet -----------------------------------------------------------

/// Applies the decision of `approval` (job [`crate::decision`]). False: no waiting overtime request of this
/// approval, so an event that comes twice does nothing.
pub(crate) async fn decide(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    (id, approval): (Uuid, Uuid),
    status: OvertimeRequestStatus,
) -> Result<bool, AppError> {
    let moved: Option<Uuid> = sqlx::query_scalar(
        "UPDATE time_overtime_requests SET status = $4, decided_at = now() \
         WHERE tenant_id = $1 AND id = $2 AND approval_request_id = $3 AND status = 'PENDING' RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(approval)
    .bind(status.db_value())
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("decide overtime request"))?;
    if moved.is_none() {
        return Ok(false);
    }
    if status == OvertimeRequestStatus::Approved {
        let request = load(tx, id).await?.ok_or_else(AppError::internal)?;
        reach_the_sheet(calendar, tx, &request).await?;
    }
    let before = json!({ "status": OvertimeRequestStatus::Pending });
    let change = (Some(before), json!({ "status": status }));
    let meta = RequestMeta::default();
    record(tx, &Actor::System, &meta, DECIDED, id, change).await?;
    Ok(true)
}

/// The approved minutes per employee and day.
pub(crate) async fn approved(
    tx: &mut TenantTx,
    employees: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<HashMap<(Uuid, NaiveDate), i64>, AppError> {
    let rows: Vec<(Uuid, NaiveDate, i32)> = sqlx::query_as(
        "SELECT employee_id, work_date, minutes FROM time_overtime_requests \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND work_date BETWEEN $3 AND $4 AND status = 'APPROVED'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read approved overtime requests"))?;
    Ok(rows
        .into_iter()
        .map(|(employee, date, minutes)| ((employee, date), i64::from(minutes)))
        .collect())
}

/// What the rows of a sheet show: the requests that wait, were approved or were refused, per employee and day.
pub(crate) async fn on_sheet(
    tx: &mut TenantTx,
    employees: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<HashMap<(Uuid, NaiveDate), Vec<SheetOvertimeRequest>>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        request_columns!(),
        " FROM time_overtime_requests WHERE tenant_id = $1 AND employee_id = ANY($2) \
           AND work_date BETWEEN $3 AND $4 AND status IN ('PENDING', 'APPROVED', 'REJECTED') ORDER BY created_at, id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read overtime requests of a sheet"))?;
    let mut map: HashMap<(Uuid, NaiveDate), Vec<SheetOvertimeRequest>> = HashMap::new();
    for row in &rows {
        let request = to_request(row).map_err(query_failed("read overtime request"))?;
        map.entry((request.employee_id, request.work_date.as_naive()))
            .or_default()
            .push(SheetOvertimeRequest {
                id: request.id,
                approval_request_id: request.approval_request_id,
                minutes: request.minutes,
                status: request.status,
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

async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<OvertimeRequest>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        request_columns!(),
        " FROM time_overtime_requests WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find overtime request"))?;
    row.as_ref()
        .map(to_request)
        .transpose()
        .map_err(query_failed("read overtime request"))
}

fn to_request(row: &sqlx::postgres::PgRow) -> Result<OvertimeRequest, sqlx::Error> {
    let status: String = row.try_get("status")?;
    let date: NaiveDate = row.try_get("work_date")?;
    let at = |column: &str| -> Result<Option<Timestamp>, sqlx::Error> {
        let at: Option<DateTime<Utc>> = row.try_get(column)?;
        Ok(at.map(Timestamp::from_datetime))
    };
    let minutes: i32 = row.try_get("minutes")?;
    let worked: Option<i32> = row.try_get("worked_minutes")?;
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    let withdrawal = match at("withdrawn_at")? {
        None => None,
        Some(withdrawn_at) => Some(OvertimeRequestWithdrawal {
            withdrawn_at,
            withdrawn_by_membership_id: row.try_get("withdrawn_by_membership_id")?,
            reason: row.try_get("withdraw_reason")?,
        }),
    };
    Ok(OvertimeRequest {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        work_date: CivilDate::from_naive(date),
        minutes: i64::from(minutes),
        worked_minutes: worked.map(i64::from),
        reason: row.try_get("reason")?,
        status: OvertimeRequestStatus::from_db(&status)
            .ok_or_else(|| sqlx::Error::Decode("unknown overtime request status".into()))?,
        approval_request_id: row.try_get("approval_request_id")?,
        requested_by_membership_id: row.try_get("requested_by_membership_id")?,
        decided_at: at("decided_at")?,
        withdrawal,
        created_at: Timestamp::from_datetime(created_at),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compute::OpenRule;

    #[test]
    fn codes_match_their_wire_text_and_the_default_path_is_valid() {
        for status in OvertimeRequestStatus::ALL {
            let text = status.db_value();
            assert_eq!(serde_json::to_value(status).unwrap(), text);
            assert_eq!(OvertimeRequestStatus::from_db(text), Some(status));
        }
        assert!(approvals::chain::validate_steps(&approval_type().default_steps).is_ok());
    }

    #[test]
    fn the_smaller_of_approved_and_worked_is_offered() {
        for (approved, worked, expected) in [
            (None, 120, 120),
            (Some(180), 120, 120),
            (Some(60), 120, 60),
            (Some(60), 0, 0),
        ] {
            assert_eq!(offered(approved, worked), expected, "{approved:?} {worked}");
        }
    }

    #[test]
    fn an_answer_is_asked_again_only_when_the_request_could_change_it() {
        // ((approved before, approved now), accepted, still holds) of 120 worked minutes.
        for (change, accepted, holds) in [
            ((None, None), 0, true),
            ((Some(60), Some(60)), 120, true),
            // Approved late: refused before, or accepted as much already.
            ((None, Some(60)), 0, false),
            ((None, Some(60)), 30, false),
            ((None, Some(60)), 60, true),
            ((None, Some(300)), 120, true),
            // Taken back: accepted with it, or nothing was.
            ((Some(120), None), 120, false),
            ((Some(120), None), 0, true),
            // Taken back and asked for again with less.
            ((Some(120), Some(60)), 120, false),
            ((Some(120), Some(60)), 60, true),
        ] {
            let found = answer_holds(change, accepted, 120);
            assert_eq!(found, holds, "{change:?} {accepted}");
        }
    }

    #[test]
    fn overtime_is_asked_for_only_where_it_is_counted() {
        use OvertimeRequestProblem::{NotCounted, OnLeave};
        let plan = |work_day: bool, weekly: bool, mode: OvertimeMode| DayPlan {
            work_day,
            kind: if weekly {
                PlanKind::Open(OpenRule {
                    mode: OpenMode::Weekly,
                    required_minutes: 2_400,
                    earliest: None,
                })
            } else {
                PlanKind::Fixed(Vec::new())
            },
            overtime: OvertimeRule {
                mode,
                ..OvertimeRule::default()
            },
            ..DayPlan::rest()
        };
        let counts = plan(true, false, OvertimeMode::AfterEnd);
        let none = plan(true, false, OvertimeMode::None);
        let weekly = plan(true, true, OvertimeMode::AfterTarget);
        let weekly_rest = plan(false, true, OvertimeMode::AfterTarget);
        let rest = DayPlan::rest();
        for (plan, (holiday, on_leave, exempt), problem) in [
            (Some(&counts), (false, false, false), None),
            (Some(&rest), (false, false, false), None),
            (Some(&weekly_rest), (false, false, false), None),
            (Some(&weekly), (false, false, false), Some(NotCounted)),
            (Some(&weekly), (true, false, false), None),
            (Some(&none), (false, false, false), Some(NotCounted)),
            (None, (false, false, false), Some(NotCounted)),
            (Some(&counts), (false, true, false), Some(OnLeave)),
            // A holiday inside a leave is the holiday's, as in the judged day.
            (Some(&counts), (true, true, false), None),
            (Some(&counts), (false, false, true), Some(NotCounted)),
            (Some(&counts), (true, false, true), None),
        ] {
            let found = rule_of(plan, holiday, on_leave, exempt).err();
            assert_eq!(found, problem, "{plan:?} {holiday} {on_leave} {exempt}");
        }
    }
}
