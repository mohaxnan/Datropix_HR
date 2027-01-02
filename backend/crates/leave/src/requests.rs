//! Leave requests. Submit writes the leave row AND its approvals request (type `leave`, subject =
//! the employee, entity = the leave row) in ONE transaction; the approvals engine then runs the
//! chain, and its outbox events come back through [`crate::decision`].
//!
//! Checks on submit, in this order: permission (self, or on behalf + scope on the employee), type
//! version in force on the start date and enabled, employment (active, dates inside it), gender,
//! minimum service, counted days > 0, per-request min / max, once per employment, no overlap with
//! a PENDING / APPROVED request, the balance (annual) or the sick tiers, then the paper the type asks
//! for ([`crate::paper`]). A per-employee
//! advisory lock serializes concurrent submits of one employee.
//!
//! T-0178: a type HR records (`self_service` false) is refused to the employee herself; a type with a notice refuses a
//! self-sent request that starts too soon (HR may send it: the request then carries `LATE_EXAM_REQUEST`); the event
//! date and the leaves of the same birth or death are checked by [`crate::events`]. A private type shows as code
//! `private` to every reader outside the employee and the holders of `leave.paper.open` (the circle of the paper),
//! also in the facts of its approval request.
//!
//! T-0252 S2: an ACCRUAL balance counts the days earned up to the request's last day, not its start: with
//! `leave.annual_availability` `ACCRUED` (default) what is accrued by then, with `FULL_YEAR` the whole service year of
//! the last day. The carry-over cap applies up to the start (a request counts in the service year it starts in).
//!
//! T-0254 S1: the start date lies inside the request window of the type ([`crate::window`]); outside it only a holder
//! of `leave.request.outside_window` with the employee in scope passes, with a reason written in the audit entry.
//!
//! T-0254 S2: a type counted in working days counts the employee's own work days (`counting`: his published
//! schedule, else the company weekend); the counted dates are stored on the request (`counted_dates`) and never
//! counted again, also not while it is PENDING: a roster change after the submit does not move a sent request.
//!
//! T-0253: a request may be for the first or the second half of one work day (`day_part`, [`crate::half_day`]): the
//! company setting and the type must allow it, the half's clock times come from the employee's shift of that day and
//! are stored with the request, and it takes half a day from the balance (`days_x100` 50; `days` stays 1, the counted
//! date). Two halves of one day are two requests; a half never overlaps a whole-day request or the same half.
//!
//! T-0248: a type with `max_days_per_year` refuses a request above it (`end_date` ABOVE_YEARLY_LIMIT, per calendar year);
//! a private type on behalf of an employee needs the circle of her paper (403 before any rule that reads her leaves).

use access::Caller;
use approvals::requests::SubmitInput;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, PageInfo, PageRequest, Timestamp};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use tenancy::settings::AnnualAvailability;
use uuid::Uuid;

use crate::balances::{LeaveBalance, balance_projected};
use crate::cancel::LeaveCancellation;
use crate::changes::{self, LeaveChangeKind, LeaveOpenChange};
use crate::counting::{CountedDays, DayCounter};
use crate::events;
use crate::half_day::{self, DayPart, HALF_DAY_X100, HalfDay, HalfWindow};
use crate::law::{self, BalanceRule, DayCount, EventRule, PayTier, TierDay, TieredLeave, codes};
use crate::paper::{self, LeavePaper};
use crate::privacy::PrivateLeave;
use crate::tiers::{self, DaysOff};
use crate::types::{LeaveType, current_versions, version_at};
use crate::window;
use crate::{
    APPROVAL_TYPE_CODE, LEAVE_READ, Leave, REQUEST_OUTSIDE_WINDOW, REQUEST_SUBMIT,
    REQUEST_SUBMIT_ON_BEHALF, ensure_setup, field_error, holds_on, invalid, is_type_code,
    query_failed, require_on_employee,
};

pub const REQUEST_SUBMITTED: Action = Action::new("leave.request.submit");
/// Longest request: one year (inclusive span of 366 days).
pub const MAX_SPAN_DAYS: i64 = 366;
const MAX_NOTE: usize = 500;
/// Class key (first half) of the per-employee submit lock; the second half hashes the employee id.
const SUBMIT_LOCK_CLASS: i32 = 0x1ea7_0001;
/// The warning of a request HR sent for a type with a notice, later than the notice allows (T-0178 R7).
pub const LATE_EXAM_REQUEST: &str = "LATE_EXAM_REQUEST";

/// The columns of a request `r`, with the private flag and the notice of its type version `t`.
macro_rules! request_columns {
    () => {
        "r.id, r.employee_id, r.leave_type_id, r.leave_type_code, r.start_date, r.end_date, r.days, r.pay_breakdown, \
         r.status, r.approval_request_id, r.requested_by_membership_id, r.note, r.decided_at, r.created_at, \
         r.cancelled_at, r.cancelled_by_membership_id, r.cancel_reason, r.event_date, r.counted_dates, \
         r.day_part, r.part_start_minute, r.part_end_minute, r.days_x100, \
         r.returned_on, c.id AS open_change_id, c.kind AS open_change_kind, \
         t.private AS type_private, t.min_notice_days AS type_notice_days, t.self_service AS type_self_service, \
         t.enabled AS type_enabled \
         FROM leave_requests r JOIN leave_types t ON t.tenant_id = r.tenant_id AND t.id = r.leave_type_id \
         LEFT JOIN leave_changes c ON c.tenant_id = r.tenant_id AND c.leave_request_id = r.id AND c.status = 'PENDING'"
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeaveStatus {
    /// In approval (or returned to the requester for changes).
    Pending,
    Approved,
    Rejected,
    /// Withdrawn before it was approved, or taken back by HR afterwards (then with `cancellation`).
    Cancelled,
}

impl LeaveStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            LeaveStatus::Pending => "PENDING",
            LeaveStatus::Approved => "APPROVED",
            LeaveStatus::Rejected => "REJECTED",
            LeaveStatus::Cancelled => "CANCELLED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "PENDING" => Some(LeaveStatus::Pending),
            "APPROVED" => Some(LeaveStatus::Approved),
            "REJECTED" => Some(LeaveStatus::Rejected),
            "CANCELLED" => Some(LeaveStatus::Cancelled),
            _ => None,
        }
    }
}

