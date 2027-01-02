//! The post-approval action (card T-0124): the approvals engine publishes `request.approved` /
//! `request.rejected` / `request.cancelled` in the deciding transaction; the worker fans each one
//! out to the job [`DECISION_JOB`]. APPROVED makes a PENDING violation APPROVED — a money penalty
//! is then due in the next payroll run of the occurrence month or later; REJECTED / CANCELLED
//! close it.
//!
//! Idempotent: a violation that is no longer PENDING_APPROVAL with that request is left alone (the
//! row is locked while the job decides). Events of other modules are ignored.

use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use serde::Deserialize;
use uuid::Uuid;

use crate::MODULE;
use crate::violations::ViolationStatus;

/// The job every approvals decision event is fanned out to.
pub const DECISION_JOB: JobKind = JobKind::from_static("discipline.violation.decided");

/// The job applied a decision (T-0223).
pub const DECIDED: audit::Action = audit::Action::new("discipline.violation.decide");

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
    Moved(ViolationStatus),
    /// Not a discipline event, unknown violation, or already decided.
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
        "request.approved" => ViolationStatus::Approved,
        "request.rejected" => ViolationStatus::Rejected,
        "request.cancelled" => ViolationStatus::Cancelled,
        _ => return Ok(Applied::Ignored),
    };
    let (Some(MODULE), Some(violation_id)) =
        (payload.event.module.as_deref(), payload.event.entity_ref)
    else {
        return Ok(Applied::Ignored);
    };
    let mut tx = job.begin().await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let current: Option<(String, Uuid)> = sqlx::query_as(
        "SELECT status, employee_id FROM discipline_violations \
         WHERE tenant_id = $1 AND id = $2 AND approval_request_id = $3 FOR UPDATE",
    )
    .bind(tenant)
    .bind(violation_id)
    .bind(payload.event.request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let Some((status, employee_id)) = current else {
        return Ok(Applied::Ignored);
    };
    if status != ViolationStatus::PendingApproval.db_value() {
        return Ok(Applied::Ignored);
    }
    // An approved money penalty is due from the month the violation occurred in: the next run of
    // that month or later deducts it (a run of an earlier month never does). The approval is
    // published to the employee's self-service at once, so it is also the notification (Labour
    // Law Art. 68 repeat window, T-0128).
    sqlx::query(
        "UPDATE discipline_violations SET status = $3, decided_at = now(), \
         notified_at = CASE WHEN $3 = 'APPROVED' THEN now() END, \
         deduct_month = CASE WHEN $3 = 'APPROVED' AND deduction_amount > 0 \
             THEN date_trunc('month', occurred_on)::date END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(violation_id)
    .bind(next.db_value())
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    // VIOLATION_DECIDED to the employee's own user when approved or rejected (T-0130).
    if matches!(next, ViolationStatus::Approved | ViolationStatus::Rejected) {
        notify_employee(&mut tx, violation_id, employee_id, next.db_value())
            .await
            .map_err(|_| JobFailure::retry("violation notification failed"))?;
    }
    audit::record_decision(
        &mut tx,
        DECIDED,
        ("discipline_violation", violation_id),
        &status,
        next.db_value(),
    )
    .await
    .map_err(|_| JobFailure::retry("audit of the decision failed"))?;
    tx.commit().await?;
    tracing::info!(violation_id = %violation_id, status = next.db_value(), "violation decided");
    Ok(Applied::Moved(next))
}

/// VIOLATION_DECIDED to the employee's own user: the kind, the violation and the word `decision`.
pub(crate) async fn notify_employee(
    tx: &mut db::TenantTx,
    violation_id: Uuid,
    employee_id: Uuid,
    decision: &str,
) -> Result<(), kernel::AppError> {
    let memberships = people::directory::memberships_of(tx, &[employee_id]).await?;
    let Some(membership) = memberships.get(&employee_id) else {
        return Ok(());
    };
    let notice = alerts::Notice::new(
        alerts::NotificationKind::ViolationDecided,
        alerts::EntityType::Violation,
        violation_id,
    )
    .about(Some(employee_id))
    .with(alerts::NotificationParams {
        decision: Some(decision.to_owned()),
        ..alerts::NotificationParams::default()
    });
    alerts::notify(tx, &notice, &[*membership]).await?;
    Ok(())
}

fn failed(error: sqlx::Error) -> JobFailure {
    db::DbError::from(error).into()
}
