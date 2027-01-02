//! The state machine core shared by the request services and the timeout job (design delta D5, D6,
//! D8, D10): actor resolution with the HR_ADMIN fallback, step activation (assignee + timeout job),
//! finishing a request (status + outbox event) and the history insert.

use chrono::{DateTime, TimeDelta, Utc};
use db::TenantTx;
use jobs::{DomainEvent, EventType, NewJob, Retry};
use kernel::AppError;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::chain::{IfNoActor, StepActor, StepSpec};
use crate::condition::Facts;
use crate::org::HeadOf;
use crate::requests::{Decision, HistoryEvent, RequestStatus};
use crate::{Approvals, STEP_TIMEOUT, query_failed};

/// System role codes used by the fallback (access default roles).
pub(crate) const HR_ADMIN: &str = "hr_admin";
pub(crate) const OWNER: &str = "owner";

/// Why a step has no approver of its own (`approval_history.reason`).
const NO_ACTOR: &str = "no_actor";
/// The person chosen for the step is no active user of the company any more; the row names him.
pub(crate) const PERSON_LEFT: &str = "chosen_person_left";
/// The approver of the step is a party of the request.
pub(crate) const SELF_ACTOR: &str = "self_actor";
/// The system approved / rejected the step by itself (T-0236): the history row of an AUTO_* step.
pub(crate) const AUTO_APPROVED: &str = "auto_approved";
pub(crate) const AUTO_REJECTED: &str = "auto_rejected";
/// The system was to approve the step, but the type moves money or a rule of the owning module
/// refuses the approval now: the step goes to HR admin (else OWNER) like a step without an approver.
pub(crate) const AUTO_HELD: &str = "auto_held";

/// Who holds the active step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Assignee {
    Member(Uuid),
    Role(String),
}

/// A resolved actor, with the reason when it is a fallback (written as an ESCALATE history row).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Resolution {
    pub assignee: Assignee,
    pub reason: Option<&'static str>,
    /// The person the path names for the step when he cannot take it: written beside the reason
    /// (`on_behalf_of` of the history row), so the record says who was passed over.
    pub instead_of: Option<Uuid>,
}

/// The people around a request: who may never decide it, and the subject's manager chain.
#[derive(Debug, Clone)]
pub(crate) struct Parties {
    pub requester: Uuid,
    pub subject_ref: Uuid,
    pub subject_membership: Option<Uuid>,
    /// Direct manager first.
    pub managers: Vec<Uuid>,
}

impl Parties {
    /// Requester and subject: they never decide the request (spec §6).
    pub fn excluded(&self) -> Vec<Uuid> {
        let mut excluded = vec![self.requester];
        excluded.extend(self.subject_membership);
        excluded
    }

    pub fn is_excluded(&self, membership: Uuid) -> bool {
        self.requester == membership || self.subject_membership == Some(membership)
    }
}

/// The request row as the engine works on it.
#[derive(Debug, Clone)]
pub(crate) struct RequestRow {
    pub id: Uuid,
    pub request_type_id: Uuid,
    pub type_code: String,
    pub module: Option<String>,
    pub requester: Uuid,
    pub subject_ref: Uuid,
    pub subject_membership: Option<Uuid>,
    pub entity_ref: Option<Uuid>,
    pub facts: Facts,
    pub status: RequestStatus,
    pub round: i32,
    pub chain_id: Uuid,
    pub chain_version: i32,
    pub steps: Vec<StepSpec>,
    pub current_step: Option<i32>,
    pub assignee: Option<Assignee>,
    pub activation: i32,
    pub step_due_at: Option<DateTime<Utc>>,
    pub submitted_at: DateTime<Utc>,
    pub decided_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    /// The form version of a designer request (T-0147). The answers are NOT loaded here: only the
    /// request detail reads them, so no event, notice or audit row can carry them.
    pub form_version: Option<i32>,
    /// The person it is about must not learn of this one request, whatever its kind says (T-0327).
    pub subject_untold: bool,
}

