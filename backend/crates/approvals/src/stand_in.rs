//! The approver is away and delegated nothing (card T-0206, slice 3): somebody with
//! `approvals.request.act_for` gives this one step to another person ([`hand_over`]) or decides it in
//! the approver's place ([`decide_for`]), with a reason. The history row names both people, the approver
//! is told, and the audit event holds both with the reason.
//!
//! What it never allows ([`may_take_step`], and again when the person who was given the step decides):
//! - a request he sent or that is about him;
//! - a second step of the same round: one he approved already, or a later one that only he could decide.
//!   Giving a step to somebody of one's own choice counts like deciding it, so the one who gives it away
//!   is asked the same questions;
//! - what the owning module forbids ([`crate::StandInGuard`]: whoever prepared a payroll run).
//!
//! A step that waits for a role is taken over only while one person alone could decide it, or nobody:
//! with two, the other one decides.

use std::sync::Arc;

use access::{Caller, Target};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::engine::{self, Assignee, History, RequestRow};
use crate::requests::{
    ApprovalRequest, Decision, HistoryEvent, RequestStatus, conclude, named, subject_target,
};
use crate::{
    Approvals, DecideAttempt, DecideGuard, REQUEST_ACT_FOR, StandInAttempt, conflict, field_error,
    query_failed, require_module_access,
};

pub const STEP_HANDED_OVER: Action = Action::new("approvals.request.hand_over");
pub const DECIDED_FOR: Action = Action::new("approvals.request.decide_for");

/// `approval_history.reason` of the two acts.
pub(crate) const HANDED_OVER: &str = "handed_over";
pub(crate) const IN_PLACE: &str = "in_place";

const REASON_CHARS: std::ops::RangeInclusive<usize> = 10..=500;

/// Give the waiting step to somebody else.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct HandOverInput {
    /// Who decides this step instead: an active member, not the approver himself and not you.
    pub to_membership_id: Uuid,
    /// The request's `activation` you saw; a different current value → 409.
    pub activation: i32,
    /// 10 to 500 characters. Everybody who may open the request reads it.
    pub reason: String,
}

/// Decide the waiting step in the approver's place.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct DecideForInput {
    pub decision: Decision,
    /// The request's `activation` you saw; a different current value → 409.
    pub activation: i32,
    /// 10 to 500 characters. Everybody who may open the request reads it.
    pub reason: String,
}

/// Gives the active step to `input.to_membership_id`: he alone (or his own delegate) decides it, with a
/// new time limit. 403 without `approvals.request.act_for`, 404 out of its reach. The codes of a refusal
/// are in the contract (`handOverRequestStep`).
pub async fn hand_over(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &HandOverInput,
) -> Result<ApprovalRequest, AppError> {
    let reason = reason_of(&input.reason)?;
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (request, approver) = open(engine, &mut tx, caller, id, input.activation).await?;
    // He chooses who decides, so he counts as if he decided himself.
    may_take_step(
        engine,
        &mut tx,
        &request,
        caller.principal.membership_id,
        CALLER,
    )
    .await?;
    let to = input.to_membership_id;
    let invalid = |code: &str| AppError::validation(vec![field_error("to_membership_id", code)]);
    if to == caller.principal.membership_id {
        return Err(invalid("YOURSELF"));
    }
    if Some(to) == approver {
        return Err(invalid("SAME_PERSON"));
    }
    if !crate::org::is_active_member(&mut tx, to).await? {
        return Err(invalid("NOT_FOUND"));
    }
    // Without a role he would be refused at the door of every approvals page.
    let able = access::permission_holders(&mut tx, crate::TYPE_READ).await?;
    if !able.iter().any(|(holder, _)| holder.membership_id == to) {
        return Err(invalid("CANNOT_DECIDE"));
    }
    may_take_step(engine, &mut tx, &request, to, MEMBER).await?;
    let row = history(
        &request,
        HistoryEvent::Delegate,
        caller,
        approver,
        HANDED_OVER,
        reason,
    );
    crate::timeout::reassign(&mut tx, &request, Assignee::Member(to), engine.now(), row).await?;
    record(
        &mut tx,
        caller,
        meta,
        STEP_HANDED_OVER,
        &request,
        json!({
            "step": request.current_step, "from_membership_id": approver, "to_membership_id": to,
            "reason": reason,
        }),
    )
    .await?;
    let acted = Acted {
        by: caller.principal.membership_id,
        given_to: Some(to),
        code: "HANDED_OVER",
    };
    tell(engine, &mut tx, &request, approver, &acted).await?;
    answer(engine, tx, caller, id).await
}

