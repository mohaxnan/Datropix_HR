//! A decided change of an approved leave (T-0153): the check at its last approval ([`ChangeGuard`]) and the job that applies
//! it ([`DECISION_JOB`]).
//!
//! Applied once: the leave and the change are held, and a change that no longer waits is left alone, so a repeated job
//! does nothing. In one transaction the leave gets its final dates (or is cancelled), an ACCRUAL balance moves by exactly
//! the days between the old and the new leave, a confirmed attendance sheet gets its differences, and it is audited.
//!
//! **The version before is kept.** When dates change, the old leave stays as a closed row (`history_of_leave_id`, migration
//! 0184): in force from its approval until now; the leave itself is in force from now on with its new dates. So everything
//! that asks what counted at an earlier time (a confirmed sheet, a locked pay run, the sick year) finds it, as it does for a
//! leave that was taken back.
//!
//! The days are counted again when the change is applied (a holiday may have been confirmed since it was sent), and the
//! change keeps the number that was applied.

use std::sync::Arc;

use attendance::PayrollLocks;
use attendance::sheet::{FactDays, SheetDifferenceCause, fact_changed};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use kernel::{AppError, ErrorCode};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::calendar::LeaveCalendar;
use crate::changes::{self, LeaveChangeKind, MODULE, Outcome};
use crate::law::BalanceRule;
use crate::requests::{LeaveRequest, LeaveStatus, load};
use crate::{Leave, cancel, conflict, invalid, query_failed, types, years};

/// The job every approvals decision event is fanned out to.
pub const DECISION_JOB: JobKind = JobKind::from_static("leave.change.decided");
/// A change was decided.
pub const DECIDED: Action = Action::new("leave.change.decide");
/// An approved leave got new dates, was cancelled, or its return was confirmed.
pub const REQUEST_CHANGED: Action = Action::new("leave.request.change");

/// 409 on `request_id`: the leave was taken back, or its dates moved, since the change was sent.
pub const LEAVE_CHANGED: &str = "LEAVE_CHANGED";
/// 409 on `request_id`: the employee has another leave in the new days.
pub const LEAVE_OVERLAPS: &str = "LEAVE_OVERLAPS";
/// Why the kept version is closed (the column needs a reason; nobody is shown it).
const KEPT_VERSION: &str = "The dates of the leave changed";

/// A change as stored.
struct Stored {
    leave_id: Uuid,
    kind: LeaveChangeKind,
    status: String,
    end_before: NaiveDate,
    end_after: Option<NaiveDate>,
    return_date: Option<NaiveDate>,
    change_x100: i32,
    reason: Option<String>,
    requested_by: Uuid,
}

type Row = (
    Uuid,
    String,
    String,
    NaiveDate,
    Option<NaiveDate>,
    Option<NaiveDate>,
    i32,
    Option<String>,
    Uuid,
);

/// The change, held when `hold`.
async fn find(tx: &mut TenantTx, id: Uuid, hold: bool) -> Result<Option<Stored>, AppError> {
    const READ: &str = "SELECT leave_request_id, kind, status, end_date_before, end_date_after, return_date, \
         days_change_x100, reason, requested_by_membership_id FROM leave_changes WHERE tenant_id = $1 AND id = $2";
    const HOLD: &str = "SELECT leave_request_id, kind, status, end_date_before, end_date_after, return_date, \
         days_change_x100, reason, requested_by_membership_id FROM leave_changes WHERE tenant_id = $1 AND id = $2 FOR UPDATE";
    let row: Option<Row> = sqlx::query_as(if hold { HOLD } else { READ })
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find leave change"))?;
    row.map(
        |(leave_id, kind, status, end_before, end_after, return_date, change_x100, reason, by)| {
            Ok(Stored {
                leave_id,
                kind: LeaveChangeKind::from_db(&kind).ok_or_else(AppError::internal)?,
                status,
                end_before,
                end_after,
                return_date,
                change_x100,
                reason,
                requested_by: by,
            })
        },
    )
    .transpose()
}

impl Stored {
    /// The dates as [`changes::outcome`] asks for them.
    fn dates(&self) -> (Option<NaiveDate>, Option<NaiveDate>) {
        let end = match self.kind {
            LeaveChangeKind::Extend => self.end_after,
            _ => None,
        };
        (self.return_date, end)
    }

    /// Is the leave still the approved one this change was sent for?
    fn fits(&self, leave: &LeaveRequest) -> bool {
        leave.status == LeaveStatus::Approved && leave.end_date.as_naive() == self.end_before
    }
}