/// A new leave request.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LeaveRequestInput {
    /// The employee; omit for yourself (your user must be linked to an employee).
    pub employee_id: Option<Uuid>,
    pub leave_type_code: String,
    pub start_date: CivilDate,
    /// Inclusive; start to end spans at most 366 days.
    pub end_date: CivilDate,
    /// Up to 500 characters.
    pub note: Option<String>,
    /// The paper of the leave, at most 10 files, sent before as `unsent` files (T-0208). Needed when the
    /// type asks for it (`paper_after_days`). Who sees the request sees only that it is there.
    #[serde(default)]
    pub paper_file_ids: Vec<Uuid>,
    /// The date of the event the leave belongs to (death, birth or expected birth, marriage, exam; T-0178). 400
    /// `event_date` REQUIRED for a type with `event_rule` REQUIRED, OUT_OF_RANGE more than a year after the start. With it: `start_date` BEFORE_EVENT, TOO_EARLY (maternity: 4 weeks before),
    /// NOT_EVENT_DATE (Iddah), NOT_AFTER_PREVIOUS (an extension or newborn care starts the day after the leave it
    /// follows); `end_date` OUTSIDE_EVENT_WINDOW (paternity: 7 days from the birth), MANDATORY_AFTER_BIRTH (maternity
    /// covers 42 days from the birth), ABOVE_MAX_DAYS (84 maternity days, or the unpaid extension, per birth);
    /// `event_date` NO_MATERNITY, NO_PREVIOUS_LEAVE.
    #[serde(default)]
    pub event_date: Option<CivilDate>,
    /// Why the start date lies outside the request window of the type (T-0254 S1), up to 500 characters. Only read
    /// when it does: then 400 `outside_window_reason` REQUIRED for a sender who holds `leave.request.outside_window`
    /// with the employee in scope; for anyone else 400 `start_date` BEFORE_REQUEST_WINDOW / AFTER_REQUEST_WINDOW (the
    /// allowed range in the message). Written in the audit entry of the request.
    #[serde(default)]
    pub outside_window_reason: Option<String>,
    /// Half-day leave (T-0253): the first or the second half of the one day `start_date` = `end_date`; omit or null =
    /// whole days. 400 on `day_part`: NOT_ONE_DAY (the two dates differ), HALF_DAY_DISABLED (company setting
    /// `leave.half_day_enabled` off), NOT_ALLOWED_FOR_TYPE (the type's `half_day_allowed` false), NEEDS_FULL_PAY (the
    /// type is not paid in full), NO_SHIFT_THAT_DAY
    /// (a rest day, a holiday, or no published schedule), SHIFT_WITHOUT_FIXED_TIMES (an open pattern),
    /// MORE_THAN_TWO_PERIODS. The same half twice, or a half on a day of a whole-day leave: 409 `start_date` OVERLAPS.
    #[serde(default)]
    pub day_part: Option<DayPart>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveRequest {
    pub id: Uuid,
    pub employee_id: Uuid,
    /// The type version the request was counted with.
    pub leave_type_id: Uuid,
    pub leave_type_code: String,
    pub start_date: CivilDate,
    pub end_date: CivilDate,
    /// Counted days (calendar or working days per the type): the number of counted dates. A half-day request counts
    /// its one date here (1); what it takes from the balance is `days_x100`.
    pub days: i32,
    /// Hundredths of a day the request takes from a balance (T-0253): `days` x 100, or 50 for a half day. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub days_x100: i64,
    /// The half of the day and its clock times, read from the employee's shift when the request was sent (T-0253).
    /// Left out for a request of whole days.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub half_day: Option<HalfDay>,
    /// How the days are paid; one entry for types without tiers. Sick leave: per rate, the best paid first,
    /// counted again at every reading while the leave is PENDING or APPROVED, because another leave can move
    /// its place in the sick year (T-0228).
    pub pay_breakdown: Vec<PayTier>,
    pub status: LeaveStatus,
    /// The approvals request (decide / cancel / history at `/v1/approvals/requests/{id}`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub requested_by_membership_id: Option<Uuid>,
    /// The note sent with the request; null for a private type the reader may not see (T-0178).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    pub created_at: Timestamp,
    /// Only when HR took the leave back after it was approved. Left out otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancellation: Option<LeaveCancellation>,
    /// Is there a paper, and can it be opened by those who may? Left out when there is none. Its name
    /// and content: `/v1/files`, owner type `leave_request_paper`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paper: Option<LeavePaper>,
    /// The date of the event the leave belongs to; null when none, and for a private type the reader may not see
    /// (then `leave_type_code` is `private` and `leave_type_id` the nil uuid). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub event_date: Option<CivilDate>,
    /// `LATE_EXAM_REQUEST`: HR sent it later than the notice of the type (exam: 15 days before). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub warnings: Vec<String>,
    /// The dates `days` was counted from at submit, in order (T-0254 S2): for a type counted in working days the work
    /// days of the employee's own schedule (else the company weekend), without holidays. Stored with the request and
    /// never counted again, so a later roster change does not move it. Left out for requests sent before it was kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counted_dates: Option<Vec<CivilDate>>,
    /// What the reader may still send for this leave (T-0153): cancel it, return early, extend it, confirm the return.
    /// Empty when nothing. Filled by the list and by one leave; always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub follow_ups: Vec<LeaveChangeKind>,
    /// A change of this leave that waits for approval (T-0153). Left out when none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_change: Option<LeaveOpenChange>,
    /// The first day back at work, once it was confirmed (T-0153). Left out otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub returned_on: Option<CivilDate>,
    /// The employee may ask for its type version herself, and the version is enabled (T-0153): never sent.
    #[serde(skip)]
    pub(crate) type_self_service: bool,
    #[serde(skip)]
    pub(crate) type_enabled: bool,
    /// Its type version is private (T-0178 R8): read by the masking, never sent.
    #[serde(skip)]
    pub(crate) private_type: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveRequestPage {
    pub items: Vec<LeaveRequest>,
    pub page: PageInfo,
}

/// The list filter.
#[derive(Debug, Clone, Default)]
pub struct RequestFilter {
    /// One employee (scope-checked); omit for the whole company (needs company-wide `leave.read`)
    /// — without it, your own requests.
    pub employee_id: Option<Uuid>,
    pub status: Option<LeaveStatus>,
}

/// How many days a leave of a type counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DayCountResult {
    pub leave_type_code: String,
    pub day_count: DayCount,
    pub calendar_days: i64,
    pub working_days: i64,
    /// The days this type counts (calendar or working days).
    pub days: i64,
    /// Hundredths of a day a request for these dates takes from a balance (T-0253): `days` x 100, or 50 when asked
    /// with `day_part`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub days_x100: i64,
    /// With `day_part`: the half and its clock times from the employee's shift of that day. Left out otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub half_day: Option<HalfDay>,
    /// A request for these days is not taken without a paper (T-0208).
    #[serde(default)]
    pub paper_required: bool,
    /// ACCRUAL types: hundredths of a day of the balance a request for these dates is checked against (the figure of
    /// `availability`; pending requests already taken off). Left out for other types, when there is no employee (the
    /// caller is linked to none) or when the reader may not see the type (T-0252, issue 2026-12-26).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available_x100: Option<i64>,
    /// With `available_x100`: the rule that gave it (setting `leave.annual_availability`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub availability: Option<LeaveAvailability>,
}

/// ACCRUED = earned by the request's last day; FULL_YEAR = the whole leave year of the last day (T-0252 S2, S3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeaveAvailability {
    Accrued,
    FullYear,
}

