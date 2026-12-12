//! The post-approval action (card T-0122): the approvals engine publishes `request.approved` /
//! `request.rejected` / `request.cancelled` in the deciding transaction; the worker fans each one
//! out to the job [`DECISION_JOB`]. APPROVED makes a PENDING loan ACTIVE (its installments are now
//! deducted by payroll); REJECTED / CANCELLED close it and cancel its schedule.
//!
//! Idempotent: a loan that is no longer PENDING with that request is left alone (the row is locked
//! while the job decides). Events of other modules are ignored.

use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use serde::Deserialize;
use uuid::Uuid;

use crate::MODULE;
use crate::loans::LoanStatus;

/// The job every approvals decision event is fanned out to.
pub const DECISION_JOB: JobKind = JobKind::from_static("loans.loan.decided");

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
    Moved(LoanStatus),
    /// Not a loans event, unknown loan, or already decided.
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
        "request.approved" => LoanStatus::Active,
        "request.rejected" => LoanStatus::Rejected,
        "request.cancelled" => LoanStatus::Cancelled,
        _ => return Ok(Applied::Ignored),
    };
    let (Some(MODULE), Some(loan_id)) = (payload.event.module.as_deref(), payload.event.entity_ref)
    else {
        return Ok(Applied::Ignored);
    };
    let mut tx = job.begin().await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let current: Option<String> = sqlx::query_scalar(
        "SELECT status FROM loans WHERE tenant_id = $1 AND id = $2 AND approval_request_id = $3 FOR UPDATE",
    )
    .bind(tenant)
    .bind(loan_id)
    .bind(payload.event.request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    if current.as_deref() != Some(LoanStatus::Pending.db_value()) {
        return Ok(Applied::Ignored);
    }
    sqlx::query(
        "UPDATE loans SET status = $3, decided_at = now() WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(loan_id)
    .bind(next.db_value())
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    if next != LoanStatus::Active {
        sqlx::query(
            "UPDATE loan_installments SET status = 'CANCELLED', closed_at = now() \
             WHERE tenant_id = $1 AND loan_id = $2 AND status = 'SCHEDULED'",
        )
        .bind(tenant)
        .bind(loan_id)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    }
    tx.commit().await?;
    tracing::info!(loan_id = %loan_id, status = next.db_value(), "loan decided");
    Ok(Applied::Moved(next))
}

fn failed(error: sqlx::Error) -> JobFailure {
    db::DbError::from(error).into()
}