impl RequestRow {
    pub fn current_spec(&self) -> Option<&StepSpec> {
        let index = usize::try_from(self.current_step? - 1).ok()?;
        self.steps.get(index)
    }
}

macro_rules! request_columns {
    () => {
        "r.id, r.request_type_id, t.code AS type_code, t.module, r.requester_membership_id, r.subject_ref, \
         r.subject_membership_id, r.entity_ref, r.facts, r.status, r.round, r.chain_id, r.chain_version, r.steps, \
         r.current_step, r.assignee_membership_id, r.assignee_role_code, r.activation, r.step_due_at, \
         r.submitted_at, r.decided_at, r.created_at, r.form_version, r.subject_untold"
    };
}
pub(crate) use request_columns;

/// Loads a request; `lock` takes the row lock every transition needs (two approvers at once: the
/// second waits, then sees the new state).
pub(crate) async fn load(
    tx: &mut TenantTx,
    id: Uuid,
    lock: bool,
) -> Result<Option<RequestRow>, AppError> {
    let query = if lock {
        sqlx::query(concat!(
            "SELECT ",
            request_columns!(),
            " FROM approval_requests r JOIN approval_request_types t \
               ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
             WHERE r.tenant_id = $1 AND r.id = $2 FOR UPDATE OF r"
        ))
    } else {
        sqlx::query(concat!(
            "SELECT ",
            request_columns!(),
            " FROM approval_requests r JOIN approval_request_types t \
               ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
             WHERE r.tenant_id = $1 AND r.id = $2"
        ))
    };
    let row = query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("load request"))?;
    row.as_ref().map(to_row).transpose()
}

pub(crate) fn to_row(row: &sqlx::postgres::PgRow) -> Result<RequestRow, AppError> {
    let read = || -> Result<RequestRow, sqlx::Error> {
        let steps: Value = row.try_get("steps")?;
        let facts: Value = row.try_get("facts")?;
        let status: String = row.try_get("status")?;
        let member: Option<Uuid> = row.try_get("assignee_membership_id")?;
        let role: Option<String> = row.try_get("assignee_role_code")?;
        let decode = |error: serde_json::Error| sqlx::Error::Decode(Box::new(error));
        Ok(RequestRow {
            id: row.try_get("id")?,
            request_type_id: row.try_get("request_type_id")?,
            type_code: row.try_get("type_code")?,
            module: row.try_get("module")?,
            requester: row.try_get("requester_membership_id")?,
            subject_ref: row.try_get("subject_ref")?,
            subject_membership: row.try_get("subject_membership_id")?,
            entity_ref: row.try_get("entity_ref")?,
            facts: serde_json::from_value(facts).map_err(decode)?,
            status: RequestStatus::from_db(&status),
            round: row.try_get("round")?,
            chain_id: row.try_get("chain_id")?,
            chain_version: row.try_get("chain_version")?,
            steps: serde_json::from_value(steps).map_err(decode)?,
            current_step: row.try_get("current_step")?,
            assignee: member.map(Assignee::Member).or(role.map(Assignee::Role)),
            activation: row.try_get("activation")?,
            step_due_at: row.try_get("step_due_at")?,
            submitted_at: row.try_get("submitted_at")?,
            decided_at: row.try_get("decided_at")?,
            created_at: row.try_get("created_at")?,
            form_version: row.try_get("form_version")?,
            subject_untold: row.try_get("subject_untold")?,
        })
    };
    read().map_err(query_failed("read request"))
}

/// The parties of a request, with the subject's current manager chain from the org directory.
pub(crate) async fn parties(
    engine: &Approvals,
    tx: &mut TenantTx,
    requester: Uuid,
    subject_ref: Uuid,
    subject_membership: Option<Uuid>,
) -> Result<Parties, AppError> {
    let managers = engine
        .org
        .subject(tx, subject_ref)
        .await?
        .map(|subject| subject.managers)
        .unwrap_or_default();
    Ok(Parties {
        requester,
        subject_ref,
        subject_membership,
        managers,
    })
}

