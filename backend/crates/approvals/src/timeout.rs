//! The `approvals.step.timeout` job (spec §3 on-timeout; design delta D6). Enqueued when a step with
//! `sla_days > 0` becomes active, to run at its due time. It acts only if the request is still in
//! approval with the SAME activation (a decided or reassigned step never fires late), so it is
//! idempotent (jobs README: handlers must be).
//!
//! - AUTO_SKIP, AUTO_APPROVE → SKIP by the system, next step. On the last step that a person
//!   decides, and on any step of a request that carries money ([`crate::money`]: its type, or its form asks for an amount), ESCALATE
//!   instead with an audit row: silence never approves a request and never decides money (T-0160, T-0236).
//! - A skip passes the step like an approval: the owning module's [`crate::DecideGuard`]s must
//!   allow it now, as for a person; refused → HR admin (reason `auto_held`, audit row), never an
//!   approval behind the rule's back (T-0236). A guard that fails (database) retries the job.
//! - REASSIGN  → the step's named employee (`reassign_to_membership_id`, T-0236); when he is a
//!   party or has left, ESCALATE with a history row that names him and says why; when he holds the step
//!   already, ESCALATE.
//! - DELEGATE  → the assigned person's active delegate today; without one, ESCALATE.
//! - ESCALATE  → the next manager above the assignee in the subject's chain, else HR_ADMIN, else
//!   OWNER; an OWNER assignment stays where it is.

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler};
use kernel::AppError;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::chain::{OnTimeout, StepSpec};
use crate::engine::{self, Assignee, HR_ADMIN, History, OWNER, Parties, RequestRow, Resolution};
use crate::requests::{Decision, HistoryEvent, RequestStatus};
use crate::{Approvals, query_failed, saudi_date};

/// Audited when a stored path would let silence pass a step it may not (money, or the last step) and the
/// job escalates instead (T-0160, T-0236).
pub const MONEY_TIMEOUT_HELD: Action = Action::new("approvals.request.timeout_held");

/// Audited when a timeout was to skip a step but a rule of the owning module refuses the approval
/// now ([`crate::DecideGuard`]): the step goes to HR admin instead (T-0236, issue 2026-12-19_2330).
pub const RULE_TIMEOUT_HELD: Action = Action::new("approvals.request.timeout_rule_held");

/// What a timeout run did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeoutOutcome {
    /// Nothing to do: decided, reassigned, or not due yet.
    Ignored,
    Skipped,
    Delegated,
    Escalated,
    /// REASSIGN: the step's named employee holds it now (T-0236).
    Reassigned,
    /// The skip was refused by a rule of the owning module: HR admin holds the step now.
    Held,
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
    let step = request.current_step.ok_or_else(AppError::internal)?;
    let index = usize::try_from(step - 1).map_err(|_| AppError::internal())?;
    let last = index + 1 >= request.steps.len();
    // Silence never passes the last step of a person, nor any step of a request that carries money or that a person
    // must approve (T-0160, s879-1, T-0236). A path stored before the rule that still says so escalates
    // instead, and an audit row records it.
    let never = crate::bulk::Alone::default()
        .refusal(tx, &request)
        .await?
        .is_some();
    let of = engine::PathOf::of(&request);
    let nobody_after = crate::money::no_person_after(&request.steps, index) || {
        // The people of the later steps may be missing too, and their steps passed over.
        let passes = matches!(
            spec.on_timeout,
            OnTimeout::AutoSkip | OnTimeout::AutoApprove
        );
        passes && !never && {
            let rest =
                engine::first_active(engine, tx, &parties, &request.steps, step + 1, of).await?;
            rest.landing == engine::Landing::Decided(RequestStatus::Approved)
        }
    };
    let held = crate::money::timeout_override(spec.on_timeout, nobody_after, never);
    if held.is_some() {
        audit::record(
            tx,
            &Actor::System,
            &RequestMeta::default(),
            AuditEvent {
                action: MONEY_TIMEOUT_HELD,
                entity_type: "approval_request",
                entity_id: Some(request.id),
                before: Some(json!({"step": request.current_step, "on_timeout": spec.on_timeout})),
                after: Some(json!({"on_timeout": OnTimeout::Escalate, "status": "IN_APPROVAL"})),
            },
        )
        .await?;
    }
    match held.unwrap_or(spec.on_timeout) {
        OnTimeout::AutoSkip | OnTimeout::AutoApprove => {
            // The skip passes the step as an approval would: the owning module's rules must allow it
            // now, as they must a person's approval. Refused → HR admin, like an automatic step (`auto_held`).
            if !engine::module_allows(engine, tx, of, (Decision::Approve, None), last).await? {
                return hold(tx, &request, &parties, &spec, now).await;
            }
            engine::insert_history(tx, system_row(&request, HistoryEvent::Skip, None)).await?;
            engine::advance(engine, tx, &request, now).await?;
            Ok(TimeoutOutcome::Skipped)
        }
        OnTimeout::Reassign => {
            // The named employee of the step (T-0236 G6); never a party, never someone who left: then
            // up the line as ESCALATE does, and the history names him. The same when he holds the step
            // already, without a further word: his own time ran out.
            let mut row = system_row(&request, HistoryEvent::Escalate, None);
            if let Some(to) = spec.reassign_to_membership_id {
                let refused = if parties.is_excluded(to) {
                    Some(engine::SELF_ACTOR)
                } else if !crate::org::is_active_member(tx, to).await? {
                    Some(engine::PERSON_LEFT)
                } else {
                    None
                };
                if refused.is_some() {
                    row.reason = refused;
                    row.on_behalf_of = Some(to);
                } else if request.assignee != Some(Assignee::Member(to)) {
                    reassign(tx, &request, Assignee::Member(to), now, row).await?;
                    return Ok(TimeoutOutcome::Reassigned);
                }
            }
            escalate(tx, &request, &parties, now, row).await
        }
        OnTimeout::Delegate => {
            if let Some(Assignee::Member(assigned)) = &request.assignee
                && let Some(delegate) =
                    engine::active_delegate(tx, *assigned, request.request_type_id, saudi_date(now))
                        .await?
                && !parties.is_excluded(delegate)
            {
                let row = system_row(&request, HistoryEvent::Delegate, None);
                reassign(tx, &request, Assignee::Member(delegate), now, row).await?;
                return Ok(TimeoutOutcome::Delegated);
            }
            let row = system_row(&request, HistoryEvent::Escalate, None);
            escalate(tx, &request, &parties, now, row).await
        }
        OnTimeout::Escalate => {
            let row = system_row(&request, HistoryEvent::Escalate, None);
            escalate(tx, &request, &parties, now, row).await
        }
    }
}

