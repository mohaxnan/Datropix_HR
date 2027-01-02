//! In-app notifications of the engine (card T-0130), written in the transaction of the transition:
//! - APPROVAL_WAITING when a step becomes active: to the assigned person, or to the members holding
//!   the step's role COMPANY-WIDE (a narrower role scope is not resolved here; such members still see
//!   the request in their inbox) — never to the requester or the subject. One per activation.
//! - REQUEST_APPROVED / REQUEST_REJECTED when a round ends that way: to the requester and to the
//!   subject (when he has a user), unless the request type says that he is not told of that outcome. One
//!   per round.
//! - What says "this waits for your decision" ([`ASKING`]) counts as read as soon as it does not: the
//!   step was decided, given away or passed on, or the request ended (T-0230). Before that such a
//!   notice stood on the home page for ever, beside an empty inbox.

use std::collections::HashMap;

use alerts::{EntityType, Notice, NotificationKind, NotificationParams};
use db::TenantTx;
use kernel::AppError;
use serde_json::Value;
use uuid::Uuid;

use crate::engine::{Assignee, RequestRow};
use crate::query_failed;
use crate::requests::RequestStatus;

/// The notices that ask somebody to decide.
const ASKING: [NotificationKind; 3] = [
    NotificationKind::ApprovalWaiting,
    NotificationKind::ApprovalReminder,
    NotificationKind::ApprovalPendingLong,
];

/// The step of `request_id` no longer waits for whoever was asked.
pub(crate) async fn settle(tx: &mut TenantTx, request_id: Uuid) -> Result<(), AppError> {
    alerts::notify::settle(tx, &ASKING, &[request_id]).await?;
    Ok(())
}

/// The daily scan: notices about requests that ended before the engine settled them itself (T-0230).
/// Returns how many it settled; 0 once the old ones are gone.
pub async fn settle_decided(tx: &mut TenantTx) -> Result<u64, AppError> {
    let asked = alerts::notify::unread_about(tx, &ASKING).await?;
    if asked.is_empty() {
        return Ok(0);
    }
    let ended: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM approval_requests WHERE tenant_id = $1 AND id = ANY($2) AND status <> 'IN_APPROVAL'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&asked)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find ended requests"))?;
    alerts::notify::settle(tx, &ASKING, &ended).await
}

/// The employee the request is about: `subject_ref`, unless it is a membership (a request made
/// before the people module, where the subject's membership IS the subject).
pub(crate) fn employee_of(request: &RequestRow) -> Option<Uuid> {
    (request.subject_membership != Some(request.subject_ref)).then_some(request.subject_ref)
}

/// Whom or what a notice names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoticeSubject {
    pub employee_id: Option<Uuid>,
    /// `YYYY-MM`.
    pub period: Option<String>,
    pub legal_entity_id: Option<Uuid>,
}

/// The employee of `request`; for a payroll run (T-0191) its month and legal entity instead: its
/// subject is only the person who sent it, and "payroll for <name>" reads as one person's salary.
/// The entity is the one with the names in the request's facts: a notice stores ids, never a name.
pub(crate) async fn subject_of(
    tx: &mut TenantTx,
    request: &RequestRow,
) -> Result<NoticeSubject, AppError> {
    if !crate::requests::about_a_month(&request.type_code) {
        return Ok(NoticeSubject {
            employee_id: employee_of(request),
            ..NoticeSubject::default()
        });
    }
    let fact = |key: &str| request.facts.get(key).and_then(Value::as_str);
    let names = fact("legal_entity_name_ar").zip(fact("legal_entity_name_en"));
    let legal_entity_id = match names {
        Some((name_ar, name_en)) => tenancy::legal_entities::names(tx)
            .await?
            .into_iter()
            .find(|(_, ar, en)| ar == name_ar && en == name_en)
            .map(|(id, _, _)| id),
        None => None,
    };
    Ok(NoticeSubject {
        employee_id: None,
        period: fact("month")
            .filter(|month| alerts::kinds::is_period(month))
            .map(str::to_owned),
        legal_entity_id,
    })
}

