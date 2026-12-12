//! The post-approval action (card T-0122): the approvals engine publishes `request.approved` /
//! `request.rejected` / `request.cancelled` in the deciding transaction; the worker fans each one
//! out to the job [`DECISION_JOB`]. APPROVED = the human confirmation: the settlement becomes
//! CONFIRMED and the employee's outstanding loans (the installments no payroll run holds) are
//! settled by it, in the same transaction. REJECTED / CANCELLED bring it back to DRAFT so HR can
//! fix and re-send it.
//!
//! Idempotent: a settlement that is no longer PENDING_APPROVAL with that request is left alone (the
//! row is locked while the job decides). Events of other modules are ignored.

use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use serde::Deserialize;
use uuid::Uuid;

use crate::MODULE;
use crate::settlements::SettlementStatus;

/// The job every approvals decision event is fanned out to.
pub const DECISION_JOB: JobKind = JobKind::from_static("eos.settlement.decided");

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
    Moved(SettlementStatus),
    /// Not an eos event, unknown settlement, or already decided.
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
        "request.approved" => SettlementStatus::Confirmed,
        "request.rejected" | "request.cancelled" => SettlementStatus::Draft,
        _ => return Ok(Applied::Ignored),
    };
    let (Some(MODULE), Some(id)) = (payload.event.module.as_deref(), payload.event.entity_ref)
    else {
        return Ok(Applied::Ignored);
    };
    let mut tx = job.begin().await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let current: Option<(String, Uuid)> = sqlx::query_as(
        "SELECT status, employee_id FROM eos_settlements WHERE tenant_id = $1 AND id = $2 \
         AND approval_request_id = $3 FOR UPDATE",
    )
    .bind(tenant)
    .bind(id)
    .bind(payload.event.request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let Some((status, employee_id)) = current else {
        return Ok(Applied::Ignored);
    };
    if status != SettlementStatus::PendingApproval.db_value() {
        return Ok(Applied::Ignored);
    }
    sqlx::query(
        "UPDATE eos_settlements SET status = $3, \
         confirmed_at = CASE WHEN $3 = 'CONFIRMED' THEN now() ELSE confirmed_at END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(id)
    .bind(next.db_value())
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    if next == SettlementStatus::Confirmed {
        loans::settlement::settle_for_eos(&mut tx, employee_id, id)
            .await
            .map_err(|_| JobFailure::retry("settle loans failed"))?;
    }
    tx.commit().await?;
    tracing::info!(settlement_id = %id, status = next.db_value(), "eos settlement decided");
    Ok(Applied::Moved(next))
}

fn failed(error: sqlx::Error) -> JobFailure {
    db::DbError::from(error).into()
}
