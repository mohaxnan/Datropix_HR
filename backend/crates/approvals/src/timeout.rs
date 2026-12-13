//! The `approvals.step.timeout` job (spec §3 on-timeout; design delta D6). Enqueued when a step with
//! `sla_days > 0` becomes active, to run at its due time. It acts only if the request is still in
//! approval with the SAME activation (a decided or reassigned step never fires late), so it is
//! idempotent (jobs README: handlers must be).
//!
//! - AUTO_SKIP → SKIP by the system, next step (the last skipped step approves a built-in module's
//!   request; on a company-defined type the last step ESCALATEs instead, T-0147).
//! - AUTO_APPROVE → like AUTO_SKIP, also on the last step of a company-defined type (explicit choice).
//! - DELEGATE  → the assigned person's active delegate today; without one, ESCALATE.
//! - ESCALATE  → the next manager above the assignee in the subject's chain, else HR_ADMIN, else
//!   OWNER; an OWNER assignment stays where it is.

use chrono::{DateTime, Utc};
use db::TenantTx;
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler};
use kernel::AppError;
use serde::Deserialize;
use uuid::Uuid;

use crate::chain::OnTimeout;
use crate::engine::{self, Assignee, HR_ADMIN, History, OWNER, Parties, RequestRow, Resolution};
use crate::requests::{HistoryEvent, RequestStatus};
use crate::{Approvals, query_failed, saudi_date};

/// What a timeout run did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeoutOutcome {
    /// Nothing to do: decided, reassigned, or not due yet.
    Ignored,
    Skipped,
    Delegated,
    Escalated,
    /// Already at the top (OWNER): left as it is.
    Unchanged,
}

#[derive(Debug, Deserialize)]
struct Payload {
    request_id: Uuid,
    activation: i32,
}

/// The worker's handler for [`crate::STEP_TIMEOUT`].
pub struct StepTimeoutHandler {
    engine: Approvals,
}

impl StepTimeoutHandler {
    pub fn new(engine: Approvals) -> Self {
        StepTimeoutHandler { engine }
    }
}

impl JobHandler for StepTimeoutHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            let payload: Payload = job.payload_as()?;
            let mut tx = job.begin().await?;
            handle(
                &self.engine,
                &mut tx,
                payload.request_id,
                payload.activation,
            )
            .await
            .map_err(|_| JobFailure::retry("approval timeout failed"))?;
            tx.commit().await?;
            Ok(())
        })
    }
}

/// One timeout run inside the job's tenant transaction (the caller commits).
pub async fn handle(
    engine: &Approvals,
    tx: &mut TenantTx,
    request_id: Uuid,
    activation: i32,
) -> Result<TimeoutOutcome, AppError> {
    let now = engine.now();
    let Some(request) = engine::load(tx, request_id, true).await? else {
        return Ok(TimeoutOutcome::Ignored);
    };
    let due = request.step_due_at.is_some_and(|due| due <= now);
    if request.status != RequestStatus::InApproval || request.activation != activation || !due {
        return Ok(TimeoutOutcome::Ignored);
    }
    let spec = request
        .current_spec()
        .cloned()
        .ok_or_else(AppError::internal)?;
    let parties = engine::parties(
        engine,
        tx,
        request.requester,
        request.subject_ref,
        request.subject_membership,
    )
    .await?;
    // A timeout never approves a company-defined request unless the step says AUTO_APPROVE (T-0147):
    // AUTO_SKIP on its last step escalates instead.
    let last = usize::try_from(request.current_step.unwrap_or(0))
        .is_ok_and(|step| step >= request.steps.len());
    let on_timeout = match spec.on_timeout {
        OnTimeout::AutoSkip if last && request.module.is_none() => OnTimeout::Escalate,
        OnTimeout::AutoApprove => OnTimeout::AutoSkip,
        other => other,
    };
    match on_timeout {
        OnTimeout::AutoSkip | OnTimeout::AutoApprove => {
            engine::insert_history(tx, system_row(&request, HistoryEvent::Skip, None)).await?;
            engine::advance(engine, tx, &request, now).await?;
            Ok(TimeoutOutcome::Skipped)
        }
        OnTimeout::Delegate => {
            if let Some(Assignee::Member(assigned)) = &request.assignee
                && let Some(delegate) =
                    engine::active_delegate(tx, *assigned, request.request_type_id, saudi_date(now))
                        .await?
                && !parties.is_excluded(delegate)
            {
                reassign(
                    tx,
                    &request,
                    Assignee::Member(delegate),
                    HistoryEvent::Delegate,
                    now,
                )
                .await?;
                return Ok(TimeoutOutcome::Delegated);
            }
            escalate(tx, &request, &parties, now).await
        }
        OnTimeout::Escalate => escalate(tx, &request, &parties, now).await,
    }
}