/// The people to tell that `request` waits for them: the assigned person, or the ACTIVE members
/// holding the assigned role company-wide — never the requester or the subject.
pub(crate) async fn approvers(
    tx: &mut TenantTx,
    request: &RequestRow,
    assignee: &Assignee,
) -> Result<Vec<Uuid>, AppError> {
    let mut excluded = vec![request.requester];
    excluded.extend(request.subject_membership);
    let mut members = match assignee {
        Assignee::Member(member) => vec![*member],
        Assignee::Role(code) => role_members(tx, std::slice::from_ref(code))
            .await?
            .remove(code)
            .unwrap_or_default(),
    };
    members.retain(|member| !excluded.contains(member));
    Ok(members)
}

/// The ACTIVE members holding each of the roles `codes` company-wide, by role code.
pub(crate) async fn role_members(
    tx: &mut TenantTx,
    codes: &[String],
) -> Result<HashMap<String, Vec<Uuid>>, AppError> {
    let rows: Vec<(String, Uuid)> = sqlx::query_as(
        "SELECT DISTINCT mr.role_code, mr.membership_id FROM membership_roles mr JOIN user_memberships m \
           ON m.tenant_id = mr.tenant_id AND m.id = mr.membership_id \
         WHERE mr.tenant_id = $1 AND mr.role_code = ANY($2) AND mr.scope = 'ALL' AND m.status = 'active' \
         ORDER BY mr.role_code, mr.membership_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(codes)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the members of roles"))?;
    let mut members: HashMap<String, Vec<Uuid>> = HashMap::new();
    for (code, member) in rows {
        members.entry(code).or_default().push(member);
    }
    Ok(members)
}

/// The step of `request` became active (activation number `activation`) with `assignee`.
pub(crate) async fn waiting(
    tx: &mut TenantTx,
    request: &RequestRow,
    activation: i32,
    assignee: &Assignee,
) -> Result<(), AppError> {
    // Whoever was asked before him is not asked any more.
    settle(tx, request.id).await?;
    let recipients = approvers(tx, request, assignee).await?;
    let subject = subject_of(tx, request).await?;
    let notice = asks(request.id, activation)
        .about(subject.employee_id)
        .with(NotificationParams {
            request_type_code: Some(request.type_code.clone()),
            period: subject.period,
            legal_entity_id: subject.legal_entity_id,
            ..NotificationParams::default()
        });
    alerts::notify(tx, &notice, &recipients).await?;
    Ok(())
}

/// The notice that asks for a decision at `activation`, one per person.
fn asks(request_id: Uuid, activation: i32) -> Notice {
    Notice::new(
        NotificationKind::ApprovalWaiting,
        EntityType::ApprovalRequest,
        request_id,
    )
    .once_per(activation.to_string())
}

/// Was `member` told that the last activation of `request` waits for him ([`waiting`])? A stand-in and the holder of a role for a part
/// of the company get no notice, so they do not count.
pub(crate) async fn was_asked(
    tx: &mut TenantTx,
    request: &RequestRow,
    member: Uuid,
) -> Result<bool, AppError> {
    alerts::notify::was_told(tx, &asks(request.id, request.activation), member).await
}

/// The employees behind a step that was taken over; none when the user has no employee record.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct StepTakenBy {
    pub actor: Option<Uuid>,
    /// Who got the step; none when it was decided.
    pub given_to: Option<Uuid>,
}

/// Tells `recipient` that the step was taken over (T-0206): `code` = HANDED_OVER, or what was decided in
/// the approver's place, and by whom as far as `who` says. The reason stands on the request.
pub(crate) async fn step_taken(
    tx: &mut TenantTx,
    request: &RequestRow,
    recipient: Uuid,
    code: &'static str,
    who: StepTakenBy,
) -> Result<(), AppError> {
    let subject = subject_of(tx, request).await?;
    let notice = Notice::new(
        NotificationKind::ApprovalStepTaken,
        EntityType::ApprovalRequest,
        request.id,
    )
    .about(subject.employee_id)
    .with(NotificationParams {
        request_type_code: Some(request.type_code.clone()),
        decision: Some(code.to_owned()),
        period: subject.period,
        legal_entity_id: subject.legal_entity_id,
        actor_employee_id: who.actor,
        given_to_employee_id: who.given_to,
        ..NotificationParams::default()
    })
    .once_per(request.activation.to_string());
    alerts::notify(tx, &notice, &[recipient]).await?;
    Ok(())
}

/// Tells the notice of [`decided`] apart from those of other rounds.
pub(crate) fn of_round(request: &RequestRow) -> String {
    request.round.to_string()
}

