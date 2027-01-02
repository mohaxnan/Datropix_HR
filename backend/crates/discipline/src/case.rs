//! The employee side of a violation case (card T-0142; Labour Law Arts. 71–72, saudi-labor-rules
//! R-DP-03 / R-DP-06):
//! - the charge is notified in-app when HR records the violation ([`notify_charge`]), or, when the company chose so, HR gets a
//!   task to tell him and says so ([`tell`], T-0327): his days to answer start then, no approval comes before, and until then he
//!   finds nothing of it anywhere ([`crate::violations::kept_from`]);
//! - the employee submits ONE written statement while the violation is PENDING_APPROVAL
//!   ([`submit_statement`]); while his statement window is open and no statement came, the penalty
//!   cannot be approved ([`StatementWindowGuard`], an approvals decide guard; rejecting stays
//!   possible), so silence never blocks the decision for longer than the window;
//! - he acknowledges the notified decision ([`acknowledge`]);
//! - one timeline of the case for HR ([`timeline`]) and for the employee himself ([`timeline_own`]),
//!   never with the investigation notes.
//!
//! Employee endpoints read ONLY the caller's own violations he was told of (404 for anyone else's) and need
//! `discipline.violation.read` at any scope (every default role). Every write is audited without
//! its text.

use std::sync::Arc;

use access::Caller;
use approvals::requests::RequestStatus;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use db::TenantTx;
use jobs::{DomainEvent, EventType};
use kernel::{AppError, CivilDate, Clock, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::objections::{self, ObjectionStatus};
use crate::violations::{
    DISCOVERY_WINDOW_DAYS, MyViolation, OpenedCase, Violation, ViolationStatus, forbid_own_record,
    forbid_self_read, forbid_untold, hide_own_notes, kept_from, load, notified_instant,
};
use crate::{
    APPROVAL_TYPE_CODE, Discipline, VIOLATION_READ, VIOLATION_RECORD, conflict, deadlines,
    field_error, query_failed, require_on_employee,
};

pub const STATEMENT_SUBMITTED: Action = Action::new("discipline.violation.statement");
pub const DECISION_ACKNOWLEDGED: Action = Action::new("discipline.violation.acknowledge");
pub const EMPLOYEE_TOLD: Action = Action::new("discipline.violation.tell");
/// Detail code (field `request_id`, 409): the employee's statement window is still open.
pub const STATEMENT_WINDOW_OPEN: &str = "STATEMENT_WINDOW_OPEN";
/// Detail code (field `request_id`, 409): approving after the Art. 69 time limit (`decision_due_on`).
pub const DECISION_TOO_LATE: &str = "DECISION_TOO_LATE";
/// Detail code (field `request_id`, 409): HR has still to tell the employee of the violation (T-0327).
pub const EMPLOYEE_NOT_TOLD: &str = "EMPLOYEE_NOT_TOLD";
const MAX_TEXT: usize = 4000;
/// A violation nobody has the task to tell him of is warned about again in this many last days.
const LAST_DAYS_TO_TELL: i64 = 7;
/// The state change of a record, as the task engine reads it (`tasks::engine::RECORD_STATE_CHANGED`).
const RECORD_STATE_CHANGED: EventType = EventType::from_static("record.state_changed");
/// What a violation says to the task engine: HR has to tell him, he was told, nobody has to any more.
const TO_TELL: &str = "TO_TELL";
const TOLD: &str = "TOLD";
const NOT_TO_TELL: &str = "NOT_TO_TELL";

/// The employee's written statement on a recorded violation.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct StatementInput {
    /// 1–4000 characters.
    pub text: String,
}