// --- the last approval ----------------------------------------------------------------------------

/// The approvals decide guard of a change: the approval of the last step is refused while the change could not be sent
/// today (409 `request_id` with [`LEAVE_CHANGED`], [`LEAVE_OVERLAPS`] or the code of the rule of [`changes::check`]).
/// Rejecting, returning and withdrawing are never refused, so no change is stuck.
#[derive(Clone)]
pub struct ChangeGuard {
    leave: Leave,
}

/// [`ChangeGuard`], for every approvals engine that decides requests. `leave` has the pay runs.
pub fn decide_guard(leave: Leave) -> Arc<dyn approvals::DecideGuard> {
    Arc::new(ChangeGuard { leave })
}

impl approvals::DecideGuard for ChangeGuard {
    fn check<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        attempt: approvals::DecideAttempt<'a>,
    ) -> approvals::GuardFuture<'a> {
        Box::pin(async move {
            let (Some(MODULE), approvals::requests::Decision::Approve, true, Some(change_id)) = (
                attempt.module,
                attempt.decision,
                attempt.last_step,
                attempt.entity_ref,
            ) else {
                return Ok(());
            };
            still_possible(&self.leave, tx, change_id).await
        })
    }
}

/// See [`ChangeGuard`]. A change that no longer waits has nothing to check.
pub async fn still_possible(
    leave: &Leave,
    tx: &mut TenantTx,
    change_id: Uuid,
) -> Result<(), AppError> {
    let Some(change) = find(tx, change_id, false)
        .await?
        .filter(|change| change.status == LeaveStatus::Pending.db_value())
    else {
        return Ok(());
    };
    let request = load(tx, change.leave_id)
        .await?
        .ok_or_else(AppError::internal)?;
    if !change.fits(&request) {
        return Err(conflict(
            "The leave was changed or taken back since this request was sent.",
            "request_id",
            LEAVE_CHANGED,
        ));
    }
    rules_hold(leave, tx, change_id, &change, &request)
        .await
        .map_err(to_approver)
}

async fn rules_hold(
    leave: &Leave,
    tx: &mut TenantTx,
    change_id: Uuid,
    change: &Stored,
    request: &LeaveRequest,
) -> Result<(), AppError> {
    let (employee, leave_type) = facts_of(tx, request).await?;
    let outcome = changes::outcome(
        tx,
        &employee,
        request,
        &leave_type,
        change.kind,
        change.dates(),
    )
    .await?;
    let held = match change.kind {
        LeaveChangeKind::Extend => i64::from(change.change_x100),
        _ => 0,
    };
    let except = Some((change_id, held));
    changes::check(tx, &employee, request, &leave_type, &outcome, except).await?;
    changes::pay_runs_of(leave, tx, &employee, &leave_type, &outcome).await?;
    Ok(())
}

/// The refusal of a rule as the approver reads it: 409 on the request he decides. Anything else stays what it is.
fn to_approver(error: AppError) -> AppError {
    if !matches!(
        error.code,
        ErrorCode::ValidationFailed | ErrorCode::Conflict
    ) {
        return error;
    }
    match error.details.first() {
        Some(detail) => {
            let code = match detail.code.as_str() {
                "OVERLAPS" => LEAVE_OVERLAPS,
                code => code,
            };
            conflict(&error.message, "request_id", code)
        }
        None => error,
    }
}

async fn facts_of(
    tx: &mut TenantTx,
    request: &LeaveRequest,
) -> Result<(people::directory::EmployeeFacts, types::LeaveType), AppError> {
    let employee = people::directory::employee_facts(tx, request.employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let leave_type = types::version(tx, request.leave_type_id)
        .await?
        .ok_or_else(AppError::internal)?;
    Ok((employee, leave_type))
}

// --- the job --------------------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct Payload {
    event_type: String,
    event: Event,
}

#[derive(Debug, Deserialize)]
struct Event {
    request_id: Uuid,
    module: Option<String>,
    entity_ref: Option<Uuid>,
}

/// The [`DECISION_JOB`] handler (registered and subscribed in `bins/worker`).
#[derive(Clone)]
pub struct ChangeDecisionHandler {
    /// When the run of a month was locked: a change approved after that is a difference on its confirmed sheet (T-0293).
    pub payroll_locks: Arc<dyn PayrollLocks>,
}

impl JobHandler for ChangeDecisionHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move { apply(self.payroll_locks.as_ref(), job).await.map(|_| ()) })
    }
}