/// Decides the active step in the approver's place; everything after it goes on as after his own
/// decision. Rights and refusals as [`hand_over`].
pub async fn decide_for(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &DecideForInput,
) -> Result<ApprovalRequest, AppError> {
    let reason = reason_of(&input.reason)?;
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (request, approver) = open(engine, &mut tx, caller, id, input.activation).await?;
    may_take_step(
        engine,
        &mut tx,
        &request,
        caller.principal.membership_id,
        MEMBER,
    )
    .await?;
    let (event, code) = match input.decision {
        Decision::Approve => (HistoryEvent::Approve, "APPROVED"),
        Decision::Reject => (HistoryEvent::Reject, "REJECTED"),
        Decision::Return => (HistoryEvent::Return, "RETURNED"),
    };
    let row = history(&request, event, caller, approver, IN_PLACE, reason);
    conclude(engine, &mut tx, &request, input.decision, row).await?;
    record(
        &mut tx,
        caller,
        meta,
        DECIDED_FOR,
        &request,
        json!({
            "step": request.current_step, "decision": event.db_value(),
            "on_behalf_of_membership_id": approver, "reason": reason,
        }),
    )
    .await?;
    let acted = Acted {
        by: caller.principal.membership_id,
        given_to: None,
        code,
    };
    tell(engine, &mut tx, &request, approver, &acted).await?;
    answer(engine, tx, caller, id).await
}