/// One step of a violation case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ViolationEventKind {
    Recorded,
    ChargeNotified,
    StatementSubmitted,
    Decided,
    DecisionNotified,
    Acknowledged,
    ObjectionSubmitted,
    ObjectionWithdrawn,
    ObjectionUnanswered,
    ObjectionAnswered,
    Exempted,
    /// It no longer counts as an earlier violation (T-0327); nobody did it, the day came.
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationEvent {
    pub kind: ViolationEventKind,
    pub at: Timestamp,
    /// DECIDED: APPROVED / REJECTED / CANCELLED; OBJECTION_ANSWERED: ACCEPTED / AMENDED / REJECTED.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub outcome: Option<String>,
    /// STATEMENT_SUBMITTED / OBJECTION_SUBMITTED: the employee's text; OBJECTION_ANSWERED: the
    /// company's answer; EXEMPTED: the reason, null for the employee himself.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub text: Option<String>,
    /// Who did it (a membership of this company); `null` for the system (notices, the daily scan) and
    /// for DECIDED (the deciders are in the approvals request history).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub actor_membership_id: Option<Uuid>,
}

/// The case of one violation, oldest event first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationTimeline {
    pub violation_id: Uuid,
    pub employee_id: Uuid,
    pub status: ViolationStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub statement_due_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub objection_deadline: Option<CivilDate>,
    /// The company's answer deadline of the objection, if any.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub answer_due_on: Option<CivilDate>,
    pub events: Vec<ViolationEvent>,
}

// --- notification -------------------------------------------------------------------------------

/// VIOLATION_RECORDED to the employee's own user (when he has one), in the recording transaction:
/// kind + violation id + the last day of his statement window. No text, name or amount.
pub(crate) async fn notify_charge(
    tx: &mut TenantTx,
    violation_id: Uuid,
    employee_id: Uuid,
    statement_due_on: NaiveDate,
) -> Result<(), AppError> {
    let memberships = people::directory::memberships_of(tx, &[employee_id]).await?;
    let Some(membership) = memberships.get(&employee_id) else {
        return Ok(());
    };
    let notice = alerts::Notice::new(
        alerts::NotificationKind::ViolationRecorded,
        alerts::EntityType::Violation,
        violation_id,
    )
    .about(Some(employee_id))
    .with(alerts::NotificationParams {
        due_date: Some(CivilDate::from_naive(statement_due_on)),
        ..alerts::NotificationParams::default()
    });
    alerts::notify(tx, &notice, &[*membership]).await?;
    Ok(())
}

/// Lets the employee know of the violation `opened`: the system tells him, or HR gets a task to do it and he hears nothing from the
/// system. In the recording transaction; for a report that is after its approval (T-0299), so he never learns of one that waits.
pub(crate) async fn charge(
    tx: &mut TenantTx,
    opened: &OpenedCase,
    employee: &people::directory::EmployeeFacts,
) -> Result<(), AppError> {
    if opened.tell_by_task {
        let entity = Some(employee.legal_entity_id);
        announce(tx, opened.id, employee.id, entity, TO_TELL).await
    } else {
        notify_charge(tx, opened.id, employee.id, opened.statement_due_on).await
    }
}

/// Tells the task engine about the telling of a violation. Ids and codes only.
async fn announce(
    tx: &mut TenantTx,
    violation: Uuid,
    employee: Uuid,
    legal_entity: Option<Uuid>,
    state: &str,
) -> Result<(), AppError> {
    let payload = json!({
        "record_type": "VIOLATION", "record_id": violation, "state": state, "cancelled": state == NOT_TO_TELL,
        "employee_id": employee, "legal_entity_id": legal_entity,
    });
    jobs::publish(tx, DomainEvent::new(RECORD_STATE_CHANGED, payload))
        .await
        .map_err(|_| AppError::internal())?;
    Ok(())
}

/// The violation was decided before HR told him: the task to do it ends, and he never hears of it.
pub(crate) async fn end_telling(
    tx: &mut TenantTx,
    violation: Uuid,
    employee: Uuid,
) -> Result<(), AppError> {
    announce(tx, violation, employee, None, NOT_TO_TELL).await
}

/// Has HR still to tell the employee of `violation`? For the task engine: an event may be handled after he was told or after the
/// decision. The row stays locked for the caller's transaction, so a telling or a decision comes after it and closes the task.
pub async fn waits_for_telling(tx: &mut TenantTx, violation: Uuid) -> Result<bool, AppError> {
    let waits: Option<bool> = sqlx::query_scalar(
        "SELECT status = 'PENDING_APPROVAL' AND tell_by_task AND told_at IS NULL FROM discipline_violations \
         WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(violation)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read whether he was told"))?;
    Ok(waits.unwrap_or(false))
}

