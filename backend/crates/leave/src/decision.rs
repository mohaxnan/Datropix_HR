//! The post-approval action (card T-0118): the approvals engine publishes `request.approved` /
//! `request.rejected` / `request.cancelled` in the deciding transaction; the worker fans each one
//! out to the job [`DECISION_JOB`], which applies it to the leave request:
//! - status → APPROVED / REJECTED / CANCELLED, `decided_at`;
//! - APPROVED on an ACCRUAL type → the employee's `used_x100` grows by the request's days, and a year end of the
//!   balance already written after the request's start gets an automatic correction (T-0116 q681-1);
//! - APPROVED over days of a confirmed attendance sheet → they become differences (T-0149).
//!
//! Idempotent: a request that is no longer PENDING is left alone, so a retried or repeated job
//! never deducts twice (the row is locked while the job decides). Events of other modules, and
//! events whose request is not a leave request of this tenant, are ignored.

use std::sync::Arc;

use attendance::PayrollLocks;
use attendance::sheet::{FactDays, SheetDifferenceCause, fact_changed};
use chrono::NaiveDate;
use db::TenantTx;
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use serde::Deserialize;
use uuid::Uuid;

use crate::MODULE;
use crate::calendar::LeaveCalendar;
use crate::requests::LeaveStatus;

/// The job every approvals decision event is fanned out to.
pub const DECISION_JOB: JobKind = JobKind::from_static("leave.request.decided");

/// The job applied a decision (T-0223).
pub const DECIDED: audit::Action = audit::Action::new("leave.request.decide");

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

/// What a decision event did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The leave request moved to this status.
    Decided(LeaveStatus),
    /// Not a leave event, unknown request, or already decided.
    Ignored,
}

/// The [`DECISION_JOB`] handler (registered and subscribed in `bins/worker`).
#[derive(Clone)]
pub struct DecisionHandler {
    /// When the run of a month was locked: a leave approved after that is a difference on its confirmed sheet (T-0293).
    pub payroll_locks: Arc<dyn PayrollLocks>,
}

impl JobHandler for DecisionHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move { apply(self.payroll_locks.as_ref(), job).await.map(|_| ()) })
    }
}

/// Applies one decision event (see the module docs).
pub async fn apply(locks: &dyn PayrollLocks, job: &JobContext) -> Result<Applied, JobFailure> {
    let payload: Payload = job.payload_as()?;
    let status = match payload.event_type.as_str() {
        "request.approved" => LeaveStatus::Approved,
        "request.rejected" => LeaveStatus::Rejected,
        "request.cancelled" => LeaveStatus::Cancelled,
        _ => return Ok(Applied::Ignored),
    };
    let (Some(MODULE), Some(leave_id)) =
        (payload.event.module.as_deref(), payload.event.entity_ref)
    else {
        return Ok(Applied::Ignored);
    };
    let mut tx = job.begin().await?;
    let applied = apply_in(locks, &mut tx, payload.event.request_id, leave_id, status).await?;
    if applied == Applied::Ignored {
        return Ok(applied);
    }
    tx.commit().await?;
    tracing::info!(leave_request_id = %leave_id, status = status.db_value(), "leave request decided");
    Ok(applied)
}

/// [`apply`] in the caller's transaction (the job's, or a test's as the worker role): the decision `status` of the
/// approval request `approval_request_id` on the leave request `leave_id`. Nothing is written when it is ignored.
pub async fn apply_in(
    locks: &dyn PayrollLocks,
    tx: &mut TenantTx,
    approval_request_id: Uuid,
    leave_id: Uuid,
    status: LeaveStatus,
) -> Result<Applied, JobFailure> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    type Line = (Uuid, String, i32, String, String, NaiveDate, NaiveDate);
    let row: Option<Line> = sqlx::query_as(
        "SELECT r.employee_id, r.leave_type_code, r.days_x100, r.status, t.balance_rule, r.start_date, r.end_date \
         FROM leave_requests r JOIN leave_types t ON t.tenant_id = r.tenant_id AND t.id = r.leave_type_id \
         WHERE r.tenant_id = $1 AND r.id = $2 AND r.approval_request_id = $3 FOR UPDATE OF r",
    )
    .bind(tenant)
    .bind(leave_id)
    .bind(approval_request_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(failed)?;
    // T-0253: what the request takes from its balance, in hundredths of a day (50 for a half day).
    let Some((employee_id, code, taken_x100, current, balance_rule, from, to)) = row else {
        return Ok(Applied::Ignored);
    };
    if current != LeaveStatus::Pending.db_value() {
        return Ok(Applied::Ignored);
    }
    sqlx::query(
        "UPDATE leave_requests SET status = $3, decided_at = now() WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(leave_id)
    .bind(status.db_value())
    .execute(&mut **tx)
    .await
    .map_err(failed)?;
    if status == LeaveStatus::Approved && balance_rule == "ACCRUAL" {
        sqlx::query(
            "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, used_x100) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (tenant_id, employee_id, leave_type_code) \
             DO UPDATE SET used_x100 = leave_balances.used_x100 + EXCLUDED.used_x100",
        )
        .bind(tenant)
        .bind(employee_id)
        .bind(&code)
        .bind(i64::from(taken_x100))
        .execute(&mut **tx)
        .await
        .map_err(failed)?;
        // A company that takes annual leave gets its daily year-end job (T-0252 S3).
        crate::years::ensure_schedule(tx).await.map_err(|error| {
            tracing::error!(code = ?error.code, "the leave year-end schedule was not registered");
            JobFailure::retry("the leave year-end schedule was not registered")
        })?;
        // Approved after a year end of its balance was written: the line gets an automatic correction, so the days
        // are never lost twice (T-0116 q681-1).
        crate::years::approved_late(
            tx,
            leave_id,
            employee_id,
            &code,
            from,
            (i64::from(taken_x100), 0),
        )
            .await
            .map_err(|error| {
                tracing::error!(code = ?error.code, "a late approval did not correct its leave year end");
                JobFailure::retry("a late approval did not correct its leave year end")
            })?;
    }
    if status == LeaveStatus::Approved {
        let fact = FactDays {
            employee_id,
            from,
            to,
        };
        fact_changed(
            (&LeaveCalendar, locks),
            tx,
            &[fact],
            SheetDifferenceCause::Leave,
        )
        .await
        .map_err(|error| {
            tracing::error!(code = ?error.code, "a leave did not reach its confirmed sheet");
            JobFailure::retry("a leave did not reach its confirmed sheet")
        })?;
    }
    audit::record_decision(
        tx,
        DECIDED,
        ("leave_request", leave_id),
        &current,
        status.db_value(),
    )
    .await
    .map_err(|_| JobFailure::retry("audit of the decision failed"))?;
    Ok(Applied::Decided(status))
}

fn failed(error: sqlx::Error) -> JobFailure {
    db::DbError::from(error).into()
}