/// Before `member` approves a step in the ordinary way: refused when that would undo what
/// [`may_take_step`] promised. Only rounds in which a step was taken over are looked at; a path that
/// itself names one person twice stays as it was. Whoever gave another step of the round away approves
/// none, and nobody approves one for him (`on_behalf_of`).
pub(crate) async fn check_ordinary_approval(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    member: Uuid,
    on_behalf_of: Option<Uuid>,
) -> Result<(), AppError> {
    let sides: Vec<Uuid> = [Some(member), on_behalf_of].into_iter().flatten().collect();
    let (taken, twice): (bool, bool) = sqlx::query_as(
        "WITH taken AS (SELECT DISTINCT step FROM approval_history \
              WHERE tenant_id = $1 AND request_id = $2 AND round = $3 AND reason = ANY($6)) \
         SELECT EXISTS (SELECT 1 FROM taken WHERE step = $4), \
                EXISTS (SELECT 1 FROM approval_history h WHERE h.tenant_id = $1 AND h.request_id = $2 \
                  AND h.round = $3 AND h.step <> $4 \
                  AND ((h.event = 'APPROVE' AND h.actor_membership_id = $5 \
                        AND EXISTS (SELECT 1 FROM taken WHERE step IN (h.step, $4))) \
                       OR (h.reason = $7 AND h.actor_membership_id = ANY($8))))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request.id)
    .bind(request.round)
    .bind(request.current_step)
    .bind(member)
    .bind([HANDED_OVER, IN_PLACE].as_slice())
    .bind(HANDED_OVER)
    .bind(&sides)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check steps taken over"))?;
    if twice {
        return Err(decides_twice(MEMBER));
    }
    if taken {
        ask_module(engine, tx, request, member).await?;
    }
    Ok(())
}

// --- the rules ------------------------------------------------------------------------------------

/// The request, locked and waiting at `activation`, and its approver: the assigned person, or the only
/// one who can approve for the role (none: nobody can).
async fn open(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
    activation: i32,
) -> Result<(RequestRow, Option<Uuid>), AppError> {
    require_module_access(tx, caller).await?;
    let grants = caller.grants(tx, REQUEST_ACT_FOR).await?;
    let request = engine::load(tx, id, true)
        .await?
        .ok_or_else(AppError::not_found)?;
    let target = subject_target(engine, tx, &request).await?;
    if !grants.covers(&caller.principal, &target) {
        return Err(AppError::not_found());
    }
    let me = caller.principal.membership_id;
    if request.requester != me && crate::requests::untold_subject(engine, tx, &request, me).await? {
        return Err(AppError::not_found());
    }
    if is_party(engine, tx, &request, me).await? {
        return Err(AppError {
            code: ErrorCode::Forbidden,
            message: "You cannot act on a request of your own.".to_owned(),
            details: vec![field_error("member", "OWN_REQUEST")],
        });
    }
    let Some(assignee) = request
        .assignee
        .as_ref()
        .filter(|_| request.status == RequestStatus::InApproval)
    else {
        return Err(conflict(
            "This request is no longer waiting for a decision.",
        ));
    };
    if request.activation != activation {
        return Err(conflict(
            "This request changed since you opened it. Reload it.",
        ));
    }
    let (approver, for_him) = match assignee {
        Assignee::Member(member) => {
            let free = able_to_approve(engine, tx, &request, &[*member]).await?;
            (Some(*member), !free.is_empty())
        }
        Assignee::Role(_) => {
            let deciders =
                crate::remind::deciders(tx, engine.org.as_ref(), &request, assignee, engine.now())
                    .await?;
            let free = able_to_approve(engine, tx, &request, &deciders).await?;
            if free.len() > 1 {
                return Err(refused(
                    "assignee",
                    "SEVERAL_APPROVERS",
                    "More than one person can decide this step: another one of them decides.",
                ));
            }
            // One of several may still approve it: it waits for him alone, and he can be away (q1109-5). None of several: as if there
            // were nobody, or the request would wait for ever (q1076-2).
            match (free.as_slice(), deciders.as_slice()) {
                ([only], _) => (Some(*only), true),
                (_, [only]) => (Some(*only), false),
                _ => (None, false),
            }
        }
    };
    if approver == Some(me) && for_him {
        return Err(refused(
            "assignee",
            "WAITS_FOR_YOU",
            "This step waits for you: decide it yourself or delegate.",
        ));
    }
    Ok((request, approver))
}

/// The field of a refusal: the person who would decide, or the caller who gives the step away.
const MEMBER: &str = "member";
const CALLER: &str = "caller";

/// May `member` decide the active step of `request` although the path does not name him, or choose who
/// does? A refusal names `field`.
async fn may_take_step(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    member: Uuid,
    field: &str,
) -> Result<(), AppError> {
    if is_party(engine, tx, request, member).await? {
        return Err(refused(
            field,
            "OWN_REQUEST",
            "This person sent the request or it is about him.",
        ));
    }
    let acted: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM approval_history WHERE tenant_id = $1 AND request_id = $2 \
           AND round = $3 AND actor_membership_id = $4 \
           AND (event = 'APPROVE' OR (reason = $5 AND step <> $6)))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request.id)
    .bind(request.round)
    .bind(member)
    .bind(HANDED_OVER)
    .bind(request.current_step)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check earlier steps"))?;
    if acted {
        return Err(decides_twice(field));
    }
    if alone_in_a_later_step(engine, tx, request, member).await? {
        return Err(refused(
            field,
            "LATER_STEP",
            "This person decides a later step of the same request.",
        ));
    }
    ask_module(engine, tx, request, member)
        .await
        .map_err(|mut error| {
            for detail in &mut error.details {
                if detail.field == MEMBER {
                    field.clone_into(&mut detail.field);
                }
            }
            error
        })
}