/// The same for the notice of [`after_approval`].
pub(crate) fn of_type_targets(request: &RequestRow) -> String {
    format!("after-{}", request.round)
}

/// May the person `request` is about know of it?
pub(crate) fn may_know(request: &RequestRow) -> bool {
    crate::kinds::subject_told(&request.type_code)
}

/// Does the type of `request` tell the person it is about of this outcome? A kind he must not know of
/// (`subject_told`) never does, whatever the company set.
async fn tells_subject(
    tx: &mut TenantTx,
    request: &RequestRow,
    status: RequestStatus,
) -> Result<bool, AppError> {
    if !may_know(request) {
        return Ok(false);
    }
    let told = crate::config::find_type(tx, request.request_type_id)
        .await?
        .map(|request_type| request_type.after_approval)
        .unwrap_or_default();
    Ok(if status == RequestStatus::Approved {
        told.notify_subject_on_approve
    } else {
        told.notify_subject_on_reject
    })
}

/// The round of `request` ended with `status`.
pub(crate) async fn decided(
    tx: &mut TenantTx,
    request: &RequestRow,
    status: RequestStatus,
) -> Result<(), AppError> {
    settle(tx, request.id).await?;
    let kind = match status {
        RequestStatus::Approved => NotificationKind::RequestApproved,
        RequestStatus::Rejected => NotificationKind::RequestRejected,
        RequestStatus::Returned | RequestStatus::Cancelled | RequestStatus::InApproval => {
            return Ok(());
        }
    };
    let mut recipients = vec![request.requester];
    if let Some(subject) = request.subject_membership
        && subject != request.requester
        && tells_subject(tx, request, status).await?
    {
        recipients.push(subject);
    }
    let subject = subject_of(tx, request).await?;
    let notice = Notice::new(kind, EntityType::ApprovalRequest, request.id)
        .about(subject.employee_id)
        .with(NotificationParams {
            request_type_code: Some(request.type_code.clone()),
            period: subject.period,
            legal_entity_id: subject.legal_entity_id,
            ..NotificationParams::default()
        })
        .once_per(of_round(request));
    alerts::notify(tx, &notice, &recipients).await?;
    Ok(())
}

/// The type's extra notify targets after the final approval (T-0147 §3.5): the subject's direct
/// manager, role members (company-wide) and named people. The notice carries the type code and the
/// request id only — never answers — and names no employee (the recipient may not be in reach of
/// the subject). The requester and the subject are told by [`decided`]; a subject whom the type does not
/// tell still gets this one when he is named here himself, except of a kind he must not know of.
pub(crate) async fn after_approval(
    engine: &crate::Approvals,
    tx: &mut TenantTx,
    request: &RequestRow,
) -> Result<(), AppError> {
    let Some(request_type) = crate::config::find_type(tx, request.request_type_id).await? else {
        return Ok(());
    };
    let targets = request_type.after_approval;
    let mut recipients: Vec<Uuid> = targets.notify_membership_ids.clone();
    if targets.notify_manager_on_approve
        && let Some(manager) = engine
            .org
            .subject(tx, request.subject_ref)
            .await?
            .and_then(|subject| subject.managers.first().copied())
    {
        recipients.push(manager);
    }
    if !targets.notify_role_codes.is_empty() {
        let members: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT mr.membership_id FROM membership_roles mr JOIN user_memberships m \
               ON m.tenant_id = mr.tenant_id AND m.id = mr.membership_id \
             WHERE mr.tenant_id = $1 AND mr.role_code = ANY($2) AND mr.scope = 'ALL' AND m.status = 'active'",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&targets.notify_role_codes)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("find role members to notify"))?;
        recipients.extend(members);
    }
    // Who already has his own notice, or must not know of the request.
    let leave_out_subject = targets.notify_subject_on_approve || !may_know(request);
    recipients.retain(|member| {
        *member != request.requester
            && !(leave_out_subject && Some(*member) == request.subject_membership)
    });
    recipients.sort_unstable();
    recipients.dedup();
    if recipients.is_empty() {
        return Ok(());
    }
    let notice = Notice::new(
        NotificationKind::RequestApproved,
        EntityType::ApprovalRequest,
        request.id,
    )
    .with(NotificationParams {
        request_type_code: Some(request.type_code.clone()),
        ..NotificationParams::default()
    })
    .once_per(of_type_targets(request));
    alerts::notify(tx, &notice, &recipients).await?;
    Ok(())
}
