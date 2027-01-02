//! The employee side of a violation case (card T-0142; Labour Law Arts. 71–72, saudi-labor-rules
//! R-DP-03 / R-DP-06):
//! - the charge is notified in-app when HR records the violation ([`notify_charge`]);
//! - the employee submits ONE written statement while the violation is PENDING_APPROVAL
//!   ([`submit_statement`]); while his statement window is open and no statement came, the penalty
//!   cannot be approved ([`StatementWindowGuard`], an approvals decide guard; rejecting stays
//!   possible), so silence never blocks the decision for longer than the window;
//! - he acknowledges the notified decision ([`acknowledge`]);
//! - one timeline of the case for HR ([`timeline`]) and for the employee himself ([`timeline_own`]),
//!   never with the investigation notes.
//!
//! Employee endpoints read ONLY the caller's own violations (404 for anyone else's) and need
//! `discipline.violation.read` at any scope (every default role). Every write is audited without
//! its text.

use std::sync::Arc;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Clock, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::objections::{self, ObjectionStatus};
use crate::violations::{
    MyViolation, Violation, ViolationStatus, forbid_self_read, load, notified_instant,
};
use crate::{
    APPROVAL_TYPE_CODE, Discipline, VIOLATION_READ, conflict, field_error, query_failed,
    require_on_employee,
};

pub const STATEMENT_SUBMITTED: Action = Action::new("discipline.violation.statement");
pub const DECISION_ACKNOWLEDGED: Action = Action::new("discipline.violation.acknowledge");
/// Detail code (field `request_id`, 409): the employee's statement window is still open.
pub const STATEMENT_WINDOW_OPEN: &str = "STATEMENT_WINDOW_OPEN";
/// Detail code (field `request_id`, 409): approving after the Art. 69 time limit (`decision_due_on`).
pub const DECISION_TOO_LATE: &str = "DECISION_TOO_LATE";
const MAX_TEXT: usize = 4000;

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

// --- the caller's own violation -----------------------------------------------------------------

/// The caller's own employee record (`None` when his membership is not linked).
pub(crate) async fn own_employee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
) -> Result<Option<Uuid>, AppError> {
    caller.grants(tx, VIOLATION_READ).await?;
    people::directory::employee_of_membership(tx, caller.principal.membership_id).await
}

/// Violation `id` when it is the caller's own; 404 otherwise (never a hint that it exists).
pub(crate) async fn own_violation(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<Violation, AppError> {
    let own = own_employee(tx, caller)
        .await?
        .ok_or_else(AppError::not_found)?;
    let found = load(tx, id).await?.ok_or_else(AppError::not_found)?;
    if found.employee_id != own {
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
/// `discipline.violation.record` on oneself, as for the HR violation views). 404 unknown.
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
    require_on_employee(&mut tx, caller, VIOLATION_READ, found.employee_id).await?;
    forbid_self_read(&mut tx, caller, found.employee_id).await?;
    let own =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id).await?;
    let built = build(&mut tx, &found, own == Some(found.employee_id)).await?;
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
    let built = build(&mut tx, &found, true).await?;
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
async fn build(tx: &mut TenantTx, v: &Violation, own: bool) -> Result<ViolationTimeline, AppError> {
    let recorder = objections::recorder_of(tx, v.id).await?;
    let employee = people::directory::memberships_of(tx, &[v.employee_id])
        .await?
        .get(&v.employee_id)
        .copied();
    let mut events = vec![by(
        recorder,
        event(ViolationEventKind::Recorded, v.created_at),
    )];
    if v.statement_due_on.is_some() {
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
            Some(x.by).filter(|_| !own),
            ViolationEvent {
                text: x.reason.filter(|_| !own),
                ..event(ViolationEventKind::Exempted, x.exempted_at)
            },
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
/// (today ≤ `statement_due_on`, Asia/Riyadh) and he has not submitted his statement. REJECT and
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
            let row: Option<(Option<NaiveDate>, Option<DateTime<Utc>>)> = sqlx::query_as(
                "SELECT v.statement_due_on, r.statement_at FROM discipline_violations v \
                 LEFT JOIN discipline_violation_responses r ON r.tenant_id = v.tenant_id AND r.violation_id = v.id \
                 WHERE v.tenant_id = $1 AND v.id = $2",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(violation)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("read statement window"))?;
            let today = approvals::saudi_date(self.clock.now());
            let Some((Some(due), statement_at)) = row else {
                return Ok(());
            };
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
