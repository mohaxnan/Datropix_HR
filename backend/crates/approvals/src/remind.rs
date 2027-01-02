//! Reminding the approver (card T-0206, slice 2): one APPROVAL_REMINDER notice to whoever a request
//! waits for now.
//!
//! - By a press ([`remind`]): whoever sent the request (T-0298), or reads it under `approvals.request.read`.
//! - By itself ([`before_limit`]): the daily scan, the company's number of days before the time limit of
//!   the step (`approvals.remind_before_days`, 0 = off), once per approver.
//!
//! At most one a day for a request (Saudi days), whichever of the two it was and whoever pressed: the
//! notices already written are the record. A reminder changes nothing on the request; it is a REMIND line
//! of its history on the step that waits, with whoever pressed (nobody: the scan) (T-0236).

use std::collections::HashMap;
use std::sync::Arc;

use access::{Caller, Subject};
use alerts::{EntityType, Notice, NotificationKind, NotificationParams};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Days, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, Timestamp};
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::engine::{self, Assignee, History, RequestRow, request_columns};
use crate::org::OrgDirectory;
use crate::requests::{HistoryEvent, RequestStatus, subject_target, untold_subject};
use crate::{
    Approvals, DecideGuard, REQUEST_READ, day_start, field_error, query_failed,
    require_module_access, saudi_date,
};

pub const REQUEST_REMINDED: Action = Action::new("approvals.request.remind");

/// The largest `pending_days` a notice holds.
const MAX_PENDING_DAYS: i64 = 36_600;

/// A reminder that was sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequestReminder {
    pub request_id: Uuid,
    pub sent_at: Timestamp,
    /// How many people were told: 1 for a person, more when the request waits for a role.
    pub recipient_count: i64,
}

/// Tells whoever request `id` waits for, now. Whoever sent the request needs no permission (T-0298). Anybody else:
/// 403 without `approvals.request.read`, 404 when the request is out of its reach or unknown (the two are not told apart). 409 `status` NOT_WAITING; `reminder`
/// ALREADY_SENT_TODAY; `assignee` NOBODY_TO_REMIND (nobody, or only the caller himself). Audited.
pub async fn remind(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<RequestReminder, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    require_module_access(&mut tx, caller).await?;
    // The lock: two presses at once, the second sees the notice of the first; and no decision between.
    let found = engine::load(&mut tx, id, true).await?;
    let me = caller.principal.membership_id;
    let request = match found {
        Some(request) if request.requester == me => request,
        // The right is asked before anything is said about the request: 403 tells nobody whether it exists.
        found => {
            let grants = caller.grants(&mut tx, REQUEST_READ).await?;
            let request = found.ok_or_else(AppError::not_found)?;
            let target = subject_target(engine, &mut tx, &request).await?;
            if !grants.covers(&caller.principal, &target)
                || untold_subject(engine, &mut tx, &request, me).await?
            {
                return Err(AppError::not_found());
            }
            request
        }
    };
    let sent = match press_on(engine, &mut tx, me, &request).await? {
        Pressed::Sent(sent) => sent,
        Pressed::AlreadyToday => return Err(already_sent()),
        Pressed::NotWaiting => {
            return Err(refused(
                "status",
                "NOT_WAITING",
                "This request waits for nobody.",
            ));
        }
        Pressed::Nobody => {
            return Err(refused(
                "assignee",
                "NOBODY_TO_REMIND",
                "There is nobody else to remind about this request.",
            ));
        }
    };
    let recipient_count = i64::try_from(sent).unwrap_or(i64::MAX);
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: REQUEST_REMINDED,
            entity_type: "approval_request",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "round": request.round, "step": request.current_step, "recipient_count": recipient_count,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(RequestReminder {
        request_id: id,
        sent_at: Timestamp::from(engine.now()),
        recipient_count,
    })
}

/// What a press did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pressed {
    /// So many people were told.
    Sent(u64),
    /// Somebody, or the scan, reminded about it today (Saudi time).
    AlreadyToday,
    /// Nobody decides it, or only the one who presses.
    Nobody,
    /// It is decided, returned or unknown.
    NotWaiting,
}

/// The press of `member` on request `id` in the transaction of the module that owns its record, which checked his
/// right, writes the audit row and commits (T-0278: payroll, for the attendance sheet a chain reviews). The rules,
/// the notice and the history line are those of [`remind`].
pub async fn press(
    engine: &Approvals,
    tx: &mut TenantTx,
    member: Uuid,
    id: Uuid,
) -> Result<Pressed, AppError> {
    match engine::load(tx, id, true).await? {
        Some(request) => press_on(engine, tx, member, &request).await,
        None => Ok(Pressed::NotWaiting),
    }
}

