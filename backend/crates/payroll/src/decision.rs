//! The post-approval action (card T-0121): the approvals engine publishes `request.approved` /
//! `request.rejected` / `request.cancelled` / `request.returned` in the deciding transaction; the
//! worker fans each one out to the job [`DECISION_JOB`]. APPROVED moves a REVIEWED run to APPROVED
//! (it still needs the manual lock); REJECTED, CANCELLED and RETURNED (T-0185) bring it back to
//! CALCULATED so HR can fix and re-send it (as a new request).
//!
//! Idempotent: a run that is no longer REVIEWED with that request is left alone (the row is locked
//! while the job decides). Events of other modules are ignored.
//!
//! A business trip (T-0270) is decided by the same job: [`crate::trips`]. RETURNED leaves it waiting.

use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use kernel::AppError;
use serde::Deserialize;
use uuid::Uuid;

use crate::MODULE;
use crate::calculation_settings::{one_change_at_a_time, reach_returned_run};
use crate::runs::RunStatus;
use crate::trips::{self, TripStatus};

/// The job every approvals decision event is fanned out to.
pub const DECISION_JOB: JobKind = JobKind::from_static("payroll.run.decided");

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
    Moved(RunStatus),
    TripDecided(TripStatus),
    /// Not a payroll event, unknown run, or already decided.
    Ignored,
}

/// The [`DECISION_JOB`] handler (registered and subscribed in `bins/worker`).
#[derive(Debug, Clone, Copy, Default)]
pub struct DecisionHandler;

impl JobHandler for DecisionHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move { apply(job).await.map(|_| ()) })
    }
}

/// Applies one decision event (see the module docs).
pub async fn apply(job: &JobContext) -> Result<Applied, JobFailure> {
    let payload: Payload = job.payload_as()?;
    let next = match payload.event_type.as_str() {
        "request.approved" => RunStatus::Approved,
        "request.rejected" | "request.cancelled" | "request.returned" => RunStatus::Calculated,
        _ => return Ok(Applied::Ignored),
    };
    let (Some(MODULE), Some(run_id)) = (payload.event.module.as_deref(), payload.event.entity_ref)
    else {
        return Ok(Applied::Ignored);
    };
    let mut tx = job.begin().await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let refused = |_: AppError| JobFailure::retry("day basis of a returned run failed");
    if next == RunStatus::Calculated {
        one_change_at_a_time(&mut tx).await.map_err(refused)?;
    }
    let current: Option<(String, bool)> = sqlx::query_as(
        "SELECT status, needs_recalculation FROM payroll_runs WHERE tenant_id = $1 AND id = $2 AND approval_request_id = $3 \
         FOR UPDATE",
    )
    .bind(tenant)
    .bind(run_id)
    .bind(payload.event.request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let Some((status, needs_recalculation)) = current else {
        let trip = (run_id, payload.event.request_id);
        return trip_decided(tx, trip, &payload.event_type).await;
    };
    if status != RunStatus::Reviewed.db_value() {
        return Ok(Applied::Ignored);
    }
    // T-0168: a run sent before migration 0037 with an entry its payslips do not hold is never
    // approved; it goes back so HR calculates and sends it again.
    let next = if needs_recalculation {
        RunStatus::Calculated
    } else {
        next
    };
    sqlx::query(
        "UPDATE payroll_runs SET status = $3, \
         approved_at = CASE WHEN $3 = 'APPROVED' THEN now() ELSE approved_at END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(run_id)
    .bind(next.db_value())
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    if next == RunStatus::Calculated {
        reach_returned_run(&mut tx, run_id).await.map_err(refused)?;
    }
    tx.commit().await?;
    tracing::info!(run_id = %run_id, status = next.db_value(), "payroll run decided");
    Ok(Applied::Moved(next))
}

/// The decision is about a business trip, or nothing known here.
async fn trip_decided(
    mut tx: db::TenantTx,
    ids: (Uuid, Uuid),
    event_type: &str,
) -> Result<Applied, JobFailure> {
    let status = match event_type {
        "request.approved" => TripStatus::Approved,
        "request.rejected" => TripStatus::Rejected,
        "request.cancelled" => TripStatus::Cancelled,
        _ => return Ok(Applied::Ignored),
    };
    let decided = trips::decide(&leave::calendar::LeaveCalendar, &mut tx, ids, status)
        .await
        .map_err(|error| {
            tracing::error!(code = ?error.code, "a business trip was not decided");
            JobFailure::retry("a business trip was not decided")
        })?;
    if !decided {
        return Ok(Applied::Ignored);
    }
    tx.commit().await?;
    tracing::info!(trip_id = %ids.0, status = status.db_value(), "business trip decided");
    Ok(Applied::TripDecided(status))
}

fn failed(error: sqlx::Error) -> JobFailure {
    db::DbError::from(error).into()
}