/// The caller's own employee record, if his user is linked to one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyLeave {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_id: Option<Uuid>,
    /// The types you may ask for yourself today: in force, enabled, not recorded by HR only, and open to you (gender,
    /// service). Empty when your user is not linked to an employee. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub requestable_types: Vec<RequestableLeaveType>,
}

/// A leave type the employee may ask for (T-0178).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequestableLeaveType {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    pub event_rule: EventRule,
    pub day_count: DayCount,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub law_ref: Option<String>,
    /// The first day a request of this type may start, from today (T-0254 S1: the company's request window or the
    /// type's own); null = no limit. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub earliest_start_date: Option<CivilDate>,
    /// The last day a request of this type may start; null = no limit. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub latest_start_date: Option<CivilDate>,
    /// May be asked for half a day (T-0253): the company setting is on and the type allows it. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub half_day: bool,
}

// --- submit ---------------------------------------------------------------------------------------

/// Self: `leave.request.submit`; for another employee: `leave.request.submit_on_behalf` with a
/// scope covering him. The approvals permissions apply as well (the request runs there). Audited.
pub async fn submit(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &LeaveRequestInput,
) -> Result<LeaveRequest, AppError> {
    let (start, end) = (input.start_date.as_naive(), input.end_date.as_naive());
    let mut problems = Vec::new();
    if end < start {
        problems.push(field_error("end_date", "BEFORE_START_DATE"));
    } else if law::calendar_days(start, end) > MAX_SPAN_DAYS {
        problems.push(field_error("end_date", "SPAN_TOO_LONG"));
    }
    let note = input
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    if note.is_some_and(|n| n.chars().count() > MAX_NOTE) {
        problems.push(field_error("note", "TOO_LONG"));
    }
    let window_reason = input
        .outside_window_reason
        .as_deref()
        .map(str::trim)
        .filter(|reason| !reason.is_empty());
    if window_reason.is_some_and(|reason| reason.chars().count() > MAX_NOTE) {
        problems.push(field_error("outside_window_reason", "TOO_LONG"));
    }
    if !is_type_code(&input.leave_type_code) {
        problems.push(field_error("leave_type_code", "NOT_FOUND"));
    }
    if input.day_part.is_some() && start != end {
        problems.push(field_error("day_part", half_day::NOT_ONE_DAY));
    }
    if i64::try_from(input.paper_file_ids.len()).unwrap_or(i64::MAX) > files::MAX_FILES_PER_RECORD {
        problems.push(field_error("paper_file_ids", "TOO_MANY"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }

    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (employee, on_behalf) = resolve_employee(&mut tx, caller, input.employee_id).await?;
    ensure_setup(&mut tx).await?;
    lock_submits(&mut tx, employee.id).await?;

    let leave_type = version_at(&mut tx, &input.leave_type_code, start)
        .await?
        .filter(|t| t.enabled)
        .ok_or_else(|| invalid("leave_type_code", "NOT_FOUND"))?;
    // T-0248 s592-6: a private type (any version private, as the masking reads it) on behalf of an employee only
    // inside the circle of her paper (`leave.paper.open` on her). Before every rule that reads her other leaves, so
    // the answer never tells whether one exists (NO_PREVIOUS_LEAVE): one 403 for every private type.
    if on_behalf {
        let mut view = PrivateLeave::load(&mut tx).await?;
        if (leave_type.private || view.is_private(&leave_type.code))
            && !view.sees(&mut tx, caller, employee.id).await?
        {
            return Err(access::AccessDenied.into());
        }
    }
    // R11 (T-0248): who may ask for a company type, for herself and on her behalf alike.
    if let Some(audience) = &leave_type.audience {
        // On her behalf, NOT_ELIGIBLE would tell the sender whether she is in a group built on a personal field:
        // he must be allowed to see who those groups admit first, one 403 for member and non-member alike (s631-1).
        if on_behalf {
            crate::audience::require_reader(leave, &mut tx, caller, audience).await?;
        }
        if !crate::audience::admits(leave, &mut tx, audience, employee.id, leave.today()).await? {
            return Err(invalid("leave_type_code", "NOT_ELIGIBLE"));
        }
    }
    check_employment(&employee, &leave_type, start, end)?;
    crate::cancel::refuse_settled(leave, &mut tx, &employee, &leave_type, start, false).await?;
    if !on_behalf
        && !leave_type.self_service
        && !holds_on(&mut tx, caller, REQUEST_SUBMIT_ON_BEHALF, employee.id).await?
    {
        return Err(invalid("leave_type_code", "HR_ONLY"));
    }
    if !on_behalf && starts_too_soon(&leave_type, leave.today(), start) {
        return Err(invalid("start_date", "NOTICE_TOO_SHORT"));
    }
    let outside_window_reason = check_window(
        &mut tx,
        caller,
        &leave_type,
        employee.id,
        leave.today(),
        start,
        window_reason,
    )
    .await?;
    let event_date = input.event_date.map(|day| day.as_naive());
    events::check_dates(
        &leave_type.code,
        leave_type.event_rule,
        leave_type.event_window_days,
        event_date,
        start,
        end,
    )
    .map_err(|(field, code)| invalid(field, code))?;
    let counter = DayCounter::new(&mut tx, Some(&employee)).await?;
    let counted = counter
        .count(&mut tx, leave_type.day_count, start, end)
        .await?;
    // T-0253: before NO_LEAVE_DAYS, so a half on a rest day or a holiday gets the reason that names the shift.
    let half = match input.day_part {
        Some(part) => {
            Some(half_of(&mut tx, &leave_type, &counter, &counted, start, end, part).await?)
        }
        None => None,
    };
    let days = counted.days;
    if days == 0 {
        return Err(invalid("end_date", "NO_LEAVE_DAYS"));
    }
    // What the request takes from a balance and from a yearly limit, in hundredths of a day.
    let amount_x100 = if half.is_some() {
        HALF_DAY_X100
    } else {
        days * 100
    };
    if leave_type
        .min_days
        .is_some_and(|min| amount_x100 < i64::from(min) * 100)
    {
        return Err(invalid("end_date", "BELOW_MIN_DAYS"));
    }
    if leave_type.max_days.is_some_and(|max| days > i64::from(max)) {
        return Err(invalid("end_date", "ABOVE_MAX_DAYS"));
    }
    if let Some(limit) = leave_type.max_days_per_year {
        check_yearly_limit(
            &mut tx,
            &counter,
            employee.id,
            &leave_type,
            &counted.dates,
            amount_x100,
            limit,
        )
        .await?;
    }
    if let Some(event) = event_date {
        events::check_related(
            &mut tx,
            employee.id,
            &leave_type.code,
            event,
            start,
            end,
            days,
            None,
        )
        .await?;
    }
    if leave_type.once_per_employment
        && taken_before(&mut tx, employee.id, &leave_type.code).await?
    {
        return Err(invalid("leave_type_code", "ALREADY_TAKEN"));
    }
    if overlaps(&mut tx, employee.id, start, end, input.day_part, None).await? {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "The employee already has leave in these dates.".to_owned(),
            details: vec![field_error("start_date", "OVERLAPS")],
        });
    }
    let pay_breakdown = pay_of(
        &mut tx,
        &employee,
        &leave_type,
        start,
        end,
        days,
        amount_x100,
    )
    .await?;
    // Last, so that nobody photographs a paper for a request that could not be sent anyway.
    if input.paper_file_ids.is_empty() && paper::is_required(leave_type.paper_after_days, days) {
        return Err(invalid("paper_file_ids", "REQUIRED"));
    }
    let days = i32::try_from(days).map_err(|_| AppError::internal())?;

    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, requested_by_membership_id, note, event_date, counted_dates, day_part, \
         part_start_minute, part_end_minute) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(leave_type.id)
    .bind(&leave_type.code)
    .bind(start)
    .bind(end)
    .bind(days)
    .bind(serde_json::to_value(&pay_breakdown).map_err(|_| AppError::internal())?)
    .bind(caller.principal.membership_id)
    .bind(note)
    .bind(event_date)
    .bind(counted.dates.as_slice())
    .bind(input.day_part.map(DayPart::db_value))
    .bind(half.map(|window| window.start_minute))
    .bind(half.map(|window| window.end_minute))
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert leave request"))?;
    // The approvers of a private type see "Leave" (R8): the code never enters the request's facts.
    let mut facts = json!({ "leave_type_code": shown_code(&leave_type), "days": days });
    if let (Some(part), Some(map)) = (input.day_part, facts.as_object_mut()) {
        map.insert("day_part".to_owned(), json!(part.db_value()));
    }
    paper::take(&mut tx, caller, meta, id, &input.paper_file_ids).await?;
    let approval = approvals::requests::submit_in(
        &leave.approvals,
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
        "UPDATE leave_requests SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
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
            action: REQUEST_SUBMITTED,
            entity_type: "leave_request",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "employee_id": employee.id, "leave_type_code": leave_type.code,
                "start_date": input.start_date, "end_date": input.end_date, "days": days,
                "approval_request_id": approval.id, "event_date": input.event_date,
                "outside_window_reason": outside_window_reason,
                "day_part": input.day_part, "days_x100": amount_x100,
            })),
        },
    )
    .await?;
    let mut created = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    // B13 (T-0247): one who asks on behalf of an employee may be outside her circle.
    hide_private(&mut tx, caller, std::slice::from_mut(&mut created)).await?;
    tx.commit().await?;
    Ok(created)
}