/// What was done with the approver's step.
struct Acted {
    by: Uuid,
    given_to: Option<Uuid>,
    /// HANDED_OVER, or what was decided.
    code: &'static str,
}

/// Tells the approver, with the names of who acted and who got the step (he reads both on the request),
/// and whoever he delegated to for today, who could have decided too, without them: he may no longer
/// open the request. Not the delegate who acted, got the step or is a party of the request.
async fn tell(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    approver: Option<Uuid>,
    acted: &Acted,
) -> Result<(), AppError> {
    let Some(approver) = approver else {
        return Ok(());
    };
    let mut people = vec![acted.by];
    people.extend(acted.given_to);
    let names = engine.org.names(tx, &people).await?;
    let employee = |member: Uuid| names.get(&member).map(|person| person.id);
    let who = crate::notices::StepTakenBy {
        actor: employee(acted.by),
        given_to: acted.given_to.and_then(employee),
    };
    crate::notices::step_taken(tx, request, approver, acted.code, who).await?;
    let today = crate::saudi_date(engine.now());
    let delegate = engine::active_delegate(tx, approver, request.request_type_id, today).await?;
    if let Some(delegate) = delegate
        && !people.contains(&delegate)
        && !is_party(engine, tx, request, delegate).await?
    {
        let nobody = crate::notices::StepTakenBy::default();
        crate::notices::step_taken(tx, request, delegate, acted.code, nobody).await?;
    }
    Ok(())
}