/// `request` is locked by the caller.
async fn press_on(
    engine: &Approvals,
    tx: &mut TenantTx,
    member: Uuid,
    request: &RequestRow,
) -> Result<Pressed, AppError> {
    let now = engine.now();
    let Some(assignee) = waiting_for(request) else {
        return Ok(Pressed::NotWaiting);
    };
    let last = last_sent(tx, &[request.id]).await?;
    if last
        .get(&request.id)
        .is_some_and(|at| saudi_date(*at) == saudi_date(now))
    {
        return Ok(Pressed::AlreadyToday);
    }
    let (guards, org) = (&engine.decide_guards, engine.org.as_ref());
    let mut recipients = able(guards, tx, org, request, assignee, now).await?;
    recipients.retain(|recipient| *recipient != member);
    if recipients.is_empty() {
        return Ok(Pressed::Nobody);
    }
    let key = saudi_date(now).to_string();
    let sent = tell(tx, request, now, key, &recipients).await?;
    if sent == 0 {
        return Ok(Pressed::AlreadyToday);
    }
    engine::insert_history(tx, line(request, Some(member))).await?;
    Ok(Pressed::Sent(sent))
}

/// Who may decide request `id` now (whom [`press`] tells, the one who presses included), by id; none when it is
/// decided, returned or unknown. No permission check.
pub async fn who_decides(
    engine: &Approvals,
    tx: &mut TenantTx,
    id: Uuid,
) -> Result<Vec<Uuid>, AppError> {
    let Some(request) = engine::load(tx, id, false).await? else {
        return Ok(Vec::new());
    };
    match waiting_for(&request) {
        Some(assignee) => {
            let (guards, org) = (&engine.decide_guards, engine.org.as_ref());
            able(guards, tx, org, &request, assignee, engine.now()).await
        }
        None => Ok(Vec::new()),
    }
}

/// What [`before_limit`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reminded {
    pub requests: usize,
    /// New notices.
    pub notices: u64,
}

/// Reminds about every request whose step reaches its time limit within `days` days (Saudi days, today
/// counts as 0). Not on the day the step reached its approver, not twice for one approver, not when a
/// reminder was sent today. For the daily scan: no permission check, the caller commits. `guards`: of the modules that let some
/// people approve and not others.
pub async fn before_limit(
    tx: &mut TenantTx,
    org: &dyn OrgDirectory,
    guards: &[Arc<dyn DecideGuard>],
    now: DateTime<Utc>,
    days: u16,
) -> Result<Reminded, AppError> {
    let mut done = Reminded::default();
    if days == 0 {
        return Ok(done);
    }
    let today = saudi_date(now);
    let until = today
        .checked_add_days(Days::new(u64::from(days) + 1))
        .ok_or_else(AppError::internal)?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        request_columns!(),
        " FROM approval_requests r JOIN approval_request_types t \
            ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
          WHERE r.tenant_id = $1 AND r.status = 'IN_APPROVAL' \
            AND r.step_due_at > $2 AND r.step_due_at < $3 \
            AND NOT EXISTS (SELECT 1 FROM approval_history h WHERE h.tenant_id = r.tenant_id \
                  AND h.request_id = r.id AND h.occurred_at >= $4) \
          ORDER BY r.step_due_at, r.id LIMIT 1000"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(now)
    .bind(day_start(until))
    .bind(day_start(today))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list requests near their limit"))?;
    let requests = rows
        .iter()
        .map(engine::to_row)
        .collect::<Result<Vec<_>, _>>()?;
    let ids: Vec<Uuid> = requests.iter().map(|request| request.id).collect();
    let sent = last_sent(tx, &ids).await?;
    for request in &requests {
        let told_today = sent
            .get(&request.id)
            .is_some_and(|at| saudi_date(*at) == today);
        let Some(assignee) = waiting_for(request).filter(|_| !told_today) else {
            continue;
        };
        let recipients = able(guards, tx, org, request, assignee, now).await?;
        let key = format!("limit.{}", request.activation);
        let notices = tell(tx, request, now, key, &recipients).await?;
        if notices > 0 {
            engine::insert_history(tx, line(request, None)).await?;
            done.requests += 1;
            done.notices += notices;
        }
    }
    Ok(done)
}

/// When the last reminder about each of `ids` was sent; those without one are left out.
pub(crate) async fn last_sent(
    tx: &mut TenantTx,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, DateTime<Utc>>, AppError> {
    alerts::notify::last_sent(tx, NotificationKind::ApprovalReminder, ids).await
}

/// Can `member` press "remind" now, as far as the request itself says: it waits, for somebody else, and
/// no reminder went out today. A role may still turn out to have nobody else in it.
pub(crate) fn may_remind(
    waits: bool,
    assignee: Option<Uuid>,
    last_sent: Option<DateTime<Utc>>,
    member: Uuid,
    today: NaiveDate,
) -> bool {
    waits && assignee != Some(member) && last_sent.is_none_or(|at| saudi_date(at) != today)
}

fn waiting_for(request: &RequestRow) -> Option<&Assignee> {
    request
        .assignee
        .as_ref()
        .filter(|_| request.status == RequestStatus::InApproval)
}

fn refused(field: &str, code: &str, message: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: message.to_owned(),
        details: vec![field_error(field, code)],
    }
}