/// A skip the owning module's rules refuse now: the step goes to HR admin (else OWNER) with the
/// reason `auto_held`, as an automatic step the system may not decide, and an audit row records it.
/// Its timeout runs again from now, so the rules are asked again later.
async fn hold(
    tx: &mut TenantTx,
    request: &RequestRow,
    parties: &Parties,
    spec: &StepSpec,
    now: DateTime<Utc>,
) -> Result<TimeoutOutcome, AppError> {
    let resolution = engine::fallback(tx, parties, engine::AUTO_HELD).await?;
    audit::record(
        tx,
        &Actor::System,
        &RequestMeta::default(),
        AuditEvent {
            action: RULE_TIMEOUT_HELD,
            entity_type: "approval_request",
            entity_id: Some(request.id),
            before: Some(json!({"step": request.current_step, "on_timeout": spec.on_timeout})),
            after: Some(
                json!({"to_role": engine::split(&resolution.assignee).1, "status": "IN_APPROVAL"}),
            ),
        },
    )
    .await?;
    let mut row = system_row(request, HistoryEvent::Escalate, None);
    row.reason = Some(engine::AUTO_HELD);
    reassign(tx, request, resolution.assignee, now, row).await?;
    Ok(TimeoutOutcome::Held)
}

/// Up the line: the next manager, else HR admin, else OWNER, with the history `row`. An OWNER assignment
/// stays; the row is then written only when it names somebody, so a chosen person who could not take the
/// step is in the record there too, once: the activation stays the same, so a job may come twice (q1157-5).
async fn escalate(
    tx: &mut TenantTx,
    request: &RequestRow,
    parties: &Parties,
    now: DateTime<Utc>,
    mut row: History,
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
        Some(Assignee::Role(code)) if code == OWNER => {
            if row.on_behalf_of.is_some() && !already_named(tx, &row).await? {
                row.to = request.assignee.clone();
                engine::insert_history(tx, row).await?;
            }
            return Ok(TimeoutOutcome::Unchanged);
        }
        Some(Assignee::Role(code)) => role_above(tx, parties, Some(code)).await?,
        None => return Ok(TimeoutOutcome::Ignored),
    };
    reassign(tx, request, target, now, row).await?;
    Ok(TimeoutOutcome::Escalated)
}

/// Does the record say already, in this round and step, that the owner keeps it because of this person?
async fn already_named(tx: &mut TenantTx, row: &History) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM approval_history WHERE tenant_id = $1 AND request_id = $2 AND round = $3 \
           AND step = $4 AND event = $5 AND reason = $6 AND on_behalf_of_membership_id = $7 AND to_role_code = $8)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(row.request_id)
    .bind(row.round)
    .bind(row.step)
    .bind(row.event.db_value())
    .bind(row.reason)
    .bind(row.on_behalf_of)
    .bind(OWNER)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check the history of a step"))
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

/// New assignee for the same step: new activation, new due time, the history `row` (its `to` is filled
/// here), new timeout job and the notice to the new assignee.
pub(crate) async fn reassign(
    tx: &mut TenantTx,
    request: &RequestRow,
    to: Assignee,
    now: DateTime<Utc>,
    mut row: History,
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
    row.to = Some(to.clone());
    engine::insert_history(tx, row).await?;
    let resolution = Resolution {
        assignee: to,
        reason: None,
        instead_of: None,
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