/// No task to tell the employee of `violation` could be opened, because nobody but himself would get it: the log says so, and whoever
/// may record on him gets a notice ([`warn_untold`]). For the task engine, in its transaction. No permission check.
pub async fn nobody_to_tell(
    tx: &mut TenantTx,
    violation: Uuid,
    today: NaiveDate,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE discipline_violations SET nobody_to_tell = true \
         WHERE tenant_id = $1 AND id = $2 AND tell_by_task AND told_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(violation)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("say that nobody can tell him"))?;
    warn_untold(tx, Some(violation), today).await?;
    Ok(())
}

/// VIOLATION_NOT_TOLD about the violations nobody has the task to tell him of (`only` = that one): to whoever may record on the
/// employee, never to himself, while he can still be charged (Labour Law Art. 69). Once at the start and once in the last
/// [`LAST_DAYS_TO_TELL`] days; who got the right since then hears of it too. Also for the daily scan. Returns how many violations and
/// how many new notices.
pub async fn warn_untold(
    tx: &mut TenantTx,
    only: Option<Uuid>,
    today: NaiveDate,
) -> Result<(usize, u64), AppError> {
    let waiting: Vec<(Uuid, Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT id, employee_id, discovered_on FROM discipline_violations \
         WHERE tenant_id = $1 AND nobody_to_tell AND told_at IS NULL AND status = 'PENDING_APPROVAL' \
           AND ($2::uuid IS NULL OR id = $2) AND discovered_on >= $3 ORDER BY id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(only)
    .bind(today - Duration::days(DISCOVERY_WINDOW_DAYS))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find who was not told"))?;
    if waiting.is_empty() {
        return Ok((0, 0));
    }
    let recorders = alerts::recipients::Holders::of(tx, VIOLATION_RECORD).await?;
    let mut created = 0;
    for (violation, employee, discovered_on) in &waiting {
        let Some(subject) = people::directory::subject_of_employee(tx, *employee).await? else {
            continue;
        };
        let mut to = recorders.covering(&subject);
        to.retain(|member| Some(*member) != subject.membership_id);
        let last = *discovered_on + Duration::days(DISCOVERY_WINDOW_DAYS);
        let round = if (last - today).num_days() <= LAST_DAYS_TO_TELL {
            "last-days"
        } else {
            "start"
        };
        let notice = alerts::Notice::new(
            alerts::NotificationKind::ViolationNotTold,
            alerts::EntityType::Violation,
            *violation,
        )
        .about(Some(*employee))
        .with(alerts::NotificationParams {
            due_date: Some(CivilDate::from_naive(last)),
            ..alerts::NotificationParams::default()
        })
        .once_per(round);
        created += alerts::notify(tx, &notice, &to).await?;
    }
    Ok((waiting.len(), created))
}

/// Is `today` within the 30 days after the company learned of it, in which he can be charged (Labour Law Art. 69)? The 30th day counts.
fn chargeable(violation: &Violation, today: NaiveDate) -> bool {
    today <= violation.discovered_on.as_naive() + Duration::days(DISCOVERY_WINDOW_DAYS)
}

/// May `caller` say `today` that the employee was told of `violation`?
pub(crate) async fn may_tell(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    violation: &Violation,
    today: NaiveDate,
) -> Result<bool, AppError> {
    if !violation.untold()
        || violation.status != ViolationStatus::PendingApproval
        || !chargeable(violation, today)
    {
        return Ok(false);
    }
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    Ok(own != Some(violation.employee_id)
        && crate::holds_on(tx, caller, VIOLATION_RECORD, violation.employee_id).await?)
}

/// Needs `discipline.violation.record` on the employee, never about oneself (400 `employee_id` OWN_VIOLATION_RECORD). HR says that
/// the employee was told of the violation today: his days to answer start, he finds it, and the task of HR closes. 409 `status` NOT_TOLD_BY_HR
/// (the system told him), VIOLATION_NOT_PENDING; `told_at` ALREADY_TOLD; `discovered_on` DISCOVERED_OVER_30_DAYS_AGO (Labour Law
/// Art. 69: he cannot be charged any more). 404 for the employee himself. Audited.
pub async fn tell(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<Violation, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, VIOLATION_RECORD).await?;
    let found = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    forbid_untold(&mut tx, caller, &found).await?;
    require_on_employee(&mut tx, caller, VIOLATION_RECORD, found.employee_id).await?;
    forbid_own_record(&mut tx, caller, found.employee_id).await?;
    lock_violation(&mut tx, id).await?;
    let found = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    if !found.tell_by_task {
        return Err(conflict(
            "The system told the employee of this violation.",
            "status",
            "NOT_TOLD_BY_HR",
        ));
    }
    if found.told_at.is_some() {
        return Err(conflict(
            "The employee was told already.",
            "told_at",
            "ALREADY_TOLD",
        ));
    }
    if found.status != ViolationStatus::PendingApproval {
        return Err(conflict(
            "The violation is already decided.",
            "status",
            "VIOLATION_NOT_PENDING",
        ));
    }
    let today = module.today();
    if !chargeable(&found, today) {
        return Err(conflict(
            "More than 30 days passed since the company learned of it (Labour Law Art. 69).",
            "discovered_on",
            "DISCOVERED_OVER_30_DAYS_AGO",
        ));
    }
    // The request first: this waits for a decision that is being written, and one that is there ends the violation as soon as its job
    // ran.
    if let Some(request) = found.approval_request_id {
        approvals::requests::subject_was_told(&mut tx, request).await?;
        let status = approvals::requests::status_of(&mut tx, request).await?;
        if !matches!(
            status,
            Some(RequestStatus::InApproval | RequestStatus::Returned)
        ) {
            return Err(conflict(
                "The violation is already decided.",
                "status",
                "VIOLATION_NOT_PENDING",
            ));
        }
    }
    let me = caller.principal.membership_id;
    let due = told(&mut tx, &found, me, today).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: EMPLOYEE_TOLD,
            entity_type: "discipline_violation",
            entity_id: Some(id),
            before: None,
            after: Some(json!({ "told": true, "statement_due_on": due })),
        },
    )
    .await?;
    let mut updated = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    hide_own_notes(&mut tx, caller, std::slice::from_mut(&mut updated)).await?;
    tx.commit().await?;
    Ok(updated)
}