/// Is there a later step that nobody but `member` could decide, as people and roles are today?
async fn alone_in_a_later_step(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    member: Uuid,
) -> Result<bool, AppError> {
    let parties = engine::parties(
        engine,
        tx,
        request.requester,
        request.subject_ref,
        request.subject_membership,
    )
    .await?;
    let done = usize::try_from(request.current_step.unwrap_or(0)).unwrap_or(0);
    let count = request.steps.len();
    for (index, step) in request.steps.iter().enumerate().skip(done) {
        let resolution = engine::resolve(engine, tx, &parties, step).await?;
        if engine::skip_reason(step, &resolution, index + 1 >= count).is_some() {
            continue;
        }
        let alone = match &resolution.assignee {
            Assignee::Member(later) => *later == member,
            role => {
                let deciders =
                    crate::remind::deciders(tx, engine.org.as_ref(), request, role, engine.now())
                        .await?;
                !deciders.is_empty() && deciders.iter().all(|one| *one == member)
            }
        };
        if alone {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The requester, the subject as stored, or the subject as linked today.
async fn is_party(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    member: Uuid,
) -> Result<bool, AppError> {
    if request.requester == member || request.subject_membership == Some(member) {
        return Ok(true);
    }
    let Target::Subject(subject) = subject_target(engine, tx, request).await? else {
        return Ok(false);
    };
    Ok(subject.membership_id == Some(member))
}

/// Those of `deciders` whom the owning module lets approve the active step. Everybody when it lets nobody approve now: its reason is
/// then not the person.
pub(crate) async fn free_to_approve(
    guards: &[Arc<dyn DecideGuard>],
    tx: &mut TenantTx,
    request: &RequestRow,
    deciders: &[Uuid],
) -> Result<Vec<Uuid>, AppError> {
    let last = usize::try_from(request.current_step.unwrap_or(0))
        .is_ok_and(|step| step >= request.steps.len());
    let of = || engine::PathOf::of(request);
    let approve = |who| (Decision::Approve, who);
    if !engine::guards_allow(guards, tx, of(), approve(None), last).await? {
        return Ok(deciders.to_vec());
    }
    let mut free = Vec::new();
    for decider in deciders {
        if engine::guards_allow(guards, tx, of(), approve(Some(*decider)), last).await? {
            free.push(*decider);
        }
    }
    Ok(free)
}

/// Those of `deciders` whose approval the decision itself would take: [`free_to_approve`], and nobody who decided or gave away another
/// step ([`check_ordinary_approval`]). Otherwise two people could each be sent to the other, and none of them may (q1109-2).
async fn able_to_approve(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    deciders: &[Uuid],
) -> Result<Vec<Uuid>, AppError> {
    let mut able = Vec::new();
    for decider in free_to_approve(&engine.decide_guards, tx, request, deciders).await? {
        let on_behalf_of = on_behalf_of(request, decider);
        match check_ordinary_approval(engine, tx, request, decider, on_behalf_of).await {
            Ok(()) => able.push(decider),
            Err(error) if error.is_server_error() => return Err(error),
            Err(_) => {}
        }
    }
    Ok(able)
}

/// Whose delegate `member` is when he decides the active step: the person it waits for, if that is somebody else.
fn on_behalf_of(request: &RequestRow, member: Uuid) -> Option<Uuid> {
    match request.assignee {
        Some(Assignee::Member(assigned)) if assigned != member => Some(assigned),
        _ => None,
    }
}

/// Does request `id` wait for people of whom the owning module lets none approve? No permission check, for that module: it warns. The
/// step then goes on when somebody else gets it or decides it ([`hand_over`], [`decide_for`]).
pub async fn nobody_may_approve(
    engine: &Approvals,
    tx: &mut TenantTx,
    id: Uuid,
) -> Result<bool, AppError> {
    let Some(request) = engine::load(tx, id, false).await? else {
        return Ok(false);
    };
    let Some(assignee) = request
        .assignee
        .as_ref()
        .filter(|_| request.status == RequestStatus::InApproval)
    else {
        return Ok(false);
    };
    let org = engine.org.as_ref();
    let deciders = crate::remind::deciders(tx, org, &request, assignee, engine.now()).await?;
    let free = able_to_approve(engine, tx, &request, &deciders).await?;
    Ok(!deciders.is_empty() && free.is_empty())
}

/// How a step goes on that you may not approve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApproveNext {
    /// Somebody else it waits for can approve it.
    AnotherApprover,
    /// Nobody it waits for can: whoever holds `approvals.request.act_for` gives it to another person or decides it in their place.
    HandOver,
    /// Nobody can approve it now, whoever he is: first what the reason names has to change.
    ReasonFirst,
}

/// Why you may not approve the step that waits for you: what the decision APPROVE would answer with 409 (q1092-3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ApproveRefusal {
    pub field: String,
    /// E.g. PREPARED_THE_SETTLEMENT, DECIDES_TWICE, STATEMENT_WINDOW_OPEN. An unknown one: show `message`.
    pub code: String,
    /// In English, for whoever does not know `code`.
    pub message: String,
    pub next: ApproveNext,
}

/// Why `member`, for whom `request` waits, may not approve it now; `None` when he may. Asks what the decision asks, and changes nothing.
/// `listed`: for one of many requests, where only the modules' rules about people are asked.
pub(crate) async fn approve_refusal(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    member: Uuid,
    listed: bool,
) -> Result<Option<ApproveRefusal>, AppError> {
    let Some(assignee) = request
        .assignee
        .as_ref()
        .filter(|_| request.status == RequestStatus::InApproval)
    else {
        return Ok(None);
    };
    let guards: Vec<Arc<dyn DecideGuard>> = engine
        .decide_guards
        .iter()
        .filter(|guard| !listed || guard.judges_people())
        .cloned()
        .collect();
    let last_step = usize::try_from(request.current_step.unwrap_or(0))
        .is_ok_and(|step| step >= request.steps.len());
    let mut asked = Ok(());
    if !listed {
        let on_behalf_of = on_behalf_of(request, member);
        asked = check_ordinary_approval(engine, tx, request, member, on_behalf_of).await;
    }
    if asked.is_ok() {
        let attempt = DecideAttempt {
            request_type_code: &request.type_code,
            module: request.module.as_deref(),
            entity_ref: request.entity_ref,
            decision: Decision::Approve,
            last_step,
            decider: Some(member),
        };
        asked = crate::ask_decide_guards(&guards, tx, attempt).await;
    }
    let error = match asked {
        Ok(()) => return Ok(None),
        Err(error) if error.is_server_error() => return Err(error),
        Err(error) => error,
    };
    let system = (Decision::Approve, None);
    let of = engine::PathOf::of(request);
    let next = if engine::guards_allow(&guards, tx, of, system, last_step).await? {
        let org = engine.org.as_ref();
        let deciders = crate::remind::deciders(tx, org, request, assignee, engine.now()).await?;
        let free = able_to_approve(engine, tx, request, &deciders).await?;
        if free.iter().any(|decider| *decider != member) {
            ApproveNext::AnotherApprover
        } else {
            ApproveNext::HandOver
        }
    } else {
        ApproveNext::ReasonFirst
    };
    let (field, code) = error.details.into_iter().next().map_or_else(
        || ("request_id".to_owned(), "NOT_ALLOWED".to_owned()),
        |detail| (detail.field, detail.code),
    );
    Ok(Some(ApproveRefusal {
        field,
        code,
        message: error.message,
        next,
    }))
}

/// Does the owning module let `member` take a step of `request` over?
pub(crate) async fn module_lets_take(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    member: Uuid,
) -> Result<bool, AppError> {
    match ask_module(engine, tx, request, member).await {
        Ok(()) => Ok(true),
        Err(error) if error.is_server_error() => Err(error),
        Err(_) => Ok(false),
    }
}

async fn ask_module(
    engine: &Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
    member: Uuid,
) -> Result<(), AppError> {
    engine
        .check_stand_in(
            tx,
            StandInAttempt {
                request_type_code: &request.type_code,
                entity_ref: request.entity_ref,
                membership_id: member,
            },
        )
        .await
}

// --- helpers --------------------------------------------------------------------------------------

fn reason_of(reason: &str) -> Result<&str, AppError> {
    let reason = reason.trim();
    if REASON_CHARS.contains(&reason.chars().count()) {
        Ok(reason)
    } else {
        Err(AppError::validation(vec![field_error("reason", "LENGTH")]))
    }
}

pub(crate) fn refused(field: &str, code: &str, message: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: message.to_owned(),
        details: vec![field_error(field, code)],
    }
}