/// Resolves a step's actor when it becomes active (design delta D5.2–D5.4).
pub(crate) async fn resolve(
    engine: &Approvals,
    tx: &mut TenantTx,
    parties: &Parties,
    step: &StepSpec,
) -> Result<Resolution, AppError> {
    let mut missing = NO_ACTOR;
    // Every head kind, by its row of the one table (T-0171, T-0236): the directory never answers
    // with the requester or the subject, so "the head is a party" is the same as "no head".
    let person = if let Some(of) = step.actor.head_of() {
        missing = of.missing_reason();
        let excluded = parties.excluded();
        engine
            .org
            .head(tx, of, parties.subject_ref, &excluded)
            .await?
    } else {
        match step.actor {
            // Reached only when the system may not decide the step ([`first_active`]), or by a reader
            // that asks who could hold a step: then a person must, as for a step without an approver.
            StepActor::AutoApprove | StepActor::AutoReject => {
                return fallback(tx, parties, AUTO_HELD).await;
            }
            StepActor::Person => step.membership_id,
            StepActor::DirectManager => step
                .manager_level
                .and_then(|level| parties.managers.get(usize::from(level).saturating_sub(1)))
                .copied(),
            StepActor::Role => {
                let code = step.role_code.clone().unwrap_or_default();
                if has_eligible_member(tx, &code, &parties.excluded()).await? {
                    return Ok(Resolution {
                        assignee: Assignee::Role(code),
                        reason: None,
                        instead_of: None,
                    });
                }
                return fallback(tx, parties, NO_ACTOR).await;
            }
            // Answered above by their row of `StepActor::head_of`.
            StepActor::DepartmentHead
            | StepActor::MainDepartmentHead
            | StepActor::BranchManager
            | StepActor::AreaManager
            | StepActor::BusinessUnitManager
            | StepActor::GroupManager => None,
        }
    };
    match person {
        // Chosen by name, he is named in the record (q1157-2).
        Some(member) if parties.is_excluded(member) => Ok(Resolution {
            instead_of: (step.actor == StepActor::Person).then_some(member),
            ..fallback(tx, parties, SELF_ACTOR).await?
        }),
        Some(member) if crate::org::is_active_member(tx, member).await? => Ok(Resolution {
            assignee: Assignee::Member(member),
            reason: None,
            instead_of: None,
        }),
        // Somebody chose this person by name: the record says that he is the one who left.
        Some(member) if step.actor == StepActor::Person => Ok(Resolution {
            instead_of: Some(member),
            ..fallback(tx, parties, PERSON_LEFT).await?
        }),
        _ => fallback(tx, parties, missing).await,
    }
}

/// The reason a step is passed over instead of going to the fallback: nobody was found for it and its
/// `if_no_actor` is SKIP. Never the last step (`last`).
pub(crate) fn skip_reason(
    step: &StepSpec,
    resolution: &Resolution,
    last: bool,
) -> Option<&'static str> {
    if last || step.if_no_actor != Some(IfNoActor::Skip) {
        return None;
    }
    resolution.reason.filter(|reason| {
        [NO_ACTOR, PERSON_LEFT].contains(reason)
            || HeadOf::ALL.iter().any(|of| of.missing_reason() == *reason)
    })
}

/// The request a path runs for, as the system needs it to decide a step by itself (T-0236).
#[derive(Debug, Clone, Copy)]
pub(crate) struct PathOf<'a> {
    pub type_code: &'a str,
    pub module: Option<&'a str>,
    pub entity_ref: Option<Uuid>,
}

impl<'a> PathOf<'a> {
    pub fn of(request: &'a RequestRow) -> Self {
        PathOf {
            type_code: &request.type_code,
            module: request.module.as_deref(),
            entity_ref: request.entity_ref,
        }
    }
}

/// Where the walk along a path stops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Landing {
    /// This step waits for a person.
    Assigned(Resolution),
    /// The system ended the request at this step (T-0236): APPROVED after the last AUTO_APPROVE
    /// step, REJECTED at an AUTO_REJECT step.
    Decided(RequestStatus),
}

