//! The post-approval action of resignation requests (card T-0257 slice 1): the approvals engine
//! publishes `request.approved` / `request.rejected` / `request.cancelled` in the deciding
//! transaction; the worker fans each one out to the job [`DECISION_JOB`], which moves the PENDING
//! request of type `resignation`. APPROVED opens the exit case (DRAFT, the request day as its notice
//! date) in the same transaction.
//!
//! Idempotent: a request that is no longer PENDING with that approval request is left alone (the row
//! is locked while the job decides), so a decision delivered twice opens one case. Events of other
//! modules are ignored.

use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use serde::Deserialize;
use uuid::Uuid;

use crate::resignations::{
    self, RESIGNATION_MODULE, RESIGNATION_TYPE_CODE, ResignationDecision, ResignationStatus,
};

/// The job every approvals decision event is fanned out to.
pub const DECISION_JOB: JobKind = JobKind::from_static("eos.resignation.decided");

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

/// The [`DECISION_JOB`] handler (registered and subscribed in `bins/worker`).
#[derive(Debug, Clone, Copy, Default)]
pub struct DecisionHandler;

impl JobHandler for DecisionHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move { apply(job).await.map(|_| ()) })
    }
}

/// Applies one decision event. `None` = not a resignation event, unknown request, or already decided.
pub async fn apply(job: &JobContext) -> Result<Option<ResignationStatus>, JobFailure> {
    let payload: Payload = job.payload_as()?;
    let decision = match payload.event_type.as_str() {
        "request.approved" => ResignationDecision::Approved,
        "request.rejected" => ResignationDecision::Rejected,
        "request.cancelled" => ResignationDecision::Cancelled,
        _ => return Ok(None),
    };
    let event = payload.event;
    let (Some(RESIGNATION_MODULE), Some(entity)) = (event.module.as_deref(), event.entity_ref)
    else {
        return Ok(None);
    };
    if event.request_type_code.as_deref() != Some(RESIGNATION_TYPE_CODE) {
        return Ok(None);
    }
    let mut tx = job.begin().await?;
    let decided = resignations::decide(&mut tx, (entity, event.request_id), decision)
        .await
        .map_err(|_| JobFailure::retry("resignation request decision failed"))?;
    tx.commit().await?;
    if let Some(status) = decided {
        tracing::info!(request_id = %entity, status = status.db_value(), "resignation request decided");
    }
    Ok(decided)
}