/// One sender at a time for the leave of an employee, until the transaction ends.
pub(crate) async fn lock_submits(tx: &mut TenantTx, employee_id: Uuid) -> Result<(), AppError> {
    sqlx::query("SELECT pg_advisory_xact_lock($1, hashtext($2::text))")
        .bind(SUBMIT_LOCK_CLASS)
        .bind(employee_id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock employee leave"))?;
    Ok(())
}

/// T-0253: the clock window of a half-day request of `leave_type` on the one day `start` = `end`, or the 400 on
/// `day_part` that says why there is none: the company has not switched half days on, the type does not allow them,
/// or the employee's day cannot be cut (no shift, a holiday, an open pattern, three periods).
async fn half_of(
    tx: &mut TenantTx,
    leave_type: &LeaveType,
    counter: &DayCounter,
    counted: &CountedDays,
    start: NaiveDate,
    end: NaiveDate,
    part: DayPart,
) -> Result<HalfWindow, AppError> {
    let refuse = |code: &str| invalid("day_part", code);
    if start != end {
        return Err(refuse(half_day::NOT_ONE_DAY));
    }
    if !tenancy::settings::leave_half_day_enabled(tx).await? {
        return Err(refuse(half_day::HALF_DAY_DISABLED));
    }
    // The type's own switch, and the rules behind it again: they must not rest on the saving of a type version alone.
    if let Some(code) = half_day::type_refusal(half_day::TypeFacts {
        allowed: leave_type.half_day_allowed,
        tiered: leave_type.balance_rule == BalanceRule::SickTiers || leave_type.pay_tiers.is_some(),
        event: leave_type.event_rule != EventRule::None,
        paid_in_full: leave_type.pay_bp == law::FULL_PAY_BP,
    }) {
        return Err(refuse(code));
    }
    // No work day of his: a rest day, a public holiday that applies to him, or a date outside his schedule.
    if counted.working == 0 {
        return Err(refuse(half_day::NO_SHIFT_THAT_DAY));
    }
    counter
        .half_window(start, part)
        .map_err(|none| refuse(none.code()))
}

/// The employee the request is for, with the permission checked, and whether it is for another employee.
async fn resolve_employee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Option<Uuid>,
) -> Result<(EmployeeFacts, bool), AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    match employee_id {
        Some(id) if Some(id) != own => {
            let facts = require_on_employee(tx, caller, REQUEST_SUBMIT_ON_BEHALF, id).await?;
            Ok((facts, true))
        }
        _ => {
            caller.grants(tx, REQUEST_SUBMIT).await?;
            let own = own.ok_or_else(|| invalid("employee_id", "NOT_LINKED"))?;
            let facts = people::directory::employee_facts(tx, own)
                .await?
                .ok_or_else(AppError::internal)?;
            Ok((facts, false))
        }
    }
}

/// T-0254 S1: `Ok(None)` when `start` lies inside the type's request window; `Ok(Some(reason))` when it does not and the
/// caller holds `leave.request.outside_window` with the employee in scope and gave a reason; otherwise 400.
async fn check_window(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    leave_type: &LeaveType,
    employee_id: Uuid,
    today: NaiveDate,
    start: NaiveDate,
    reason: Option<&str>,
) -> Result<Option<String>, AppError> {
    let company = tenancy::settings::leave_request_window(tx).await?;
    let window = window::of(company, leave_type, today);
    let Some(miss) = window.miss(start) else {
        return Ok(None);
    };
    if !holds_on(tx, caller, REQUEST_OUTSIDE_WINDOW, employee_id).await? {
        return Err(window.refusal(miss));
    }
    match reason {
        Some(reason) => Ok(Some(reason.to_owned())),
        None => Err(invalid("outside_window_reason", "REQUIRED")),
    }
}

/// R7: a request the employee sends herself starts at least `min_notice_days` after today.
fn starts_too_soon(leave_type: &LeaveType, today: NaiveDate, start: NaiveDate) -> bool {
    leave_type.min_notice_days > 0
        && (start - today).num_days() < i64::from(leave_type.min_notice_days)
}

/// The code the approvers and the other readers outside the circle of the paper see.
fn shown_code(leave_type: &LeaveType) -> &str {
    if leave_type.private {
        codes::PRIVATE
    } else {
        &leave_type.code
    }
}

/// May the employee ask for this type herself on `today` (the list of `GET /v1/leave/me`)?
fn requestable(employee: &EmployeeFacts, leave_type: &LeaveType, today: NaiveDate) -> bool {
    leave_type.enabled
        && leave_type.self_service
        && leave_type.effective_from.as_naive() <= today
        && check_employment(employee, leave_type, today, today).is_ok()
}

