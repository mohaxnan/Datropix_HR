//! The post-approval action (card T-0122): the approvals engine publishes `request.approved` /
//! `request.rejected` / `request.cancelled` in the deciding transaction; the worker fans each one
//! out to the job [`DECISION_JOB`]. APPROVED = the human confirmation: the settlement becomes
//! CONFIRMED and the employee's outstanding loans (the installments no payroll run holds) are
//! settled by it, in the same transaction. REJECTED / CANCELLED bring it back to DRAFT so HR can
//! fix and re-send it.
//!
//! The loan deduction is frozen at submit; at approval the free loan balance is read again (loans
//! locked). If it differs — a payroll run took an installment meanwhile, or a new loan became
//! ACTIVE — the approval does NOT confirm: the settlement goes back to DRAFT with the warning
//! [`LOANS_CHANGED`] and no loan is touched (no double deduction, no loan closed unpaid).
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

/// The warning set when an approval found the loan balance changed since submit (QA B1, PR #295):
/// the settlement went back to DRAFT and must be recalculated and re-sent.
pub const LOANS_CHANGED: &str = "LOANS_CHANGED";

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
    let current: Option<(String, Uuid, i64)> = sqlx::query_as(
        "SELECT status, employee_id, loan_deduction FROM eos_settlements WHERE tenant_id = $1 \
         AND id = $2 AND approval_request_id = $3 FOR UPDATE",
    )
    .bind(tenant)
    .bind(id)
    .bind(payload.event.request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let Some((status, employee_id, frozen_deduction)) = current else {
        return Ok(Applied::Ignored);
    };
    if status != SettlementStatus::PendingApproval.db_value() {
        return Ok(Applied::Ignored);
    }
    let mut next = next;
    let mut warning: Option<&str> = None;
    if next == SettlementStatus::Confirmed {
        // The loan deduction was fixed at submit. If the free balance moved since (a payroll run
        // now holds an installment, or a new loan became ACTIVE), confirming would deduct twice or
        // close a loan unpaid: send the settlement back to DRAFT for recalculation instead.
        let now = loans::settlement::lock_outstanding_of(&mut tx, employee_id)
            .await
            .map_err(|_| JobFailure::retry("read outstanding loans failed"))?;
        if now.free != frozen_deduction {
            next = SettlementStatus::Draft;
            warning = Some(LOANS_CHANGED);
        }
    }
    sqlx::query(
        "UPDATE eos_settlements SET status = $3, \
         confirmed_at = CASE WHEN $3 = 'CONFIRMED' THEN now() ELSE confirmed_at END, \
         warnings = CASE WHEN $4::text IS NULL OR $4 = ANY(warnings) OR cardinality(warnings) >= 20 \
                         THEN warnings ELSE array_append(warnings, $4::text) END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(id)
    .bind(next.db_value())
    .bind(warning)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    if next == SettlementStatus::Confirmed {
        let settled = loans::settlement::settle_for_eos(&mut tx, employee_id, id)
            .await
            .map_err(|_| JobFailure::retry("settle loans failed"))?;
        if settled != frozen_deduction {
            // Belt and braces: never commit a confirmation that settles another amount than the
            // one deducted; the retry re-reads the balance and sends the settlement back to DRAFT.
            return Err(JobFailure::retry("loan balance moved during confirmation"));
        }
    }
    tx.commit().await?;
    tracing::info!(settlement_id = %id, status = next.db_value(), "eos settlement decided");
    Ok(Applied::Moved(next))
}

fn failed(error: sqlx::Error) -> JobFailure {
    db::DbError::from(error).into()
}
