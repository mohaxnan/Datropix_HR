//! The post-approval action (cards T-0122, T-0154): the approvals engine publishes
//! `request.approved` / `request.rejected` / `request.cancelled` in the deciding transaction; the
//! worker fans each one out to the job [`DECISION_JOB`].
//!
//! - type `loan`: APPROVED makes a PENDING loan ACTIVE (stage AWAITING_PAYOUT for loans created
//!   since T-0154: payroll deducts nothing before HR records the payment); REJECTED / CANCELLED
//!   close it and cancel its schedule;
//! - type `loan_change` (T-0154): see [`crate::changes::apply_decision`].
//!
//! Idempotent: a record that is no longer PENDING with that request is left alone (the row is
//! locked while the job decides). Events of other modules are ignored.

use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use serde::Deserialize;
use uuid::Uuid;

use crate::loans::LoanStatus;
use crate::{CHANGE_APPROVAL_TYPE_CODE, MODULE, NoPayrollMonths};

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
    #[serde(default)]
    request_type_code: Option<String>,
    module: Option<String>,
    entity_ref: Option<Uuid>,
}

/// What a decision event did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    Moved(LoanStatus),
    /// A loan change request was decided (T-0154).
    ChangeDecided(crate::changes::LoanChangeStatus),
    /// Not a loans event, unknown record, or already decided.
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
    let approved = match payload.event_type.as_str() {
        "request.approved" => Some(true),
        "request.rejected" => Some(false),
        "request.cancelled" => None,
        _ => return Ok(Applied::Ignored),
    };
    let (Some(MODULE), Some(entity)) = (payload.event.module.as_deref(), payload.event.entity_ref)
    else {
        return Ok(Applied::Ignored);
    };
    if payload.event.request_type_code.as_deref() == Some(CHANGE_APPROVAL_TYPE_CODE) {
        let mut tx = job.begin().await?;
        let today = approvals::saudi_date(chrono::Utc::now());
        // Job-applied changes use the same rules as the HR actions. Payroll's locked months are
        // not known to the worker (no port here): they were checked when the request was filed,
        // and a held or deducted installment never moves (trigger + row locks).
        let decided = crate::changes::apply_decision(
            &mut tx,
            &NoPayrollMonths,
            entity,
            payload.event.request_id,
            approved,
            today,
        )
        .await
        .map_err(|_| JobFailure::retry("loan change decision failed"))?;
        tx.commit().await?;
        return Ok(decided.map_or(Applied::Ignored, Applied::ChangeDecided));
    }
    let next = match approved {
        Some(true) => LoanStatus::Active,
        Some(false) => LoanStatus::Rejected,
        None => LoanStatus::Cancelled,
    };
    let mut tx = job.begin().await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let current: Option<String> = sqlx::query_scalar(
        "SELECT status FROM loans WHERE tenant_id = $1 AND id = $2 AND approval_request_id = $3 FOR UPDATE",
    )
    .bind(tenant)
    .bind(entity)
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
    .bind(entity)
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
        .bind(entity)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    }
    tx.commit().await?;
    tracing::info!(loan_id = %entity, status = next.db_value(), "loan decided");
    Ok(Applied::Moved(next))
}

fn failed(error: sqlx::Error) -> JobFailure {
    db::DbError::from(error).into()
}