/// Applies one decision event. `None` = not an event of a change, or it was applied before.
pub async fn apply(
    locks: &dyn PayrollLocks,
    job: &JobContext,
) -> Result<Option<LeaveStatus>, JobFailure> {
    let payload: Payload = job.payload_as()?;
    let status = match payload.event_type.as_str() {
        "request.approved" => LeaveStatus::Approved,
        "request.rejected" => LeaveStatus::Rejected,
        "request.cancelled" => LeaveStatus::Cancelled,
        _ => return Ok(None),
    };
    let (Some(MODULE), Some(change_id)) =
        (payload.event.module.as_deref(), payload.event.entity_ref)
    else {
        return Ok(None);
    };
    let mut tx = job.begin().await?;
    let applied = apply_in(
        locks,
        &mut tx,
        payload.event.request_id,
        change_id,
        status,
    )
    .await
    .map_err(|error| {
        tracing::error!(code = ?error.code, "a decided change of a leave was not applied");
        JobFailure::retry("a decided change of a leave was not applied")
    })?;
    if let Some(status) = applied {
        tx.commit().await?;
        tracing::info!(leave_change_id = %change_id, status = status.db_value(), "leave change decided");
    }
    Ok(applied)
}

/// [`apply`] in the caller's transaction. An approved change whose leave was taken back in between is closed as CANCELLED.
pub async fn apply_in(
    locks: &dyn PayrollLocks,
    tx: &mut TenantTx,
    approval_request_id: Uuid,
    change_id: Uuid,
    decided: LeaveStatus,
) -> Result<Option<LeaveStatus>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // The leave first, as every other writer holds them.
    let leave_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT r.id FROM leave_changes c \
         JOIN leave_requests r ON r.tenant_id = c.tenant_id AND r.id = c.leave_request_id \
         WHERE c.tenant_id = $1 AND c.id = $2 AND c.approval_request_id = $3 FOR UPDATE OF r",
    )
    .bind(tenant)
    .bind(change_id)
    .bind(approval_request_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("hold the leave of a change"))?;
    let Some(leave_id) = leave_id else {
        return Ok(None);
    };
    let Some(change) = find(tx, change_id, true)
        .await?
        .filter(|change| change.status == LeaveStatus::Pending.db_value())
    else {
        return Ok(None);
    };
    let request = load(tx, leave_id).await?.ok_or_else(AppError::internal)?;
    let status = if decided == LeaveStatus::Approved && !change.fits(&request) {
        LeaveStatus::Cancelled
    } else {
        decided
    };
    let mut applied_x100 = change.change_x100;
    if status == LeaveStatus::Approved {
        applied_x100 = apply_to_leave(locks, tx, &request, &change).await?;
    }
    sqlx::query(
        "UPDATE leave_changes SET status = $3, decided_at = now(), days_change_x100 = $4 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(change_id)
    .bind(status.db_value())
    .bind(applied_x100)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("decide leave change"))?;
    audit::record_decision(
        tx,
        DECIDED,
        ("leave_change", change_id),
        &change.status,
        status.db_value(),
    )
    .await?;
    Ok(Some(status))
}

/// The approved change on the leave that is held. Returns the hundredths of a day it moved.
async fn apply_to_leave(
    locks: &dyn PayrollLocks,
    tx: &mut TenantTx,
    request: &LeaveRequest,
    change: &Stored,
) -> Result<i32, AppError> {
    let (employee, leave_type) = facts_of(tx, request).await?;
    let outcome = changes::outcome(
        tx,
        &employee,
        request,
        &leave_type,
        change.kind,
        change.dates(),
    )
    .await?;
    let reason = change.reason.as_deref().unwrap_or(KEPT_VERSION);
    write(
        tx,
        request,
        change.kind,
        &outcome,
        (change.requested_by, reason),
    )
    .await?;
    if let Some((from, to)) = outcome.touched {
        let fact = FactDays {
            employee_id: request.employee_id,
            from,
            to,
        };
        // Boxed: it computes the days again, a large future inside this one.
        Box::pin(fact_changed(
            (&LeaveCalendar, locks),
            tx,
            &[fact],
            SheetDifferenceCause::Leave,
        ))
        .await?;
    }
    if change.kind == LeaveChangeKind::Cancel {
        cancel::end_open_tasks(tx, request).await?;
        // He asked himself: the answer to his request tells him.
        if employee.membership_id != Some(change.requested_by) {
            cancel::tell(tx, &employee, request).await?;
        }
    }
    let status = if change.kind == LeaveChangeKind::Cancel {
        LeaveStatus::Cancelled
    } else {
        LeaveStatus::Approved
    };
    audit::record(
        tx,
        &Actor::System,
        &RequestMeta::default(),
        AuditEvent {
            action: REQUEST_CHANGED,
            entity_type: "leave_request",
            entity_id: Some(request.id),
            before: Some(json!({
                "status": request.status, "end_date": request.end_date, "days_x100": request.days_x100,
            })),
            after: Some(json!({
                "change": change.kind, "employee_id": request.employee_id, "status": status,
                "end_date": outcome.end_after, "days_x100": request.days_x100 + outcome.change_x100,
                "return_date": outcome.return_date, "requested_by_membership_id": change.requested_by,
            })),
        },
    )
    .await?;
    i32::try_from(outcome.change_x100).map_err(|_| AppError::internal())
}