/// He knows of `violation` since now: writes it with his last day to answer, which it returns, and closes the task. The row is locked and he was not told before.
async fn told(
    tx: &mut TenantTx,
    violation: &Violation,
    by: Uuid,
    today: NaiveDate,
) -> Result<NaiveDate, AppError> {
    let window = tenancy::current_settings(tx)
        .await?
        .discipline_statement_window_days;
    let due = deadlines::statement_due_on(today, window);
    sqlx::query(
        "UPDATE discipline_violations SET told_at = now(), told_by_membership_id = $3, statement_due_on = $4 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(violation.id)
    .bind(by)
    .bind(due)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("save that he was told"))?;
    announce(tx, violation.id, violation.employee_id, None, TOLD).await?;
    Ok(due)
}

// --- the caller's own violation -----------------------------------------------------------------

/// The caller's own employee record (`None` when his membership is not linked).
pub(crate) async fn own_employee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
) -> Result<Option<Uuid>, AppError> {
    caller.grants(tx, VIOLATION_READ).await?;
    people::directory::employee_of_membership(tx, caller.principal.membership_id).await
}

/// Violation `id` when it is the caller's own and he was told of it; 404 otherwise (never a hint that it exists).
pub(crate) async fn own_violation(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<Violation, AppError> {
    let own = own_employee(tx, caller)
        .await?
        .ok_or_else(AppError::not_found)?;
    let found = load(tx, id).await?.ok_or_else(AppError::not_found)?;
    if found.employee_id != own || kept_from(&found, Some(own)) {
        return Err(AppError::not_found());
    }
    Ok(found)
}

/// Needs `discipline.violation.read` (any scope). One of the caller's own violations.
pub async fn get_own(
    module: &Discipline,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<MyViolation, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let found = own_violation(&mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(found.into())
}

fn checked_text(text: &str, field: &str, max: usize) -> Result<String, AppError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(crate::invalid(field, "REQUIRED"));
    }
    if text.chars().count() > max {
        return Err(crate::invalid(field, "TOO_LONG"));
    }
    Ok(text.to_owned())
}