fn check_employment(
    employee: &EmployeeFacts,
    leave_type: &LeaveType,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<(), AppError> {
    if !employee.active {
        return Err(invalid("employee_id", "INACTIVE"));
    }
    if start < employee.hire_date {
        return Err(invalid("start_date", "BEFORE_HIRE_DATE"));
    }
    if employee.end_date.is_some_and(|last| end > last) {
        return Err(invalid("end_date", "AFTER_EMPLOYMENT_END"));
    }
    if leave_type
        .gender
        .as_deref()
        .is_some_and(|gender| gender != employee.gender)
    {
        return Err(invalid("leave_type_code", "NOT_ELIGIBLE"));
    }
    if (start - employee.hire_date).num_days() < i64::from(leave_type.min_service_days) {
        return Err(invalid("leave_type_code", "SERVICE_TOO_SHORT"));
    }
    Ok(())
}

/// R10 (T-0248): at most `limit` counted days of the type per calendar year, the employee's PENDING and APPROVED
/// requests of the code with this one (`wanted`: its counted dates, `wanted_x100`: what it takes, 50 for a half day,
/// T-0253). A request that crosses 31 December counts the days of each year in that year: its stored counted dates
/// (T-0254 S2); an older one without them is counted again with the day count of the version the new request reads.
/// 400 `end_date` ABOVE_YEARLY_LIMIT; the message tells the days left in that year (no personal data).
pub(crate) async fn check_yearly_limit(
    tx: &mut TenantTx,
    counter: &DayCounter,
    employee_id: Uuid,
    leave_type: &LeaveType,
    wanted: &[NaiveDate],
    wanted_x100: i64,
    limit: i32,
) -> Result<(), AppError> {
    let (Some(start), Some(end)) = (wanted.first(), wanted.last()) else {
        return Ok(());
    };
    let limit_x100 = i64::from(limit) * 100;
    for year in start.year()..=end.year() {
        let first = NaiveDate::from_ymd_opt(year, 1, 1).ok_or_else(AppError::internal)?;
        let last = NaiveDate::from_ymd_opt(year, 12, 31).ok_or_else(AppError::internal)?;
        let in_year_x100 = |dates: &[NaiveDate]| {
            i64::try_from(dates.iter().filter(|day| day.year() == year).count())
                .unwrap_or(i64::MAX / 100)
                * 100
        };
        let rows: Vec<(NaiveDate, NaiveDate, i32, Option<Vec<NaiveDate>>)> = sqlx::query_as(
            "SELECT start_date, end_date, days_x100, counted_dates FROM leave_requests \
             WHERE tenant_id = $1 AND employee_id = $2 AND leave_type_code = $3 \
               AND status IN ('PENDING', 'APPROVED') AND start_date <= $5 AND end_date >= $4",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee_id)
        .bind(&leave_type.code)
        .bind(first)
        .bind(last)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read the leaves of one year"))?;
        let mut held_x100 = 0_i64;
        for (from, to, days_x100, counted_dates) in rows {
            // A request inside the year counts what it takes (a half day is one date, so always here).
            held_x100 += if from >= first && to <= last {
                i64::from(days_x100)
            } else if let Some(dates) = counted_dates {
                in_year_x100(&dates)
            } else {
                counter
                    .count(tx, leave_type.day_count, from.max(first), to.min(last))
                    .await?
                    .days
                    * 100
            };
        }
        // Only a request of one date can be a half day; it lies in one year.
        let wanted_in_year = if start == end {
            wanted_x100
        } else {
            in_year_x100(wanted)
        };
        if held_x100 + wanted_in_year > limit_x100 {
            let left = law::days_text((limit_x100 - held_x100).max(0));
            return Err(AppError {
                code: ErrorCode::ValidationFailed,
                message: format!(
                    "The yearly limit of this leave type leaves {left} days in {year}."
                ),
                details: vec![field_error("end_date", "ABOVE_YEARLY_LIMIT")],
            });
        }
    }
    Ok(())
}

async fn taken_before(tx: &mut TenantTx, employee_id: Uuid, code: &str) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM leave_requests WHERE tenant_id = $1 AND employee_id = $2 \
         AND leave_type_code = $3 AND status IN ('PENDING', 'APPROVED'))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(code)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check leave taken"))
}

/// Does the employee hold a PENDING / APPROVED leave in these dates? A half day (`part`, T-0253) shares its date only
/// with the other half: it overlaps a whole-day leave and the same half, and a whole-day request overlaps every half.
/// The new days of an extension that waits count too, except those of `except_change` itself (T-0153).
pub(crate) async fn overlaps(
    tx: &mut TenantTx,
    employee_id: Uuid,
    start: NaiveDate,
    end: NaiveDate,
    part: Option<DayPart>,
    except_change: Option<Uuid>,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM leave_requests WHERE tenant_id = $1 AND employee_id = $2 \
         AND status IN ('PENDING', 'APPROVED') AND start_date <= $4 AND end_date >= $3 \
         AND ($5::text IS NULL OR day_part IS NULL OR day_part = $5)) \
         OR EXISTS (SELECT 1 FROM leave_changes c \
         JOIN leave_requests r ON r.tenant_id = c.tenant_id AND r.id = c.leave_request_id \
         WHERE c.tenant_id = $1 AND c.employee_id = $2 AND c.status = 'PENDING' AND c.kind = 'EXTEND' \
         AND r.status = 'APPROVED' AND c.id IS DISTINCT FROM $6 AND c.end_date_before < $4 AND c.end_date_after >= $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(start)
    .bind(end)
    .bind(part.map(DayPart::db_value))
    .bind(except_change)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check leave overlap"))
}