async fn escalate(
    tx: &mut TenantTx,
    request: &RequestRow,
    parties: &Parties,
    now: DateTime<Utc>,
) -> Result<TimeoutOutcome, AppError> {
    let target = match &request.assignee {
        Some(Assignee::Member(assigned)) => {
            let above = parties
                .managers
                .iter()
                .position(|manager| manager == assigned)
                .and_then(|index| parties.managers.get(index + 1))
                .copied();
            match above {
                Some(manager)
                    if !parties.is_excluded(manager)
                        && crate::org::is_active_member(tx, manager).await? =>
                {
                    Assignee::Member(manager)
                }
                _ => role_above(tx, parties, None).await?,
            }
        }
        Some(Assignee::Role(code)) if code == OWNER => return Ok(TimeoutOutcome::Unchanged),
        Some(Assignee::Role(code)) => role_above(tx, parties, Some(code)).await?,
        None => return Ok(TimeoutOutcome::Ignored),
    };
    reassign(tx, request, target, HistoryEvent::Escalate, now).await?;
    Ok(TimeoutOutcome::Escalated)
}

/// HR_ADMIN (when it has an eligible member and is not the current role), else OWNER.
async fn role_above(
    tx: &mut TenantTx,
    parties: &Parties,
    current: Option<&String>,
) -> Result<Assignee, AppError> {
    let hr_admin_ok = current.is_none_or(|code| code != HR_ADMIN)
        && engine::has_eligible_member(tx, HR_ADMIN, &parties.excluded()).await?;
    Ok(Assignee::Role(
        if hr_admin_ok { HR_ADMIN } else { OWNER }.to_owned(),
    ))
}

/// New assignee for the same step: new activation, new due time, history row, new timeout job.
async fn reassign(
    tx: &mut TenantTx,
    request: &RequestRow,
    to: Assignee,
    event: HistoryEvent,
    now: DateTime<Utc>,
) -> Result<(), AppError> {
    let step_no = request.current_step.ok_or_else(AppError::internal)?;
    let spec = request.current_spec().ok_or_else(AppError::internal)?;
    let due = engine::due_at(spec, now);
    let (member, role) = engine::split(&to);
    let activation: i32 = sqlx::query_scalar(
        "UPDATE approval_requests SET assignee_membership_id = $3, assignee_role_code = $4, \
         activation = activation + 1, step_due_at = $5 WHERE tenant_id = $1 AND id = $2 RETURNING activation",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request.id)
    .bind(member)
    .bind(role)
    .bind(due)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("reassign step"))?;
    engine::insert_history(tx, system_row(request, event, Some(to.clone()))).await?;
    let resolution = Resolution {
        assignee: to,
        reason: None,
    };
    engine::after_activation(
        tx,
        request.id,
        request.round,
        step_no,
        activation,
        &resolution,
        due,
    )
    .await
}

fn system_row(request: &RequestRow, event: HistoryEvent, to: Option<Assignee>) -> History {
    History {
        request_id: request.id,
        round: request.round,
        step: request.current_step,
        event,
        actor: None,
        on_behalf_of: None,
        to,
        reason: Some("timeout"),
        comment: None,
    }
}