/// The walk from one step on: the step it stops at, how, and the steps passed on the way.
#[derive(Debug, Clone)]
pub(crate) struct Path {
    pub step_no: i32,
    pub landing: Landing,
    /// Written with [`record_passed`] before the landing is acted on.
    pub passed: Vec<PassedStep>,
}

/// A step nobody decided as a person: its number, the history event (SKIP for want of an approver,
/// APPROVE / REJECT by the system), the reason and the chosen person it names, if any.
pub(crate) type PassedStep = (i32, HistoryEvent, &'static str, Option<Uuid>);

/// Walks the path from step `from` (1-based) to the first step that waits for a person:
/// - a step without an approver whose `if_no_actor` is SKIP is skipped, unless it is the last step
///   (that one escalates, so a request never ends without a decider, T-0147 §3.4);
/// - an AUTO_APPROVE step is approved by the system and the walk goes on; after the last step the
///   request is APPROVED; an AUTO_REJECT step ends it REJECTED (T-0236). When the system may not
///   take that decision ([`system_may_decide`]) the step waits for HR admin (`auto_held`).
pub(crate) async fn first_active(
    engine: &Approvals,
    tx: &mut TenantTx,
    parties: &Parties,
    steps: &[StepSpec],
    from: i32,
    of: PathOf<'_>,
) -> Result<Path, AppError> {
    let mut passed = Vec::new();
    let mut step_no = from;
    loop {
        let index = usize::try_from(step_no - 1).map_err(|_| AppError::internal())?;
        let step = steps.get(index).ok_or_else(AppError::internal)?;
        let last = index + 1 >= steps.len();
        let automatic = match step.actor {
            StepActor::AutoApprove => Some(Decision::Approve),
            StepActor::AutoReject => Some(Decision::Reject),
            _ => None,
        };
        if let Some(decision) = automatic
            && system_may_decide(engine, tx, of, decision, last).await?
        {
            let (event, reason, ends) = if decision == Decision::Reject {
                (
                    HistoryEvent::Reject,
                    AUTO_REJECTED,
                    Some(RequestStatus::Rejected),
                )
            } else {
                (
                    HistoryEvent::Approve,
                    AUTO_APPROVED,
                    last.then_some(RequestStatus::Approved),
                )
            };
            passed.push((step_no, event, reason, None));
            if let Some(status) = ends {
                return Ok(Path {
                    step_no,
                    landing: Landing::Decided(status),
                    passed,
                });
            }
            step_no += 1;
            continue;
        }
        let resolution = resolve(engine, tx, parties, step).await?;
        if let Some(reason) = skip_reason(step, &resolution, last) {
            let named = resolution.instead_of;
            passed.push((step_no, HistoryEvent::Skip, reason, named));
            step_no += 1;
            continue;
        }
        return Ok(Path {
            step_no,
            landing: Landing::Assigned(resolution),
            passed,
        });
    }
}

/// May the system take `decision` on a request of this path by itself? Never an approval of a money
/// type (T-0160) or of a kind a person must approve (s879-1), never a rejection of a kind a person must reject (s938-2),
/// and never a decision a rule of the owning module refuses now (the same
/// [`crate::DecideGuard`]s a person's decision passes, e.g. the employee's statement window of a
/// penalty). A guard that FAILS (database down, a server error) is not a refusal: the error goes back
/// to the caller, so a job retries later instead of handing the step to HR admin for nothing (s567-1).
async fn system_may_decide(
    engine: &Approvals,
    tx: &mut TenantTx,
    of: PathOf<'_>,
    decision: Decision,
    last: bool,
) -> Result<bool, AppError> {
    if decision == Decision::Approve && crate::money::needs_person(of.type_code, of.module) {
        return Ok(false);
    }
    if decision == Decision::Reject && crate::money::person_rejects(of.type_code) {
        return Ok(false);
    }
    module_allows(engine, tx, of, (decision, None), last).await
}

/// Do the owning module's [`crate::DecideGuard`]s let `decider` (`None`: the system) take `decision`
/// now? Refused → `Ok(false)`; a guard that fails (a server error) → `Err` (s567-1).
pub(crate) async fn module_allows(
    engine: &Approvals,
    tx: &mut TenantTx,
    of: PathOf<'_>,
    decision: (Decision, Option<Uuid>),
    last: bool,
) -> Result<bool, AppError> {
    guards_allow(&engine.decide_guards, tx, of, decision, last).await
}

/// [`module_allows`] with the guards alone, for the daily scan, which has no engine.
pub(crate) async fn guards_allow(
    guards: &[std::sync::Arc<dyn crate::DecideGuard>],
    tx: &mut TenantTx,
    of: PathOf<'_>,
    (decision, decider): (Decision, Option<Uuid>),
    last: bool,
) -> Result<bool, AppError> {
    let attempt = crate::DecideAttempt {
        request_type_code: of.type_code,
        module: of.module,
        entity_ref: of.entity_ref,
        decision,
        last_step: last,
        decider,
    };
    match crate::ask_decide_guards(guards, tx, attempt).await {
        Ok(()) => Ok(true),
        Err(error) if error.is_server_error() => Err(error),
        Err(_) => Ok(false),
    }
}

/// The history rows of the steps a walk passed (system rows: no actor).
pub(crate) async fn record_passed(
    tx: &mut TenantTx,
    request_id: Uuid,
    round: i32,
    passed: &[PassedStep],
) -> Result<(), AppError> {
    for (step, event, reason, instead_of) in passed {
        insert_history(
            tx,
            History {
                request_id,
                round,
                step: Some(*step),
                event: *event,
                actor: None,
                on_behalf_of: *instead_of,
                to: None,
                reason: Some(*reason),
                comment: None,
            },
        )
        .await?;
    }
    Ok(())
}

/// The holder a request is written with when the system decides it in the same transaction it
/// enters IN_APPROVAL (T-0236): the row needs one, [`conclude`] clears it before anyone can see it.
pub(crate) fn passing_holder() -> Resolution {
    Resolution {
        assignee: Assignee::Role(OWNER.to_owned()),
        reason: None,
        instead_of: None,
    }
}

/// Ends a request as its last decision does: the status with its event and notices, and for an
/// approval what follows it. What its path does then ([`crate::after_actions`]) is a job of the event.
pub(crate) async fn conclude(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    status: RequestStatus,
    now: DateTime<Utc>,
) -> Result<(), AppError> {
    finish(tx, request, status, now).await?;
    if status == RequestStatus::Approved {
        crate::notices::after_approval(engine, tx, request).await?;
    }
    Ok(())
}

/// HR_ADMIN when it has an eligible member, else OWNER (spec §6 "missing actor → HR_ADMIN").
pub(crate) async fn fallback(
    tx: &mut TenantTx,
    parties: &Parties,
    reason: &'static str,
) -> Result<Resolution, AppError> {
    let role = if has_eligible_member(tx, HR_ADMIN, &parties.excluded()).await? {
        HR_ADMIN
    } else {
        OWNER
    };
    Ok(Resolution {
        assignee: Assignee::Role(role.to_owned()),
        reason: Some(reason),
        instead_of: None,
    })
}

/// Is there an active member holding `role_code` who is not excluded?
pub(crate) async fn has_eligible_member(
    tx: &mut TenantTx,
    role_code: &str,
    excluded: &[Uuid],
) -> Result<bool, AppError> {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM membership_roles mr JOIN user_memberships m \
           ON m.tenant_id = mr.tenant_id AND m.id = mr.membership_id \
         WHERE mr.tenant_id = $1 AND mr.role_code = $2 AND m.status = 'active' AND m.id <> ALL($3))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(role_code)
    .bind(excluded)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find role members"))
}