/// The balance a request of an ACCRUAL type from `start` to `end` is checked against, and the rule that gave it: earned
/// up to the last day (`ACCRUED`) or up to the end of the leave year of the last day (`FULL_YEAR`; the employee's leave
/// year, T-0252 S3); the year ends only up to the start, as a request counts in the leave year it starts in (q662-1).
pub(crate) async fn request_balance(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    leave_type: &LeaveType,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<(LeaveBalance, LeaveAvailability), AppError> {
    let (accrue_to, availability) = match tenancy::current_settings(tx).await?.annual_availability {
        AnnualAvailability::Accrued => (end, LeaveAvailability::Accrued),
        AnnualAvailability::FullYear => {
            let year = crate::years::policy_of(tx, &[employee.id])
                .await?
                .year_of(employee.id);
            (
                year.next_start(employee.hire_date, end),
                LeaveAvailability::FullYear,
            )
        }
    };
    let balance = balance_projected(tx, employee, leave_type, start, accrue_to).await?;
    Ok((balance, availability))
}

/// The balance check and the pay breakdown. `amount_x100` = what the request takes from the balance (T-0253); the
/// breakdown stays in counted dates (`days`: a half day is one date of a type paid in full).
async fn pay_of(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    leave_type: &LeaveType,
    start: NaiveDate,
    end: NaiveDate,
    days: i64,
    amount_x100: i64,
) -> Result<Vec<PayTier>, AppError> {
    let insufficient = || invalid("leave_type_code", "INSUFFICIENT_BALANCE");
    match leave_type.balance_rule {
        BalanceRule::Accrual => {
            let (balance, _) = request_balance(tx, employee, leave_type, start, end).await?;
            if balance.available_x100 < amount_x100 {
                return Err(insufficient());
            }
            Ok(vec![PayTier {
                days: i32::try_from(days).map_err(|_| AppError::internal())?,
                pay_bp: leave_type.pay_bp,
            }])
        }
        BalanceRule::SickTiers => {
            let (tiers, covered) = tiers_of(tx, employee.id, leave_type, start, end, None).await?;
            if !covered {
                return Err(insufficient());
            }
            Ok(tiers)
        }
        BalanceRule::None => Ok(vec![PayTier {
            days: i32::try_from(days).map_err(|_| AppError::internal())?,
            pay_bp: leave_type.pay_bp,
        }]),
    }
}

/// The pay tiers of a leave of `leave_type` from `start` to `end` beside the employee's other leaves (without `except`,
/// the leave that is changed, T-0153), and whether the days of its sick year cover it.
pub(crate) async fn tiers_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
    leave_type: &LeaveType,
    start: NaiveDate,
    end: NaiveDate,
    except: Option<Uuid>,
) -> Result<(Vec<PayTier>, bool), AppError> {
    let own_tiers = leave_type.pay_tiers.clone().unwrap_or_default();
    let total = law::tiers_total(&own_tiers);
    let stored = tiers::stored(tx, &[employee_id]).await?;
    let mut leaves: Vec<TieredLeave> = stored
        .into_iter()
        .filter(|one| {
            one.code == leave_type.code
                && one.status != LeaveStatus::Cancelled
                && Some(one.id) != except
        })
        .map(|one| one.leave)
        .collect();
    let this = leaves.len();
    leaves.push(TieredLeave {
        start,
        end,
        day_count: leave_type.day_count,
        tiers: own_tiers,
    });
    let first = leaves.iter().map(|one| one.start).min().unwrap_or(start);
    let last = leaves.iter().map(|one| one.end).max().unwrap_or(end);
    let off = DaysOff::read(tx, first, last).await?;
    let mut own_days = off.tier_days(&leaves);
    own_days.retain(|day| day.leave == this);
    let covered = own_days.iter().all(|day| day.place < total);
    Ok((off.per_rate(&leaves, &own_days), covered))
}

// --- read -----------------------------------------------------------------------------------------

/// Needs `leave.read` covering the employee. 404 for an unknown id. The id of an earlier version of a leave whose dates
/// changed (T-0153) gives the leave itself.
pub async fn get(leave: &Leave, caller: &Caller<'_>, id: Uuid) -> Result<LeaveRequest, AppError> {
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LEAVE_READ).await?;
    let id = changes::standing(&mut tx, id).await?;
    let mut request = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, LEAVE_READ, request.employee_id).await?;
    hide_private(&mut tx, caller, std::slice::from_mut(&mut request)).await?;
    let own = std::slice::from_mut(&mut request);
    changes::fill_follow_ups(&mut tx, caller, leave.today(), own).await?;
    tx.commit().await?;
    Ok(request)
}

/// R8: a request of a private type shows as code `private`, without its type version, its event date and its note, to
/// every reader outside the employee herself and the holders of `leave.paper.open` with her in scope (the circle of the
/// paper, [`crate::paper`]). A type is private when any version of it is ([`crate::privacy`], T-0247).
pub(crate) async fn hide_private(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    requests: &mut [LeaveRequest],
) -> Result<(), AppError> {
    if requests.is_empty() {
        return Ok(());
    }
    let mut view = PrivateLeave::load(tx).await?;
    for request in requests.iter_mut() {
        let private = request.private_type || view.is_private(&request.leave_type_code);
        if private && !view.sees(tx, caller, request.employee_id).await? {
            request.leave_type_code = codes::PRIVATE.to_owned();
            request.leave_type_id = Uuid::nil();
            request.event_date = None;
            request.note = None;
        }
    }
    Ok(())
}

/// Needs `leave.read`: on the employee when filtered; company-wide grant for the whole company;
/// otherwise the caller's own requests. Newest start date first.
pub async fn list(
    leave: &Leave,
    caller: &Caller<'_>,
    filter: &RequestFilter,
    page: &PageRequest,
) -> Result<LeaveRequestPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, LEAVE_READ).await?;
    let employee = match filter.employee_id {
        Some(id) => Some(
            require_on_employee(&mut tx, caller, LEAVE_READ, id)
                .await?
                .id,
        ),
        None if grants.has_all() => None,
        None => {
            match people::directory::employee_of_membership(&mut tx, caller.principal.membership_id)
                .await?
            {
                Some(own) => Some(own),
                None => {
                    tx.commit().await?;
                    return Ok(LeaveRequestPage {
                        items: Vec::new(),
                        page: PageInfo::last(),
                    });
                }
            }
        }
    };
    let (after_date, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        "SELECT ",
        request_columns!(),
        " WHERE r.tenant_id = $1 AND r.history_of_leave_id IS NULL \
           AND ($2::uuid IS NULL OR r.employee_id = $2) AND ($3::text IS NULL OR r.status = $3) \
           AND ($4::date IS NULL OR (r.start_date, r.id) < ($4, $5)) \
         ORDER BY r.start_date DESC, r.id DESC LIMIT $6"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(filter.status.map(LeaveStatus::db_value))
    .bind(after_date)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list leave requests"))?;
    let mut items = rows
        .iter()
        .map(to_request)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read leave request"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => PageInfo::more(format!("{}_{}", last.start_date, last.id.simple()))
                .map_err(|_| AppError::internal())?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    let ids: Vec<Uuid> = items.iter().map(|request| request.id).collect();
    let papers = paper::of_requests(&mut tx, &ids).await?;
    for request in &mut items {
        request.paper = papers.get(&request.id).copied();
    }
    show_tiers(&mut tx, &mut items).await?;
    hide_private(&mut tx, caller, &mut items).await?;
    changes::fill_follow_ups(&mut tx, caller, leave.today(), &mut items).await?;
    tx.commit().await?;
    Ok(LeaveRequestPage { items, page })
}

