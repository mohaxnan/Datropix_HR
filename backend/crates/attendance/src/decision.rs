//! The post-approval action (card T-0120): the approvals engine publishes `request.approved` /
//! `request.rejected` / `request.cancelled` in the deciding transaction; the worker fans each one
//! out to the job [`DECISION_JOB`], which moves the correction to APPROVED / REJECTED / CANCELLED.
//! An APPROVED correction is read by the day computation from then on. On a day whose monthly sheet is
//! confirmed it becomes a difference in the same transaction (T-0149).
//!
//! Idempotent: a correction that is no longer PENDING is left alone (the row is locked while the
//! job decides). Events of other modules, and events whose request is not a correction of this
//! tenant, are ignored.

use std::sync::Arc;

use chrono::NaiveDate;
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use serde::Deserialize;
use uuid::Uuid;

use crate::corrections::CorrectionStatus;
use crate::sheet::{FactDays, SheetDifferenceCause, fact_changed};
use crate::{AbsenceCalendar, MODULE};

/// The job every approvals decision event is fanned out to.
pub const DECISION_JOB: JobKind = JobKind::from_static("time.correction.decided");

/// The job applied a decision (T-0223).
pub const DECIDED: audit::Action = audit::Action::new("time.correction.decide");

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
    Decided(CorrectionStatus),
    /// Not an attendance event, unknown correction, or already decided.
    Ignored,
}

/// The [`DECISION_JOB`] handler (registered and subscribed in `bins/worker`).
#[derive(Clone)]
pub struct DecisionHandler {
    /// Leave and holidays, to judge a confirmed day again.
    pub calendar: Arc<dyn AbsenceCalendar>,
}

impl JobHandler for DecisionHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move { apply(self.calendar.as_ref(), job).await.map(|_| ()) })
    }
}

/// Applies one decision event (see the module docs).
pub async fn apply(
    calendar: &dyn AbsenceCalendar,
    job: &JobContext,
) -> Result<Applied, JobFailure> {
    let payload: Payload = job.payload_as()?;
    let status = match payload.event_type.as_str() {
        "request.approved" => CorrectionStatus::Approved,
        "request.rejected" => CorrectionStatus::Rejected,
        "request.cancelled" => CorrectionStatus::Cancelled,
        _ => return Ok(Applied::Ignored),
    };
    let (Some(MODULE), Some(correction_id)) =
        (payload.event.module.as_deref(), payload.event.entity_ref)
    else {
        return Ok(Applied::Ignored);
    };
    let mut tx = job.begin().await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let current: Option<(String, Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT status, employee_id, work_date FROM time_corrections WHERE tenant_id = $1 AND id = $2 AND approval_request_id = $3 \
         FOR UPDATE",
    )
    .bind(tenant)
    .bind(correction_id)
    .bind(payload.event.request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let Some((_, employee_id, date)) =
        current.filter(|(status, _, _)| status == CorrectionStatus::Pending.db_value())
    else {
        return Ok(Applied::Ignored);
    };
    sqlx::query(
        "UPDATE time_corrections SET status = $3, decided_at = now() WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(correction_id)
    .bind(status.db_value())
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    if status == CorrectionStatus::Approved {
        let fact = FactDays {
            employee_id,
            from: date,
            to: date,
        };
        fact_changed(calendar, &mut tx, &[fact], SheetDifferenceCause::Correction)
            .await
            .map_err(|error| {
                tracing::error!(code = ?error.code, "a correction did not reach its confirmed sheet");
                JobFailure::retry("a correction did not reach its confirmed sheet")
            })?;
    }
    audit::record_decision(
        &mut tx,
        DECIDED,
        ("time_correction", correction_id),
        CorrectionStatus::Pending.db_value(),
        status.db_value(),
    )
    .await
    .map_err(|_| JobFailure::retry("audit of the decision failed"))?;
    tx.commit().await?;
    tracing::info!(correction_id = %correction_id, status = status.db_value(), "attendance correction decided");
    Ok(Applied::Decided(status))
}

fn failed(error: sqlx::Error) -> JobFailure {
    db::DbError::from(error).into()
}