fn already_sent() -> AppError {
    refused(
        "reminder",
        "ALREADY_SENT_TODAY",
        "A reminder about this request was already sent today.",
    )
}

/// Whom to remind: those of [`deciders`] whom the owning module lets approve it (q1092-3). Everybody when it lets none of them: they can
/// still reject it or send it back, and a request without anybody to remind would wait for ever.
async fn able(
    guards: &[Arc<dyn DecideGuard>],
    tx: &mut TenantTx,
    org: &dyn OrgDirectory,
    request: &RequestRow,
    assignee: &Assignee,
    now: DateTime<Utc>,
) -> Result<Vec<Uuid>, AppError> {
    let all = deciders(tx, org, request, assignee, now).await?;
    let free = crate::stand_in::free_to_approve(guards, tx, request, &all).await?;
    Ok(if free.is_empty() { all } else { free })
}

/// Everybody who may decide `request` now, as `requests::decide` judges it: the assigned person and his
/// delegate of today, or the active members of the role whose scope covers the subject. Never the
/// requester or the subject.
pub(crate) async fn deciders(
    tx: &mut TenantTx,
    org: &dyn OrgDirectory,
    request: &RequestRow,
    assignee: &Assignee,
    now: DateTime<Utc>,
) -> Result<Vec<Uuid>, AppError> {
    let mut found = match assignee {
        Assignee::Member(member) => {
            let mut people = Vec::new();
            if crate::org::is_active_member(tx, *member).await? {
                people.push(*member);
            }
            people.extend(
                engine::active_delegate(tx, *member, request.request_type_id, saudi_date(now))
                    .await?,
            );
            people
        }
        Assignee::Role(code) => {
            let subject = org.subject(tx, request.subject_ref).await?;
            role_members(tx, code, subject.as_ref()).await?
        }
    };
    found.retain(|member| {
        *member != request.requester && Some(*member) != request.subject_membership
    });
    Ok(found)
}

/// The active members holding `code` with a scope covering `subject` (the rule of `requests::decide`).
async fn role_members(
    tx: &mut TenantTx,
    code: &str,
    subject: Option<&Subject>,
) -> Result<Vec<Uuid>, AppError> {
    let managers: &[Uuid] = subject
        .map(|subject| subject.managers.as_slice())
        .unwrap_or_default();
    sqlx::query_scalar(
        "SELECT DISTINCT m.id FROM membership_roles mr JOIN user_memberships m \
           ON m.tenant_id = mr.tenant_id AND m.id = mr.membership_id AND m.status = 'active' \
         WHERE mr.tenant_id = $1 AND mr.role_code = $2 \
           AND (mr.scope = 'ALL' OR (mr.scope = 'LEGAL_ENTITY' AND mr.scope_legal_entity_id = $3) \
                OR (mr.scope = 'TEAM' AND m.id = ANY($4)))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(subject.and_then(|subject| subject.legal_entity_id))
    .bind(managers)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find role members to remind"))
}

/// The history line of a reminder; `actor` none = the scan. It names no recipient: who holds the step is
/// already in the history, and a delegate or the members of a role are nobody else's business.
fn line(request: &RequestRow, actor: Option<Uuid>) -> History {
    History {
        request_id: request.id,
        round: request.round,
        step: request.current_step,
        event: HistoryEvent::Remind,
        actor,
        on_behalf_of: None,
        to: None,
        reason: None,
        comment: None,
    }
}

/// Writes the notice; the number of people who got it.
async fn tell(
    tx: &mut TenantTx,
    request: &RequestRow,
    now: DateTime<Utc>,
    key: String,
    recipients: &[Uuid],
) -> Result<u64, AppError> {
    let subject = crate::notices::subject_of(tx, request).await?;
    let waited = (saudi_date(now) - saudi_date(request.submitted_at)).num_days();
    let notice = Notice::new(
        NotificationKind::ApprovalReminder,
        EntityType::ApprovalRequest,
        request.id,
    )
    .about(subject.employee_id)
    .with(NotificationParams {
        request_type_code: Some(request.type_code.clone()),
        period: subject.period,
        legal_entity_id: subject.legal_entity_id,
        due_date: request
            .step_due_at
            .map(|due| CivilDate::from_naive(saudi_date(due))),
        pending_days: i32::try_from(waited.clamp(0, MAX_PENDING_DAYS)).ok(),
        ..NotificationParams::default()
    })
    .once_per(key);
    alerts::notify(tx, &notice, recipients).await
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn one_reminder_a_saudi_day() {
        let (me, other) = (Uuid::now_v7(), Uuid::now_v7());
        let today = NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        // 20:59 and 21:00 UTC are two Saudi days.
        let at = |hour, minute| Utc.with_ymd_and_hms(2026, 12, 15, hour, minute, 0).single();
        assert!(may_remind(true, Some(other), None, me, today));
        assert!(may_remind(true, None, at(20, 59), me, today));
        assert!(!may_remind(true, None, at(21, 0), me, today));
        assert!(!may_remind(true, Some(me), None, me, today));
        assert!(!may_remind(false, None, None, me, today));
    }
}