/// The PENDING and APPROVED requests that touch `from..=to` (first and last day included), earliest start first: of
/// `employees`, or of the whole company (`None`). At most `limit`, after the request `after` (start date, id). Without
/// paper and today's tiers, and NOT masked: the caller applies [`hide_private`] (T-0254 S5, [`crate::team_calendar`]).
pub(crate) async fn touching(
    tx: &mut TenantTx,
    employees: Option<&[Uuid]>,
    from: NaiveDate,
    to: NaiveDate,
    after: Option<(NaiveDate, Uuid)>,
    limit: i64,
) -> Result<Vec<LeaveRequest>, AppError> {
    let (after_date, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        "SELECT ",
        request_columns!(),
        " WHERE r.tenant_id = $1 AND r.status IN ('PENDING', 'APPROVED') \
           AND r.start_date BETWEEN $8 AND $3 AND r.end_date >= $2 \
           AND ($4::uuid[] IS NULL OR r.employee_id = ANY($4)) \
           AND ($5::date IS NULL OR (r.start_date, r.id) > ($5, $6)) \
         ORDER BY r.start_date, r.id LIMIT $7"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(to)
    .bind(employees)
    .bind(after_date)
    .bind(after_id)
    .bind(limit)
    .bind(earliest_start(from))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list the leave requests of a date range"))?;
    rows.iter()
        .map(to_request)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read leave request"))
}

/// The earliest start date of a request that can still hold `day`: a request spans at most [`MAX_SPAN_DAYS`] days
/// (also a CHECK of the table), so a read of a date range never walks the whole history.
pub(crate) fn earliest_start(day: NaiveDate) -> NaiveDate {
    day.checked_sub_signed(chrono::Duration::days(MAX_SPAN_DAYS - 1))
        .unwrap_or(NaiveDate::MIN)
}

pub(crate) fn decode_cursor(cursor: &str) -> Result<(NaiveDate, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (date, id) = cursor.split_once('_').ok_or_else(bad)?;
    let date: CivilDate = date.parse().map_err(|_| bad())?;
    Ok((date.as_naive(), Uuid::try_parse(id).map_err(|_| bad())?))
}

/// [`day_count_for`] for the caller's own employee.
pub async fn day_count(
    leave: &Leave,
    caller: &Caller<'_>,
    leave_type_code: &str,
    start: CivilDate,
    end: CivilDate,
    event_date: Option<CivilDate>,
) -> Result<DayCountResult, AppError> {
    day_count_for(leave, caller, leave_type_code, start, end, event_date, None).await
}

/// Needs `leave.read` (any scope). The days a leave of the type counts between two dates. With `event_date`, the rules
/// of the event date of a request alone are checked too ([`events::check_dates`]), with the same errors as a submit.
/// For an ACCRUAL type, also the balance a request for these dates is checked against ([`request_balance`]): of
/// `employee_id` (`leave.read` on him, as his balances) or, without it, of the caller's own employee. Working days are
/// that employee's own work days (T-0254 S2); without an employee, the company weekend.
pub async fn day_count_for(
    leave: &Leave,
    caller: &Caller<'_>,
    leave_type_code: &str,
    start: CivilDate,
    end: CivilDate,
    event_date: Option<CivilDate>,
    employee_id: Option<Uuid>,
) -> Result<DayCountResult, AppError> {
    day_count_of(
        leave,
        caller,
        leave_type_code,
        start,
        end,
        event_date,
        employee_id,
        None,
    )
    .await
}

/// [`day_count_for`], for whole days (`day_part` None) or for a half-day request of the one day (T-0253): then
/// `days_x100` is 50 and `half_day` carries the half's clock times from that employee's shift, or the answer is the
/// 400 on `day_part` a submit would give.
#[allow(clippy::too_many_arguments)]
pub async fn day_count_of(
    leave: &Leave,
    caller: &Caller<'_>,
    leave_type_code: &str,
    start: CivilDate,
    end: CivilDate,
    event_date: Option<CivilDate>,
    employee_id: Option<Uuid>,
    day_part: Option<DayPart>,
) -> Result<DayCountResult, AppError> {
    let (start, end) = (start.as_naive(), end.as_naive());
    if end < start {
        return Err(invalid("end_date", "BEFORE_START_DATE"));
    }
    if day_part.is_some() && start != end {
        return Err(invalid("day_part", half_day::NOT_ONE_DAY));
    }
    if law::calendar_days(start, end) > MAX_SPAN_DAYS {
        return Err(invalid("end_date", "SPAN_TOO_LONG"));
    }
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LEAVE_READ).await?;
    ensure_setup(&mut tx).await?;
    let leave_type = if is_type_code(leave_type_code) {
        version_at(&mut tx, leave_type_code, start).await?
    } else {
        None
    }
    .ok_or_else(|| invalid("leave_type_code", "NOT_FOUND"))?;
    if let Some(event) = event_date {
        events::check_dates(
            &leave_type.code,
            leave_type.event_rule,
            leave_type.event_window_days,
            Some(event.as_naive()),
            start,
            end,
        )
        .map_err(|(field, code)| invalid(field, code))?;
    }
    let employee = match employee_id {
        Some(id) => Some(require_on_employee(&mut tx, caller, LEAVE_READ, id).await?),
        None => {
            match people::directory::employee_of_membership(&mut tx, caller.principal.membership_id)
                .await?
            {
                Some(own) => people::directory::employee_facts(&mut tx, own).await?,
                None => None,
            }
        }
    };
    // T-0254 S2: the employee's own schedule; without an employee, the company weekend.
    let counter = DayCounter::new(&mut tx, employee.as_ref()).await?;
    let counted = counter
        .count(&mut tx, leave_type.day_count, start, end)
        .await?;
    let half = match day_part {
        Some(part) => {
            let window =
                half_of(&mut tx, &leave_type, &counter, &counted, start, end, part).await?;
            Some(HalfDay::of(part, window))
        }
        None => None,
    };
    let mut balance = None;
    if let Some(employee) = employee
        && leave_type.balance_rule == BalanceRule::Accrual
    {
        let mut view = PrivateLeave::load(&mut tx).await?;
        if view
            .shows(&mut tx, caller, employee.id, &leave_type.code)
            .await?
        {
            let (figures, availability) =
                request_balance(&mut tx, &employee, &leave_type, start, end).await?;
            balance = Some((figures.available_x100, availability));
        }
    }
    tx.commit().await?;
    Ok(DayCountResult {
        leave_type_code: leave_type.code,
        day_count: leave_type.day_count,
        calendar_days: counted.calendar,
        working_days: counted.working,
        days: counted.days,
        days_x100: if half.is_some() {
            HALF_DAY_X100
        } else {
            counted.days * 100
        },
        half_day: half,
        paper_required: paper::is_required(leave_type.paper_after_days, counted.days),
        available_x100: balance.map(|(available, _)| available),
        availability: balance.map(|(_, availability)| availability),
    })
}