/// The due time of a step activated at `now` (calendar days; 0 = no timeout).
pub(crate) fn due_at(step: &StepSpec, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    (step.sla_days > 0).then(|| now + TimeDelta::days(i64::from(step.sla_days)))
}

/// Writes the active step of a request that already exists: assignee, activation, due time; then
/// the ESCALATE row of a fallback and the timeout job.
pub(crate) async fn activate(
    tx: &mut TenantTx,
    request: &RequestRow,
    step_no: i32,
    resolution: &Resolution,
    now: DateTime<Utc>,
) -> Result<i32, AppError> {
    let step = usize::try_from(step_no - 1)
        .ok()
        .and_then(|index| request.steps.get(index))
        .ok_or_else(AppError::internal)?;
    let due = due_at(step, now);
    let (member, role) = split(&resolution.assignee);
    let activation: i32 = sqlx::query_scalar(
        "UPDATE approval_requests SET current_step = $3, assignee_membership_id = $4, assignee_role_code = $5, \
         activation = activation + 1, step_due_at = $6 WHERE tenant_id = $1 AND id = $2 RETURNING activation",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request.id)
    .bind(step_no)
    .bind(member)
    .bind(role)
    .bind(due)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("activate step"))?;
    after_activation(
        tx,
        request.id,
        request.round,
        step_no,
        activation,
        resolution,
        due,
    )
    .await?;
    Ok(activation)
}