pub(crate) fn checked_long_text(text: &str, field: &str) -> Result<String, AppError> {
    checked_text(text, field, MAX_TEXT)
}

pub(crate) fn checked_reason(text: &str, field: &str) -> Result<String, AppError> {
    checked_text(text, field, 2000)
}

/// Locks the violation row (statements and objections of one violation are serialised).
pub(crate) async fn lock_violation(tx: &mut TenantTx, id: Uuid) -> Result<(), AppError> {
    sqlx::query("SELECT id FROM discipline_violations WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock violation"))?;
    Ok(())
}

/// Needs `discipline.violation.read` (any scope); the caller's own violation only (404). The
/// written statement, once, while the violation is PENDING_APPROVAL (409 `status:
/// VIOLATION_NOT_PENDING`; 409 `text: STATEMENT_ALREADY_SUBMITTED`; 422 text REQUIRED / TOO_LONG).
/// It may come after the window too, as long as nobody decided yet. Audited without the text.
pub async fn submit_statement(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &StatementInput,
) -> Result<MyViolation, AppError> {
    let text = checked_long_text(&input.text, "text")?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    own_violation(&mut tx, caller, id).await?;
    lock_violation(&mut tx, id).await?;
    let found = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    if found.status != ViolationStatus::PendingApproval {
        return Err(conflict(
            "The violation is already decided.",
            "status",
            "VIOLATION_NOT_PENDING",
        ));
    }
    if found.statement.is_some() {
        return Err(conflict(
            "The statement was already submitted.",
            "text",
            "STATEMENT_ALREADY_SUBMITTED",
        ));
    }
    sqlx::query(
        "INSERT INTO discipline_violation_responses (tenant_id, violation_id, employee_id, statement, statement_at) \
         VALUES ($1, $2, $3, $4, now()) \
         ON CONFLICT (tenant_id, violation_id) DO UPDATE SET statement = EXCLUDED.statement, \
             statement_at = EXCLUDED.statement_at \
         WHERE discipline_violation_responses.statement IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(found.employee_id)
    .bind(&text)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("save statement"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: STATEMENT_SUBMITTED,
            entity_type: "discipline_violation",
            entity_id: Some(id),
            before: None,
            after: Some(json!({ "statement_submitted": true, "chars": text.chars().count() })),
        },
    )
    .await?;
    let updated = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(updated.into())
}

/// Needs `discipline.violation.read` (any scope); the caller's own violation only (404). He
/// confirms he read the APPROVED decision (409 `status: NOT_APPROVED` otherwise). Repeating it
/// changes nothing. Audited once.
pub async fn acknowledge(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<MyViolation, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    own_violation(&mut tx, caller, id).await?;
    lock_violation(&mut tx, id).await?;
    let found = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    if found.status != ViolationStatus::Approved {
        return Err(conflict(
            "Only an approved decision can be acknowledged.",
            "status",
            "NOT_APPROVED",
        ));
    }
    if found.acknowledged_at.is_some() {
        tx.commit().await?;
        return Ok(found.into());
    }
    sqlx::query(
        "INSERT INTO discipline_violation_responses (tenant_id, violation_id, employee_id, acknowledged_at) \
         VALUES ($1, $2, $3, now()) \
         ON CONFLICT (tenant_id, violation_id) DO UPDATE SET acknowledged_at = EXCLUDED.acknowledged_at \
         WHERE discipline_violation_responses.acknowledged_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(found.employee_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("save acknowledgement"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: DECISION_ACKNOWLEDGED,
            entity_type: "discipline_violation",
            entity_id: Some(id),
            before: None,
            after: Some(json!({ "acknowledged": true })),
        },
    )
    .await?;
    let updated = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(updated.into())
}

// --- timeline -----------------------------------------------------------------------------------