fn decides_twice(field: &str) -> AppError {
    refused(
        field,
        "DECIDES_TWICE",
        "This person already approved another step of this request or gave it away.",
    )
}

fn history(
    request: &RequestRow,
    event: HistoryEvent,
    caller: &Caller<'_>,
    approver: Option<Uuid>,
    code: &'static str,
    reason: &str,
) -> History {
    History {
        request_id: request.id,
        round: request.round,
        step: request.current_step,
        event,
        actor: Some(caller.principal.membership_id),
        on_behalf_of: approver,
        to: None,
        reason: Some(code),
        comment: Some(reason.to_owned()),
    }
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    request: &RequestRow,
    after: serde_json::Value,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "approval_request",
            entity_id: Some(request.id),
            before: None,
            after: Some(after),
        },
    )
    .await
    .map(|_| ())
}

async fn answer(
    engine: &Approvals,
    mut tx: TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<ApprovalRequest, AppError> {
    let after = engine::load(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::internal)?;
    let view = named(engine, &mut tx, caller, &after).await?;
    tx.commit().await?;
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_is_a_sentence() {
        assert_eq!(reason_of("  On leave abroad ").unwrap(), "On leave abroad");
        for bad in ["", "away", "         x         "] {
            assert!(reason_of(bad).is_err(), "{bad}");
        }
        assert!(reason_of(&"x".repeat(501)).is_err());
    }
}