/// The ESCALATE history row of a fallback and the timeout job of a newly active step.
pub(crate) async fn after_activation(
    tx: &mut TenantTx,
    request_id: Uuid,
    round: i32,
    step_no: i32,
    activation: i32,
    resolution: &Resolution,
    due: Option<DateTime<Utc>>,
) -> Result<(), AppError> {
    if let Some(reason) = resolution.reason {
        insert_history(
            tx,
            History {
                request_id,
                round,
                step: Some(step_no),
                event: HistoryEvent::Escalate,
                actor: None,
                on_behalf_of: resolution.instead_of,
                to: Some(resolution.assignee.clone()),
                reason: Some(reason),
                comment: None,
            },
        )
        .await?;
    }
    if let Some(due) = due {
        jobs::enqueue(
            tx,
            NewJob::new(
                STEP_TIMEOUT,
                json!({"request_id": request_id, "activation": activation}),
            )
            .run_at(due)
            .retry(Retry::UpTo(5)),
        )
        .await
        .map_err(|_| AppError::internal())?;
    }
    // APPROVAL_WAITING for the new assignee(s), in the same transaction (T-0130).
    if let Some(request) = load(tx, request_id, false).await? {
        crate::notices::waiting(tx, &request, activation, &resolution.assignee).await?;
    }
    Ok(())
}

/// Moves to the next step, or approves the request after the last one.
pub(crate) async fn advance(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    now: DateTime<Utc>,
) -> Result<(), AppError> {
    let next = request.current_step.unwrap_or(0) + 1;
    if usize::try_from(next).is_ok_and(|next| next <= request.steps.len()) {
        let parties = parties(
            engine,
            tx,
            request.requester,
            request.subject_ref,
            request.subject_membership,
        )
        .await?;
        let path = first_active(
            engine,
            tx,
            &parties,
            &request.steps,
            next,
            PathOf::of(request),
        )
        .await?;
        record_passed(tx, request.id, request.round, &path.passed).await?;
        match path.landing {
            Landing::Assigned(resolution) => {
                activate(tx, request, path.step_no, &resolution, now).await?;
                Ok(())
            }
            Landing::Decided(status) => conclude(engine, tx, request, status, now).await,
        }
    } else {
        conclude(engine, tx, request, RequestStatus::Approved, now).await
    }
}