/// Needs `discipline.violation.read` on the violation's employee (one's own also needs
/// `discipline.violation.record` on oneself, as for the HR violation views). 404 unknown, and for one's own before one was told.
pub async fn timeline(
    module: &Discipline,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<ViolationTimeline, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, VIOLATION_READ).await?;
    let found = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    forbid_untold(&mut tx, caller, &found).await?;
    require_on_employee(&mut tx, caller, VIOLATION_READ, found.employee_id).await?;
    forbid_self_read(&mut tx, caller, found.employee_id).await?;
    let own =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id).await?;
    let own = own == Some(found.employee_id);
    let built = build(&mut tx, &found, own, module.today()).await?;
    tx.commit().await?;
    Ok(built)
}

/// Needs `discipline.violation.read` (any scope); the caller's own violation only (404).
pub async fn timeline_own(
    module: &Discipline,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<ViolationTimeline, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let found = own_violation(&mut tx, caller, id).await?;
    let built = build(&mut tx, &found, true, module.today()).await?;
    tx.commit().await?;
    Ok(built)
}

fn event(kind: ViolationEventKind, at: Timestamp) -> ViolationEvent {
    ViolationEvent {
        kind,
        at,
        outcome: None,
        text: None,
        actor_membership_id: None,
    }
}

fn by(actor: Option<Uuid>, event: ViolationEvent) -> ViolationEvent {
    ViolationEvent {
        actor_membership_id: actor,
        ..event
    }
}

/// The events of one violation, from its rows (no investigation notes, ever). `own`: read by the employee himself.
async fn build(
    tx: &mut TenantTx,
    v: &Violation,
    own: bool,
    today: NaiveDate,
) -> Result<ViolationTimeline, AppError> {
    let recorder = objections::recorder_of(tx, v.id).await?;
    let employee = people::directory::memberships_of(tx, &[v.employee_id])
        .await?
        .get(&v.employee_id)
        .copied();
    let mut events = vec![by(
        recorder,
        event(ViolationEventKind::Recorded, v.created_at),
    )];
    if v.tell_by_task {
        if let Some(at) = v.told_at {
            let by_whom: Option<Uuid> = sqlx::query_scalar(
                "SELECT told_by_membership_id FROM discipline_violations WHERE tenant_id = $1 AND id = $2",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(v.id)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("find who told him"))?;
            events.push(by(by_whom, event(ViolationEventKind::ChargeNotified, at)));
        }
    } else if v.statement_due_on.is_some() {
        events.push(event(ViolationEventKind::ChargeNotified, v.created_at));
    }
    if let Some(at) = v.statement_submitted_at {
        events.push(by(
            employee,
            ViolationEvent {
                text: v.statement.clone(),
                ..event(ViolationEventKind::StatementSubmitted, at)
            },
        ));
    }
    if let Some(at) = v.decided_at {
        events.push(ViolationEvent {
            outcome: Some(v.status.db_value().to_owned()),
            ..event(ViolationEventKind::Decided, at)
        });
    }
    if let Some(at) = notified_instant(v) {
        events.push(event(
            ViolationEventKind::DecisionNotified,
            Timestamp::from_datetime(at),
        ));
    }
    if let Some(at) = v.acknowledged_at {
        events.push(by(employee, event(ViolationEventKind::Acknowledged, at)));
    }
    let objection = objections::of_violation(tx, v.id).await?;
    if let Some(o) = &objection {
        events.push(by(
            Some(o.filed_by),
            ViolationEvent {
                text: Some(o.text.clone()),
                ..event(ViolationEventKind::ObjectionSubmitted, o.submitted_at)
            },
        ));
        if let Some(at) = o.withdrawn_at {
            events.push(by(
                Some(o.filed_by),
                event(ViolationEventKind::ObjectionWithdrawn, at),
            ));
        }
        if let Some(at) = o.unanswered_at {
            events.push(event(ViolationEventKind::ObjectionUnanswered, at));
        }
        if let Some(at) = o.decided_at {
            events.push(by(
                o.decided_by,
                ViolationEvent {
                    outcome: Some(o.status.db_value().to_owned()),
                    text: o.decision_reason.clone(),
                    ..event(ViolationEventKind::ObjectionAnswered, at)
                },
            ));
        }
    }
    if let Some(x) = crate::exemptions::of_violation(tx, v.id).await? {
        events.push(by(
            (!own).then_some(x.by),
            ViolationEvent {
                text: x.reason.filter(|_| !own),
                ..event(ViolationEventKind::Exempted, x.exempted_at)
            },
        ));
    }
    if let Some(last) = v.expires_on.map(|day| day.as_naive())
        && last < today
    {
        // The first instant of the next day in Riyadh, which is 3 hours ahead of UTC all year.
        let at = (last + Duration::days(1))
            .and_time(NaiveTime::MIN)
            .and_utc()
            - Duration::hours(3);
        events.push(event(
            ViolationEventKind::Expired,
            Timestamp::from_datetime(at),
        ));
    }
    // Oldest first; same instant: the case order of the kinds.
    events.sort_by_key(|e| (e.at.as_datetime(), e.kind));
    Ok(ViolationTimeline {
        violation_id: v.id,
        employee_id: v.employee_id,
        status: v.status,
        statement_due_on: v.statement_due_on,
        objection_deadline: v.objection_deadline,
        answer_due_on: objection
            .as_ref()
            .filter(|o| o.status != ObjectionStatus::Withdrawn)
            .map(|o| o.answer_due_on),
        events,
    })
}

