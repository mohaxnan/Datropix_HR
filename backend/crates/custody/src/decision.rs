//! The post-approval action of custody requests (card T-0154 B2): the approvals engine publishes
//! `request.approved` / `request.rejected` / `request.cancelled` in the deciding transaction; the
//! worker fans each one out to the job [`DECISION_JOB`], which moves the PENDING request of type
//! `custody_request`. APPROVED hands nothing over by itself: it tells the custody officers.
//!
//! Idempotent: a request that is no longer PENDING with that approval is left alone (the row is
//! locked while the job decides). Events of other modules are ignored.

use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use serde::Deserialize;
use uuid::Uuid;

use crate::requests::{self, CustodyRequestStatus};
use crate::{APPROVAL_TYPE_CODE, MODULE};

/// The job every approvals decision event is fanned out to.
pub const DECISION_JOB: JobKind = JobKind::from_static("custody.request.decide");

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

/// Applies one decision event. `None` = not a custody event, unknown request, or already decided.
pub async fn apply(job: &JobContext) -> Result<Option<CustodyRequestStatus>, JobFailure> {
    let payload: Payload = job.payload_as()?;
    let status = match payload.event_type.as_str() {
        "request.approved" => CustodyRequestStatus::Approved,
        "request.rejected" => CustodyRequestStatus::Rejected,
        "request.cancelled" => CustodyRequestStatus::Cancelled,
        _ => return Ok(None),
    };
    let event = payload.event;
    let (Some(MODULE), Some(entity)) = (event.module.as_deref(), event.entity_ref) else {
        return Ok(None);
    };
    if event.request_type_code.as_deref() != Some(APPROVAL_TYPE_CODE) {
        return Ok(None);
    }
    let mut tx = job.begin().await?;
    let decided = requests::apply_decision(&mut tx, entity, event.request_id, status)
        .await
        .map_err(|_| JobFailure::retry("custody request decision failed"))?;
    tx.commit().await?;
    Ok(decided)
}