/// Writes `outcome` to the leave and its balance, nothing else. Also the preview of a change uses it and rolls it back.
pub(crate) async fn write(
    tx: &mut TenantTx,
    request: &LeaveRequest,
    kind: LeaveChangeKind,
    outcome: &Outcome,
    (by, reason): (Uuid, &str),
) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    if kind == LeaveChangeKind::Cancel {
        cancel::take_back(tx, request, by, reason).await?;
        return Ok(());
    }
    let Some(dates) = &outcome.dates else {
        sqlx::query(
            "UPDATE leave_requests SET returned_on = $3 WHERE tenant_id = $1 AND id = $2 AND status = 'APPROVED'",
        )
        .bind(tenant)
        .bind(request.id)
        .bind(outcome.return_date)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("confirm the return from a leave"))?;
        return Ok(());
    };
    let kept: Uuid = sqlx::query_scalar(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, days, \
         pay_breakdown, status, requested_by_membership_id, event_date, counted_dates, decided_at, cancelled_at, \
         cancelled_by_membership_id, cancel_reason, history_of_leave_id) \
         SELECT tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, days, pay_breakdown, \
         'CANCELLED', requested_by_membership_id, event_date, counted_dates, decided_at, now(), $3, $4, id \
         FROM leave_requests WHERE tenant_id = $1 AND id = $2 AND status = 'APPROVED' RETURNING id",
    )
    .bind(tenant)
    .bind(request.id)
    .bind(by)
    .bind(KEPT_VERSION)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("keep the version of a leave"))?;
    // An early return that lies ahead is a plan: the day itself is confirmed later, when the company asks for it.
    sqlx::query(
        "UPDATE leave_requests SET end_date = $3, days = $4, counted_dates = $5, pay_breakdown = $6, decided_at = now(), \
         returned_on = CASE WHEN $7::date <= (now() AT TIME ZONE 'Asia/Riyadh')::date THEN $7::date END \
         WHERE tenant_id = $1 AND id = $2 AND status = 'APPROVED'",
    )
    .bind(tenant)
    .bind(request.id)
    .bind(dates.end)
    .bind(dates.days)
    .bind(&dates.counted)
    .bind(serde_json::to_value(&dates.pay).map_err(|_| AppError::internal())?)
    .bind(outcome.return_date)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("write the new dates of a leave"))?;
    move_balance(tx, request, kept, outcome.change_x100).await
}

/// An ACCRUAL balance takes the added days, or gets the days back. Every other balance is computed from the leaves.
async fn move_balance(
    tx: &mut TenantTx,
    request: &LeaveRequest,
    kept: Uuid,
    change_x100: i64,
) -> Result<(), AppError> {
    let leave_type = types::version(tx, request.leave_type_id)
        .await?
        .ok_or_else(AppError::internal)?;
    if leave_type.balance_rule != BalanceRule::Accrual || change_x100 == 0 {
        return Ok(());
    }
    let moved = sqlx::query(
        "UPDATE leave_balances SET used_x100 = used_x100 + $4 \
         WHERE tenant_id = $1 AND employee_id = $2 AND leave_type_code = $3 AND used_x100 + $4 >= 0",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request.employee_id)
    .bind(&request.leave_type_code)
    .bind(change_x100)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("move leave days"))?;
    if moved.rows_affected() != 1 {
        // The approval counted the days of this leave, so this cannot happen; giving back others would invent a balance.
        return Err(invalid("balance", "DAYS_NOT_COUNTED"));
    }
    if change_x100 > 0 {
        years::approved_late(
            tx,
            kept,
            request.employee_id,
            &request.leave_type_code,
            request.start_date.as_naive(),
            (request.days_x100 + change_x100, request.days_x100),
        )
        .await?;
    }
    Ok(())
}
