//! The post-approval action (card T-0120): the approvals engine publishes `request.approved` /
//! `request.rejected` / `request.cancelled` in the deciding transaction; the worker fans each one
//! out to the job [`DECISION_JOB`], which moves the correction to APPROVED / REJECTED / CANCELLED.
//! An APPROVED correction is read by the day computation from then on. On a day whose monthly sheet is
//! confirmed it becomes a difference in the same transaction (T-0149).
//!
//! The same job applies the decisions on short absences and on overtime requests (T-0207,
//! [`crate::short_absence`], [`crate::overtime_request`]) and on phone binding requests (T-0242 slice 3,
//! [`crate::devices::binding`]).
//!
//! Idempotent: a correction that is no longer PENDING is left alone (the row is locked while the
//! job decides). Events of other modules, and events whose request is neither a correction nor a short
//! absence nor an overtime request of this tenant, are ignored.

use std::sync::Arc;

use chrono::NaiveDate;
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use serde::Deserialize;
use uuid::Uuid;

use crate::corrections::CorrectionStatus;
use crate::devices::DeviceStatus;
use crate::devices::binding::{self, BindingDecision};
use crate::overtime_request::{self, OvertimeRequestStatus};
use crate::sheet::{FactDays, SheetDifferenceCause, fact_changed};
use crate::short_absence::{self, ShortAbsenceStatus};
use crate::{AbsenceCalendar, MODULE, NoPayrollLocks, PayrollLocks, SheetPorts};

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
    /// A short absence was decided (T-0207).
    AbsenceDecided(ShortAbsenceStatus),
    /// An overtime request was decided (T-0207).
    OvertimeDecided(OvertimeRequestStatus),
    /// A phone binding request was decided (T-0242 slice 3): the status its row ended in.
    DeviceDecided(DeviceStatus),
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
    apply_with((calendar, &NoPayrollLocks), job).await
}

/// [`apply`] where payroll says what a pay group takes (T-0280).
pub(crate) async fn apply_with(
    (calendar, payroll): (&dyn AbsenceCalendar, &dyn PayrollLocks),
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
    if current.is_none() {
        return absence_decided(
            (calendar, payroll),
            tx,
            (correction_id, payload.event.request_id),
            status,
        )
        .await;
    }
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
        fact_changed(
            (calendar, payroll),
            &mut tx,
            &[fact],
            SheetDifferenceCause::Correction,
        )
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

/// The decision is about a short absence, an overtime request, or nothing known here.
async fn absence_decided(
    ports: (&dyn AbsenceCalendar, &dyn PayrollLocks),
    mut tx: db::TenantTx,
    ids: (Uuid, Uuid),
    status: CorrectionStatus,
) -> Result<Applied, JobFailure> {
    let (status, overtime) = match status {
        CorrectionStatus::Approved => (
            ShortAbsenceStatus::Approved,
            OvertimeRequestStatus::Approved,
        ),
        CorrectionStatus::Rejected => (
            ShortAbsenceStatus::Rejected,
            OvertimeRequestStatus::Rejected,
        ),
        CorrectionStatus::Cancelled => (
            ShortAbsenceStatus::Cancelled,
            OvertimeRequestStatus::Cancelled,
        ),
        CorrectionStatus::Pending => return Ok(Applied::Ignored),
    };
    let decided = short_absence::decide(ports, &mut tx, ids, status)
        .await
        .map_err(|error| {
            tracing::error!(code = ?error.code, "a short absence was not decided");
            JobFailure::retry("a short absence was not decided")
        })?;
    if !decided {
        return overtime_decided(ports, tx, ids, overtime).await;
    }
    tx.commit().await?;
    tracing::info!(short_absence_id = %ids.0, status = status.db_value(), "short absence decided");
    Ok(Applied::AbsenceDecided(status))
}

async fn overtime_decided(
    ports: SheetPorts<'_>,
    mut tx: db::TenantTx,
    ids: (Uuid, Uuid),
    status: OvertimeRequestStatus,
) -> Result<Applied, JobFailure> {
    let decided = overtime_request::decide(ports, &mut tx, ids, status)
        .await
        .map_err(|error| {
            tracing::error!(code = ?error.code, "an overtime request was not decided");
            JobFailure::retry("an overtime request was not decided")
        })?;
    if !decided {
        return device_decided(tx, ids, status).await;
    }
    tx.commit().await?;
    tracing::info!(overtime_request_id = %ids.0, status = status.db_value(), "overtime request decided");
    Ok(Applied::OvertimeDecided(status))
}

async fn device_decided(
    mut tx: db::TenantTx,
    ids: (Uuid, Uuid),
    status: OvertimeRequestStatus,
) -> Result<Applied, JobFailure> {
    let decision = match status {
        OvertimeRequestStatus::Approved => BindingDecision::Approved,
        OvertimeRequestStatus::Rejected => BindingDecision::Rejected,
        OvertimeRequestStatus::Cancelled => BindingDecision::Cancelled,
        _ => return Ok(Applied::Ignored),
    };
    let ended = binding::decide(&mut tx, ids, decision)
        .await
        .map_err(|error| {
            tracing::error!(code = ?error.code, "a phone binding request was not decided");
            JobFailure::retry("a phone binding request was not decided")
        })?;
    let Some(ended) = ended else {
        return Ok(Applied::Ignored);
    };
    tx.commit().await?;
    tracing::info!(device_id = %ids.0, status = ended.db_value(), "phone binding request decided");
    Ok(Applied::DeviceDecided(ended))
}

fn failed(error: sqlx::Error) -> JobFailure {
    db::DbError::from(error).into()
}