/// Ends the active round: APPROVED / REJECTED / RETURNED / CANCELLED, with the outbox event the
/// owning module reacts to (same transaction, spec §12).
pub(crate) async fn finish(
    tx: &mut TenantTx,
    request: &RequestRow,
    status: RequestStatus,
    now: DateTime<Utc>,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE approval_requests SET status = $3, current_step = NULL, assignee_membership_id = NULL, \
         assignee_role_code = NULL, step_due_at = NULL, decided_at = $4, \
         after_actions = CASE WHEN $3 = 'APPROVED' THEN (SELECT NULLIF(c.after_actions, '[]'::jsonb) FROM approval_chains c \
           WHERE c.tenant_id = $1 AND c.id = approval_requests.chain_id) END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request.id)
    .bind(status.db_value())
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("finish request"))?;
    let event: Option<EventType> = match status {
        RequestStatus::Approved => Some(crate::REQUEST_APPROVED),
        RequestStatus::Rejected => Some(crate::REQUEST_REJECTED),
        RequestStatus::Cancelled => Some(crate::REQUEST_CANCELLED),
        RequestStatus::Returned => Some(crate::REQUEST_RETURNED),
        RequestStatus::InApproval => None,
    };
    if let Some(event) = event {
        jobs::publish(
            tx,
            DomainEvent::new(
                event,
                json!({
                    "request_id": request.id,
                    "request_type_code": request.type_code,
                    "module": request.module,
                    "entity_ref": request.entity_ref,
                    "round": request.round,
                }),
            ),
        )
        .await
        .map_err(|_| AppError::internal())?;
    }
    // REQUEST_APPROVED / REQUEST_REJECTED for the requester and the subject (T-0130).
    crate::notices::decided(tx, request, status).await?;
    Ok(())
}

/// One history row.
#[derive(Debug, Clone)]
pub(crate) struct History {
    pub request_id: Uuid,
    pub round: i32,
    pub step: Option<i32>,
    pub event: HistoryEvent,
    /// None = the system.
    pub actor: Option<Uuid>,
    /// The approver somebody else acted for; on a row of the system the chosen person who could not
    /// take the step.
    pub on_behalf_of: Option<Uuid>,
    pub to: Option<Assignee>,
    pub reason: Option<&'static str>,
    pub comment: Option<String>,
}

pub(crate) async fn insert_history(tx: &mut TenantTx, row: History) -> Result<(), AppError> {
    let (to_member, to_role) = row.to.as_ref().map(split).unwrap_or((None, None));
    sqlx::query(
        "INSERT INTO approval_history (tenant_id, request_id, round, step, event, actor_membership_id, \
         on_behalf_of_membership_id, to_membership_id, to_role_code, reason, comment) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(row.request_id)
    .bind(row.round)
    .bind(row.step)
    .bind(row.event.db_value())
    .bind(row.actor)
    .bind(row.on_behalf_of)
    .bind(to_member)
    .bind(to_role)
    .bind(row.reason)
    .bind(row.comment)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("insert history"))?;
    Ok(())
}

pub(crate) fn split(assignee: &Assignee) -> (Option<Uuid>, Option<String>) {
    match assignee {
        Assignee::Member(member) => (Some(*member), None),
        Assignee::Role(code) => (None, Some(code.clone())),
    }
}

/// An active, non-revoked delegation from `from` to `to` covering `date` (Saudi civil date) and the
/// request type (design delta D7).
pub(crate) async fn delegation_covers(
    tx: &mut TenantTx,
    from: Uuid,
    to: Uuid,
    request_type_id: Uuid,
    date: chrono::NaiveDate,
) -> Result<bool, AppError> {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM approval_delegations WHERE tenant_id = $1 AND from_membership_id = $2 \
           AND to_membership_id = $3 AND revoked_at IS NULL AND starts_on <= $5 AND ends_on >= $5 \
           AND (request_type_id IS NULL OR request_type_id = $4))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(to)
    .bind(request_type_id)
    .bind(date)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check delegation"))
}

/// The delegate of `from` today for this type (oldest active delegation first), if any.
pub(crate) async fn active_delegate(
    tx: &mut TenantTx,
    from: Uuid,
    request_type_id: Uuid,
    date: chrono::NaiveDate,
) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar::<_, Uuid>(
        "SELECT d.to_membership_id FROM approval_delegations d JOIN user_memberships m \
           ON m.tenant_id = d.tenant_id AND m.id = d.to_membership_id AND m.status = 'active' \
         WHERE d.tenant_id = $1 AND d.from_membership_id = $2 AND d.revoked_at IS NULL \
           AND d.starts_on <= $4 AND d.ends_on >= $4 AND (d.request_type_id IS NULL OR d.request_type_id = $3) \
         ORDER BY d.created_at, d.id LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(request_type_id)
    .bind(date)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find delegate"))
}