/// Needs `leave.read` (any scope).
pub async fn me(leave: &Leave, caller: &Caller<'_>) -> Result<MyLeave, AppError> {
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LEAVE_READ).await?;
    let employee_id =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id).await?;
    let mut requestable_types = Vec::new();
    let employee = match employee_id {
        Some(id) => people::directory::employee_facts(&mut tx, id).await?,
        None => None,
    };
    if let Some(employee) = employee {
        ensure_setup(&mut tx).await?;
        let today = leave.today();
        let company_window = tenancy::settings::leave_request_window(&mut tx).await?;
        let half_days = tenancy::settings::leave_half_day_enabled(&mut tx).await?;
        for one in current_versions(&mut tx, today).await? {
            if !requestable(&employee, &one, today) {
                continue;
            }
            if let Some(audience) = &one.audience
                && !crate::audience::admits(leave, &mut tx, audience, employee.id, today).await?
            {
                continue;
            }
            let window = window::of(company_window, &one, today);
            requestable_types.push(RequestableLeaveType {
                earliest_start_date: window.earliest.map(CivilDate::from_naive),
                latest_start_date: window.latest.map(CivilDate::from_naive),
                half_day: half_days && one.half_day_allowed,
                code: one.code,
                name_ar: one.name_ar,
                name_en: one.name_en,
                event_rule: one.event_rule,
                day_count: one.day_count,
                law_ref: one.law_ref,
            });
        }
    }
    tx.commit().await?;
    Ok(MyLeave {
        employee_id,
        requestable_types,
    })
}

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<LeaveRequest>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        request_columns!(),
        " WHERE r.tenant_id = $1 AND r.id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find leave request"))?;
    let mut request = row
        .as_ref()
        .map(to_request)
        .transpose()
        .map_err(query_failed("read leave request"))?;
    if let Some(request) = &mut request {
        request.paper = paper::of_requests(tx, &[id]).await?.remove(&id);
        show_tiers(tx, std::slice::from_mut(request)).await?;
    }
    Ok(request)
}

/// The pay of PENDING and APPROVED sick leaves as it stands today (T-0228): an approved one counts as payroll
/// counts it, beside the other approved ones; a waiting one also beside those that wait.
async fn show_tiers(tx: &mut TenantTx, requests: &mut [LeaveRequest]) -> Result<(), AppError> {
    let counts = |request: &LeaveRequest| {
        matches!(request.status, LeaveStatus::Pending | LeaveStatus::Approved)
    };
    let mut people: Vec<Uuid> = requests
        .iter()
        .filter(|request| counts(request))
        .map(|request| request.employee_id)
        .collect();
    people.sort_unstable();
    people.dedup();
    if people.is_empty() {
        return Ok(());
    }
    let stored = tiers::stored(tx, &people).await?;
    let off = DaysOff::of(tx, &stored).await?;
    for request in requests.iter_mut().filter(|request| counts(request)) {
        if !stored.iter().any(|one| one.id == request.id) {
            continue;
        }
        let beside: Vec<_> = stored
            .iter()
            .filter(|one| {
                one.employee_id == request.employee_id
                    && one.code == request.leave_type_code
                    && (one.status == LeaveStatus::Approved
                        || (one.status == LeaveStatus::Pending
                            && request.status == LeaveStatus::Pending))
            })
            .collect();
        let leaves: Vec<TieredLeave> = beside.iter().map(|one| one.leave.clone()).collect();
        let this = beside.iter().position(|one| one.id == request.id);
        let own_days: Vec<TierDay> = off
            .tier_days(&leaves)
            .into_iter()
            .filter(|day| Some(day.leave) == this)
            .collect();
        let tiers = off.per_rate(&leaves, &own_days);
        if !tiers.is_empty() {
            request.pay_breakdown = tiers;
        }
    }
    Ok(())
}

/// Without its paper and today's tiers: [`load`] and [`list`] fill them.
fn to_request(row: &sqlx::postgres::PgRow) -> Result<LeaveRequest, sqlx::Error> {
    let decode = |what: &str| sqlx::Error::Decode(format!("unknown {what}").into());
    let status: String = row.try_get("status")?;
    let breakdown: serde_json::Value = row.try_get("pay_breakdown")?;
    let start: NaiveDate = row.try_get("start_date")?;
    let end: NaiveDate = row.try_get("end_date")?;
    let decided_at: Option<DateTime<Utc>> = row.try_get("decided_at")?;
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    let cancelled_at: Option<DateTime<Utc>> = row.try_get("cancelled_at")?;
    let event_date: Option<NaiveDate> = row.try_get("event_date")?;
    let counted_dates: Option<Vec<NaiveDate>> = row.try_get("counted_dates")?;
    let day_part: Option<String> = row.try_get("day_part")?;
    let part_start: Option<i32> = row.try_get("part_start_minute")?;
    let part_end: Option<i32> = row.try_get("part_end_minute")?;
    let half_day = match (day_part, part_start, part_end) {
        (Some(part), Some(start_minute), Some(end_minute)) => Some(HalfDay::of(
            DayPart::from_db(&part).ok_or_else(|| decode("day part"))?,
            HalfWindow {
                start_minute,
                end_minute,
            },
        )),
        _ => None,
    };
    let notice_days: i32 = row.try_get("type_notice_days")?;
    let returned_on: Option<NaiveDate> = row.try_get("returned_on")?;
    let open_change: Option<(Uuid, String)> = row
        .try_get::<Option<Uuid>, _>("open_change_id")?
        .zip(row.try_get("open_change_kind")?);
    let sent_on = approvals::saudi_date(created_at);
    let late = notice_days > 0 && (start - sent_on).num_days() < i64::from(notice_days);
    let cancellation = match cancelled_at {
        Some(at) => Some(LeaveCancellation {
            cancelled_at: Timestamp::from_datetime(at),
            cancelled_by_membership_id: row.try_get("cancelled_by_membership_id")?,
            reason: row.try_get("cancel_reason")?,
        }),
        None => None,
    };
    Ok(LeaveRequest {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        leave_type_id: row.try_get("leave_type_id")?,
        leave_type_code: row.try_get("leave_type_code")?,
        start_date: CivilDate::from_naive(start),
        end_date: CivilDate::from_naive(end),
        days: row.try_get("days")?,
        days_x100: i64::from(row.try_get::<i32, _>("days_x100")?),
        half_day,
        pay_breakdown: serde_json::from_value(breakdown).map_err(|_| decode("pay breakdown"))?,
        status: LeaveStatus::from_db(&status).ok_or_else(|| decode("status"))?,
        approval_request_id: row.try_get("approval_request_id")?,
        requested_by_membership_id: row.try_get("requested_by_membership_id")?,
        note: row.try_get("note")?,
        decided_at: decided_at.map(Timestamp::from_datetime),
        created_at: Timestamp::from_datetime(created_at),
        cancellation,
        paper: None,
        event_date: event_date.map(CivilDate::from_naive),
        counted_dates: counted_dates
            .map(|dates| dates.into_iter().map(CivilDate::from_naive).collect()),
        warnings: if late {
            vec![LATE_EXAM_REQUEST.to_owned()]
        } else {
            Vec::new()
        },
        follow_ups: Vec::new(),
        open_change: open_change
            .map(|(id, kind)| {
                Ok::<_, sqlx::Error>(LeaveOpenChange {
                    id,
                    kind: LeaveChangeKind::from_db(&kind).ok_or_else(|| decode("change kind"))?,
                })
            })
            .transpose()?,
        returned_on: returned_on.map(CivilDate::from_naive),
        type_self_service: row.try_get("type_self_service")?,
        type_enabled: row.try_get("type_enabled")?,
        private_type: row.try_get("type_private")?,
    })
}