// --- the approve guard --------------------------------------------------------------------------

/// The approvals decide guard of discipline: APPROVE of a `discipline_penalty` request is refused
/// (409 `request_id: STATEMENT_WINDOW_OPEN`) while the employee's statement window is open
/// (today ≤ `statement_due_on`, Asia/Riyadh) and he has not submitted his statement, and while HR has still to tell him of the
/// violation ([`EMPLOYEE_NOT_TOLD`], T-0327). REJECT and
/// RETURN are never refused; violations recorded before T-0142 have no window.
pub struct StatementWindowGuard {
    pub clock: Arc<dyn Clock>,
}

impl approvals::DecideGuard for StatementWindowGuard {
    fn check<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        attempt: approvals::DecideAttempt<'a>,
    ) -> approvals::GuardFuture<'a> {
        Box::pin(async move {
            if let (
                crate::reports::APPROVAL_TYPE_CODE,
                approvals::requests::Decision::Approve,
                Some(report),
            ) = (
                attempt.request_type_code,
                attempt.decision,
                attempt.entity_ref,
            ) {
                let today = approvals::saudi_date(self.clock.now());
                return crate::reports::check_approval(tx, report, today).await;
            }
            let (APPROVAL_TYPE_CODE, approvals::requests::Decision::Approve, Some(violation)) = (
                attempt.request_type_code,
                attempt.decision,
                attempt.entity_ref,
            ) else {
                return Ok(());
            };
            type Row = (Option<NaiveDate>, Option<DateTime<Utc>>, bool);
            let row: Option<Row> = sqlx::query_as(
                "SELECT v.statement_due_on, r.statement_at, v.tell_by_task AND v.told_at IS NULL FROM discipline_violations v \
                 LEFT JOIN discipline_violation_responses r ON r.tenant_id = v.tenant_id AND r.violation_id = v.id \
                 WHERE v.tenant_id = $1 AND v.id = $2",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(violation)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("read statement window"))?;
            let today = approvals::saudi_date(self.clock.now());
            let Some((Some(due), statement_at, untold)) = row else {
                return Ok(());
            };
            if untold {
                return Err(refuse(
                    "The employee was not told of this violation yet.",
                    EMPLOYEE_NOT_TOLD,
                ));
            }
            if statement_at.is_none() && today <= due {
                return Err(refuse(
                    "The employee's statement window is still open.",
                    STATEMENT_WINDOW_OPEN,
                ));
            }
            let last = crate::deadlines::decision_due_on(
                due,
                statement_at.map(crate::deadlines::riyadh_day),
            );
            if today > last {
                return Err(refuse(
                    "The time limit to impose this penalty has passed (Labour Law Art. 69).",
                    DECISION_TOO_LATE,
                ));
            }
            Ok(())
        })
    }
}

fn refuse(message: &str, code: &str) -> AppError {
    AppError {
        code: kernel::ErrorCode::Conflict,
        message: message.to_owned(),
        details: vec![field_error("request_id", code)],
    }
}
