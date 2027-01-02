//! Objections (grievances) to approved penalties (card T-0142; Labour Law Art. 72 as amended 2025,
//! saudi-labor-rules R-DP-06): the employee files ONE written objection per violation within 30 days
//! of the notification (official holidays not counted; the last day allowed, the next refused with
//! 409 `objection_deadline: OBJECTION_DEADLINE_PASSED`), and may withdraw it while it is open. A
//! holder of `discipline.objection.decide` covering the employee answers it within 15 days —
//! never the employee concerned, never the person who recorded the violation:
//! ACCEPTED voids the penalty, AMENDED reduces it (never increases it), REJECTED keeps it.
//!
//! Not the approvals engine on purpose (card D4): it needs a third outcome with an amount, and the
//! engine's step timeouts may decide on their own, which an objection must never be. A passed
//! answer deadline is only marked (`unanswered_at`) and alerted by the daily scan
//! ([`scan_unanswered`]); nothing is decided automatically.
//!
//! Payroll reads the outcome through [`crate::payroll`]: an open objection keeps the penalty out of
//! new runs; money deducted above the decided amount is refunded by the next run.

use access::Caller;
use alerts::recipients::Holders;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::case::{checked_long_text, checked_reason, lock_violation};
use crate::deadlines;
use crate::violations::{ViolationStatus, notified_instant};
use crate::{
    Discipline, OBJECTION_DECIDE, VIOLATION_READ, conflict, field_error, invalid, query_failed,
    require_on_employee,
};

pub const OBJECTION_FILED: Action = Action::new("discipline.objection.file");
pub const OBJECTION_WITHDRAWN: Action = Action::new("discipline.objection.withdraw");
pub const OBJECTION_DECIDED: Action = Action::new("discipline.objection.decide");
pub const OBJECTION_UNANSWERED: Action = Action::new("discipline.objection.unanswered");
/// Detail code (field `objection_deadline`, 409): filed after the last day.
pub const OBJECTION_DEADLINE_PASSED: &str = "OBJECTION_DEADLINE_PASSED";
/// Detail code (field `objection_id`, 403): nobody decides an objection to his own penalty.
pub const OWN_OBJECTION_DECISION: &str = "OWN_OBJECTION_DECISION";
/// Detail code (field `objection_id`, 403): the person who recorded the violation never decides
/// the objection to it.
pub const RECORDER_CANNOT_DECIDE: &str = "RECORDER_CANNOT_DECIDE";

/// SUBMITTED (open), ACCEPTED (penalty voided), AMENDED (penalty reduced), REJECTED (penalty
/// stands), WITHDRAWN (by the employee while open).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ObjectionStatus {
    Submitted,
    Accepted,
    Amended,
    Rejected,
    Withdrawn,
}

impl ObjectionStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            ObjectionStatus::Submitted => "SUBMITTED",
            ObjectionStatus::Accepted => "ACCEPTED",
            ObjectionStatus::Amended => "AMENDED",
            ObjectionStatus::Rejected => "REJECTED",
            ObjectionStatus::Withdrawn => "WITHDRAWN",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        [
            ObjectionStatus::Submitted,
            ObjectionStatus::Accepted,
            ObjectionStatus::Amended,
            ObjectionStatus::Rejected,
            ObjectionStatus::Withdrawn,
        ]
        .into_iter()
        .find(|s| s.db_value() == value)
    }
}

/// The company's answer to an objection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ObjectionOutcome {
    Accepted,
    Amended,
    Rejected,
}

impl ObjectionOutcome {
    pub const fn status(self) -> ObjectionStatus {
        match self {
            ObjectionOutcome::Accepted => ObjectionStatus::Accepted,
            ObjectionOutcome::Amended => ObjectionStatus::Amended,
            ObjectionOutcome::Rejected => ObjectionStatus::Rejected,
        }
    }
}

/// An employee's written objection (grievance) to an approved penalty (Labour Law Art. 72, card
/// T-0142). One per violation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Objection {
    pub id: Uuid,
    pub violation_id: Uuid,
    pub employee_id: Uuid,
    pub status: ObjectionStatus,
    /// The employee's objection.
    pub text: String,
    pub submitted_at: Timestamp,
    /// The deadline the objection was filed against.
    pub objection_deadline: CivilDate,
    /// The company's answer deadline (15 days after submission, Labour Law Art. 72).
    pub answer_due_on: CivilDate,
    /// Still SUBMITTED after `answer_due_on`. Never decided automatically.
    pub overdue: bool,
    /// When the daily scan marked it unanswered (deadline passed) and alerted HR.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub unanswered_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub withdrawn_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    /// The written answer of the company.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decision_reason: Option<String>,
    /// The money the approved penalty takes (`deduction_amount` of the violation).
    pub penalty_amount: Money,
    /// AMENDED: the reduced penalty amount (below `penalty_amount`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amended_amount: Option<Money>,
    /// Money already deducted above the new amount and not yet refunded: the next payroll run pays
    /// it back (line DISCIPLINARY_REFUND).
    pub refund_due: Money,
    /// Refunded by locked payroll runs.
    pub refunded_amount: Money,
    /// Who filed it (the employee's membership); internal, for the timeline.
    #[serde(skip)]
    pub(crate) filed_by: Uuid,
    /// Who decided it; internal, for the timeline.
    #[serde(skip)]
    pub(crate) decided_by: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ObjectionPage {
    pub items: Vec<Objection>,
    pub page: PageInfo,
}

/// File an objection.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ObjectionInput {
    /// The written objection, 1–4000 characters.
    pub text: String,
}

/// Answer an objection.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ObjectionDecisionInput {
    pub outcome: ObjectionOutcome,
    /// AMENDED only (else 422 NOT_ALLOWED): the reduced amount, 1 halala up to below the penalty
    /// amount (never higher, 422 NOT_REDUCED). AMENDED needs a money penalty (422
    /// outcome: AMEND_NEEDS_MONEY_PENALTY).
    pub amended_amount: Option<Money>,
    /// The written answer, 1–2000 characters.
    pub reason: String,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct ObjectionFilter {
    pub employee_id: Option<Uuid>,
    pub status: Option<ObjectionStatus>,
    /// Only open objections whose answer deadline has passed.
    pub overdue: bool,
}

macro_rules! objection_select {
    () => {
        "SELECT o.id, o.violation_id, o.employee_id, o.status, o.text, o.submitted_at, o.objection_deadline, \
         o.answer_due_on, o.unanswered_at, o.withdrawn_at, o.decided_at, o.decision_reason, o.outcome_amount, \
         o.refunded_total, v.deduction_amount, v.deducted_total, v.deducted_at, o.filed_by_membership_id, \
         o.decided_by_membership_id \
         FROM discipline_objections o \
         JOIN discipline_violations v ON v.tenant_id = o.tenant_id AND v.id = o.violation_id"
    };
}

/// Money deducted so far for a violation (a row deducted before migration 0024 took its whole
/// amount at once).
fn deducted_of(amount: i64, total: i64, deducted_at: Option<DateTime<Utc>>) -> i64 {
    if deducted_at.is_some() && total == 0 {
        amount
    } else {
        total
    }
}

fn to_objection(row: &sqlx::postgres::PgRow, today: NaiveDate) -> Result<Objection, sqlx::Error> {
    let status: String = row.try_get("status")?;
    let status = ObjectionStatus::from_db(&status)
        .ok_or_else(|| sqlx::Error::Decode("unknown objection status".into()))?;
    let at = |column: &str| -> Result<Option<Timestamp>, sqlx::Error> {
        let value: Option<DateTime<Utc>> = row.try_get(column)?;
        Ok(value.map(Timestamp::from_datetime))
    };
    let submitted: DateTime<Utc> = row.try_get("submitted_at")?;
    let deadline: NaiveDate = row.try_get("objection_deadline")?;
    let answer_due: NaiveDate = row.try_get("answer_due_on")?;
    let amount: i64 = row.try_get("deduction_amount")?;
    let outcome: Option<i64> = row.try_get("outcome_amount")?;
    let refunded: i64 = row.try_get("refunded_total")?;
    let deducted = deducted_of(
        amount,
        row.try_get("deducted_total")?,
        row.try_get("deducted_at")?,
    );
    let refund_due = outcome.map_or(0, |o| (deducted - o - refunded).max(0));
    Ok(Objection {
        id: row.try_get("id")?,
        violation_id: row.try_get("violation_id")?,
        employee_id: row.try_get("employee_id")?,
        status,
        text: row.try_get("text")?,
        submitted_at: Timestamp::from_datetime(submitted),
        objection_deadline: CivilDate::from_naive(deadline),
        answer_due_on: CivilDate::from_naive(answer_due),
        overdue: status == ObjectionStatus::Submitted && today > answer_due,
        unanswered_at: at("unanswered_at")?,
        withdrawn_at: at("withdrawn_at")?,
        decided_at: at("decided_at")?,
        decision_reason: row.try_get("decision_reason")?,
        penalty_amount: Money::from_halalas(amount),
        amended_amount: (status == ObjectionStatus::Amended)
            .then_some(outcome)
            .flatten()
            .map(Money::from_halalas),
        refund_due: Money::from_halalas(refund_due),
        refunded_amount: Money::from_halalas(refunded),
        filed_by: row.try_get("filed_by_membership_id")?,
        decided_by: row.try_get("decided_by_membership_id")?,
    })
}

fn today_of(tx_now: DateTime<Utc>) -> NaiveDate {
    deadlines::riyadh_day(tx_now)
}

/// The objection of violation `violation_id`, if any (no permission check).
pub(crate) async fn of_violation(
    tx: &mut TenantTx,
    violation_id: Uuid,
) -> Result<Option<Objection>, AppError> {
    let row = sqlx::query(concat!(
        objection_select!(),
        " WHERE o.tenant_id = $1 AND o.violation_id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(violation_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find objection"))?;
    row.as_ref()
        .map(|r| to_objection(r, today_of(Utc::now())))
        .transpose()
        .map_err(query_failed("decode objection"))
}

async fn by_id(
    tx: &mut TenantTx,
    id: Uuid,
    today: NaiveDate,
) -> Result<Option<Objection>, AppError> {
    let row = sqlx::query(concat!(
        objection_select!(),
        " WHERE o.tenant_id = $1 AND o.id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find objection"))?;
    row.as_ref()
        .map(|r| to_objection(r, today))
        .transpose()
        .map_err(query_failed("decode objection"))
}

/// The memberships that may decide an objection about `employee_id`: holders of
/// `discipline.objection.decide` covering him, minus the employee himself and the recorder.
async fn deciders(
    tx: &mut TenantTx,
    employee_id: Uuid,
    recorder: Option<Uuid>,
) -> Result<Vec<Uuid>, AppError> {
    let Some(subject) = people::directory::subject_of_employee(tx, employee_id).await? else {
        return Ok(Vec::new());
    };
    let own = subject.membership_id;
    Ok(Holders::of(tx, OBJECTION_DECIDE)
        .await?
        .covering(&subject)
        .into_iter()
        .filter(|m| Some(*m) != own && Some(*m) != recorder)
        .collect())
}

/// Who recorded violation `id`: `recorded_by_membership_id`, else (rows recorded before T-0142)
/// the requester of its approvals request.
pub(crate) async fn recorder_of(tx: &mut TenantTx, id: Uuid) -> Result<Option<Uuid>, AppError> {
    let row: Option<(Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        "SELECT recorded_by_membership_id, approval_request_id FROM discipline_violations \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read recorder"))?;
    match row {
        Some((Some(recorder), _)) => Ok(Some(recorder)),
        Some((None, Some(request))) => approvals::requests::requester_of(tx, request).await,
        _ => Ok(None),
    }
}

async fn notify(
    tx: &mut TenantTx,
    kind: alerts::NotificationKind,
    objection: &Objection,
    recipients: &[Uuid],
    params: alerts::NotificationParams,
) -> Result<(), AppError> {
    if recipients.is_empty() {
        return Ok(());
    }
    let notice = alerts::Notice::new(kind, alerts::EntityType::Violation, objection.violation_id)
        .about(Some(objection.employee_id))
        .with(params);
    alerts::notify(tx, &notice, recipients).await?;
    Ok(())
}

// --- the employee -------------------------------------------------------------------------------

/// Needs `discipline.violation.read` (any scope); the caller's own APPROVED violation only (404 for
/// anyone else's; 409 `status: NOT_APPROVED`). One objection per violation (409 `violation_id:
/// OBJECTION_EXISTS`, a withdrawn one counts), on or before the deadline (409
/// `objection_deadline: OBJECTION_DEADLINE_PASSED`). Notifies the deciders. Audited without the text.
pub async fn file(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    violation_id: Uuid,
    input: &ObjectionInput,
) -> Result<Objection, AppError> {
    let text = checked_long_text(&input.text, "text")?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let violation = crate::case::own_violation(&mut tx, caller, violation_id).await?;
    lock_violation(&mut tx, violation_id).await?;
    if violation.status != ViolationStatus::Approved {
        return Err(conflict(
            "Only an approved penalty can be objected to.",
            "status",
            "NOT_APPROVED",
        ));
    }
    let notified = notified_instant(&violation).ok_or_else(AppError::internal)?;
    let deadline = deadlines::objection_deadline_of(&mut tx, notified).await?;
    let now = module.approvals.clock.now();
    let today = today_of(now);
    if today > deadline {
        return Err(conflict(
            "The objection deadline has passed.",
            "objection_deadline",
            OBJECTION_DEADLINE_PASSED,
        ));
    }
    if of_violation(&mut tx, violation_id).await?.is_some() {
        return Err(conflict(
            "An objection to this penalty was already filed.",
            "violation_id",
            "OBJECTION_EXISTS",
        ));
    }
    crate::exemptions::forbid_objection(&mut tx, violation_id).await?;
    let answer_due = deadlines::answer_due_on(today);
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO discipline_objections (tenant_id, violation_id, employee_id, filed_by_membership_id, text, \
         objection_deadline, answer_due_on) VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(violation_id)
    .bind(violation.employee_id)
    .bind(caller.principal.membership_id)
    .bind(&text)
    .bind(deadline)
    .bind(answer_due)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert objection"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: OBJECTION_FILED,
            entity_type: "discipline_objection",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "violation_id": violation_id, "objection_deadline": deadline,
                "answer_due_on": answer_due, "chars": text.chars().count(),
            })),
        },
    )
    .await?;
    let filed = by_id(&mut tx, id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    let recorder = recorder_of(&mut tx, violation_id).await?;
    let to = deciders(&mut tx, violation.employee_id, recorder).await?;
    notify(
        &mut tx,
        alerts::NotificationKind::ObjectionSubmitted,
        &filed,
        &to,
        alerts::NotificationParams {
            due_date: Some(filed.answer_due_on),
            ..alerts::NotificationParams::default()
        },
    )
    .await?;
    tx.commit().await?;
    Ok(filed)
}

/// Needs `discipline.violation.read` (any scope); the caller's own violation only (404, also when
/// he never objected). Only while SUBMITTED (409 `status: OBJECTION_NOT_OPEN`). Audited.
pub async fn withdraw(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    violation_id: Uuid,
) -> Result<Objection, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::case::own_violation(&mut tx, caller, violation_id).await?;
    lock_violation(&mut tx, violation_id).await?;
    let found = of_violation(&mut tx, violation_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if found.status != ObjectionStatus::Submitted {
        return Err(not_open());
    }
    sqlx::query(
        "UPDATE discipline_objections SET status = 'WITHDRAWN', withdrawn_at = now() \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(found.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("withdraw objection"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: OBJECTION_WITHDRAWN,
            entity_type: "discipline_objection",
            entity_id: Some(found.id),
            before: Some(json!({ "status": found.status })),
            after: Some(json!({ "status": ObjectionStatus::Withdrawn })),
        },
    )
    .await?;
    let today = today_of(module.approvals.clock.now());
    let updated = by_id(&mut tx, found.id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(updated)
}

fn not_open() -> AppError {
    conflict(
        "The objection is no longer open.",
        "status",
        "OBJECTION_NOT_OPEN",
    )
}

// --- HR -----------------------------------------------------------------------------------------

/// Needs `discipline.violation.read` on the objection's employee. 404 unknown.
pub async fn get(
    module: &Discipline,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<Objection, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, VIOLATION_READ).await?;
    let today = today_of(module.approvals.clock.now());
    let found = by_id(&mut tx, id, today)
        .await?
        .ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, VIOLATION_READ, found.employee_id).await?;
    tx.commit().await?;
    Ok(found)
}

/// With `employee_id`: needs `discipline.violation.read` on that employee; without it: company-wide
/// read (scope ALL). Newest first.
pub async fn list(
    module: &Discipline,
    caller: &Caller<'_>,
    filter: ObjectionFilter,
    page: &PageRequest,
) -> Result<ObjectionPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let (after_at, after_id) = after.unzip();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    match filter.employee_id {
        Some(employee) => {
            require_on_employee(&mut tx, caller, VIOLATION_READ, employee).await?;
        }
        None => caller.require(&mut tx, VIOLATION_READ).await?,
    }
    let today = today_of(module.approvals.clock.now());
    let rows = sqlx::query(concat!(
        objection_select!(),
        " WHERE o.tenant_id = $1 AND ($2::uuid IS NULL OR o.employee_id = $2) \
           AND ($3::text IS NULL OR o.status = $3) \
           AND (NOT $4 OR (o.status = 'SUBMITTED' AND o.answer_due_on < $5)) \
           AND ($6::timestamptz IS NULL OR (o.submitted_at, o.id) < ($6, $7)) \
         ORDER BY o.submitted_at DESC, o.id DESC LIMIT $8"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.employee_id)
    .bind(filter.status.map(ObjectionStatus::db_value))
    .bind(filter.overdue)
    .bind(today)
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list objections"))?;
    let mut items = rows
        .iter()
        .map(|r| to_objection(r, today))
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode objection"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => PageInfo::more(format!(
                "{}_{}",
                last.submitted_at.as_datetime().timestamp_micros(),
                last.id.simple()
            ))
            .map_err(|_| AppError::internal())?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    tx.commit().await?;
    Ok(ObjectionPage { items, page })
}

fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let at = DateTime::from_timestamp_micros(micros.parse().map_err(|_| bad())?).ok_or_else(bad)?;
    Ok((at, Uuid::try_parse(id).map_err(|_| bad())?))
}

/// The outcome amount of a valid decision (`None` for REJECTED), checked against the penalty
/// amount (pure).
pub fn check_decision(
    input: &ObjectionDecisionInput,
    penalty_amount: i64,
) -> Result<Option<i64>, AppError> {
    let mut problems = Vec::new();
    let outcome = match (input.outcome, input.amended_amount) {
        (ObjectionOutcome::Amended, _) if penalty_amount <= 0 => {
            problems.push(field_error("outcome", "AMEND_NEEDS_MONEY_PENALTY"));
            None
        }
        (ObjectionOutcome::Amended, None) => {
            problems.push(field_error("amended_amount", "REQUIRED"));
            None
        }
        (ObjectionOutcome::Amended, Some(amount)) if amount.halalas() >= penalty_amount => {
            problems.push(field_error("amended_amount", "NOT_REDUCED"));
            None
        }
        (ObjectionOutcome::Amended, Some(amount)) if amount.halalas() < 1 => {
            problems.push(field_error("amended_amount", "OUT_OF_RANGE"));
            None
        }
        (ObjectionOutcome::Amended, Some(amount)) => Some(amount.halalas()),
        (_, Some(_)) => {
            problems.push(field_error("amended_amount", "NOT_ALLOWED"));
            None
        }
        (ObjectionOutcome::Accepted, None) => Some(0),
        (ObjectionOutcome::Rejected, None) => None,
    };
    if let Err(error) = checked_reason(&input.reason, "reason") {
        problems.extend(error.details);
    }
    if problems.is_empty() {
        Ok(outcome)
    } else {
        Err(AppError::validation(problems))
    }
}

/// Needs `discipline.objection.decide` on the employee. Never the employee concerned (403
/// `objection_id: OWN_OBJECTION_DECISION`), never the person who recorded the violation (403
/// `objection_id: RECORDER_CANNOT_DECIDE`). Only while SUBMITTED (409 `status:
/// OBJECTION_NOT_OPEN`); an unanswered (overdue) one may still be decided. Notifies the employee.
/// Audited without the texts.
pub async fn decide(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ObjectionDecisionInput,
) -> Result<Objection, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, OBJECTION_DECIDE).await?;
    let today = today_of(module.approvals.clock.now());
    let found = by_id(&mut tx, id, today)
        .await?
        .ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, OBJECTION_DECIDE, found.employee_id).await?;
    let own =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id).await?;
    if own == Some(found.employee_id) {
        return Err(forbidden(
            "Nobody decides the objection to his own penalty.",
            OWN_OBJECTION_DECISION,
        ));
    }
    if recorder_of(&mut tx, found.violation_id).await? == Some(caller.principal.membership_id) {
        return Err(forbidden(
            "The person who recorded the violation does not decide the objection to it.",
            RECORDER_CANNOT_DECIDE,
        ));
    }
    let outcome = check_decision(input, found.penalty_amount.halalas())?;
    lock_violation(&mut tx, found.violation_id).await?;
    let current = by_id(&mut tx, id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    if current.status != ObjectionStatus::Submitted {
        return Err(not_open());
    }
    let reason = checked_reason(&input.reason, "reason")?;
    let status = input.outcome.status();
    sqlx::query(
        "UPDATE discipline_objections SET status = $3, decided_at = now(), decided_by_membership_id = $4, \
         decision_reason = $5, outcome_amount = $6 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(status.db_value())
    .bind(caller.principal.membership_id)
    .bind(&reason)
    .bind(outcome)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("decide objection"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: OBJECTION_DECIDED,
            entity_type: "discipline_objection",
            entity_id: Some(id),
            before: Some(json!({ "status": current.status })),
            after: Some(json!({
                "status": status, "violation_id": found.violation_id,
                "penalty_amount": found.penalty_amount, "outcome_amount": outcome,
            })),
        },
    )
    .await?;
    let decided = by_id(&mut tx, id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    let employee = people::directory::memberships_of(&mut tx, &[found.employee_id]).await?;
    let to: Vec<Uuid> = employee
        .get(&found.employee_id)
        .copied()
        .into_iter()
        .collect();
    notify(
        &mut tx,
        alerts::NotificationKind::ObjectionDecided,
        &decided,
        &to,
        alerts::NotificationParams {
            decision: Some(status.db_value().to_owned()),
            ..alerts::NotificationParams::default()
        },
    )
    .await?;
    tx.commit().await?;
    Ok(decided)
}

fn forbidden(message: &str, code: &str) -> AppError {
    AppError {
        code: kernel::ErrorCode::Forbidden,
        message: message.to_owned(),
        details: vec![field_error("objection_id", code)],
    }
}

// --- the daily scan -----------------------------------------------------------------------------

/// Marks every SUBMITTED objection whose answer deadline passed before `now`'s day as unanswered
/// (once) and alerts its deciders and the employee (OBJECTION_UNANSWERED, `due_date` = the passed
/// deadline). Never decides. Runs in the daily today scan's transaction; audited as the system.
/// Returns how many objections were newly marked.
pub async fn scan_unanswered(tx: &mut TenantTx, now: DateTime<Utc>) -> Result<u64, AppError> {
    let today = today_of(now);
    let marked: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE discipline_objections SET unanswered_at = $3 \
         WHERE tenant_id = $1 AND status = 'SUBMITTED' AND unanswered_at IS NULL AND answer_due_on < $2 \
         RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(today)
    .bind(now)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("mark unanswered objections"))?;
    for id in &marked {
        let Some(objection) = by_id(tx, *id, today).await? else {
            continue;
        };
        audit::record(
            tx,
            &Actor::System,
            &RequestMeta {
                request_id: None,
                ip: None,
            },
            AuditEvent {
                action: OBJECTION_UNANSWERED,
                entity_type: "discipline_objection",
                entity_id: Some(*id),
                before: None,
                after: Some(json!({ "answer_due_on": objection.answer_due_on })),
            },
        )
        .await?;
        let recorder = recorder_of(tx, objection.violation_id).await?;
        let mut to = deciders(tx, objection.employee_id, recorder).await?;
        let employee = people::directory::memberships_of(tx, &[objection.employee_id]).await?;
        to.extend(employee.get(&objection.employee_id).copied());
        notify(
            tx,
            alerts::NotificationKind::ObjectionUnanswered,
            &objection,
            &to,
            alerts::NotificationParams {
                due_date: Some(objection.answer_due_on),
                ..alerts::NotificationParams::default()
            },
        )
        .await?;
    }
    Ok(u64::try_from(marked.len()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(
        outcome: ObjectionOutcome,
        amount: Option<i64>,
        reason: &str,
    ) -> ObjectionDecisionInput {
        ObjectionDecisionInput {
            outcome,
            amended_amount: amount.map(Money::from_halalas),
            reason: reason.to_owned(),
        }
    }

    fn codes(error: AppError) -> Vec<(String, String)> {
        error
            .details
            .into_iter()
            .map(|d| (d.field, d.code))
            .collect()
    }

    #[test]
    fn decisions_are_checked() {
        assert_eq!(
            check_decision(&input(ObjectionOutcome::Accepted, None, "ok"), 5_000).unwrap(),
            Some(0)
        );
        assert_eq!(
            check_decision(&input(ObjectionOutcome::Rejected, None, "no"), 5_000).unwrap(),
            None
        );
        assert_eq!(
            check_decision(
                &input(ObjectionOutcome::Amended, Some(4_999), "less"),
                5_000
            )
            .unwrap(),
            Some(4_999)
        );
        // Never increased, never equal.
        for amount in [5_000, 6_000] {
            assert_eq!(
                codes(
                    check_decision(&input(ObjectionOutcome::Amended, Some(amount), "x"), 5_000)
                        .unwrap_err()
                ),
                vec![("amended_amount".into(), "NOT_REDUCED".into())]
            );
        }
        assert_eq!(
            codes(
                check_decision(&input(ObjectionOutcome::Amended, Some(0), "x"), 5_000).unwrap_err()
            ),
            vec![("amended_amount".into(), "OUT_OF_RANGE".into())]
        );
        assert_eq!(
            codes(check_decision(&input(ObjectionOutcome::Amended, None, "x"), 5_000).unwrap_err()),
            vec![("amended_amount".into(), "REQUIRED".into())]
        );
        assert_eq!(
            codes(check_decision(&input(ObjectionOutcome::Amended, Some(1), "x"), 0).unwrap_err()),
            vec![("outcome".into(), "AMEND_NEEDS_MONEY_PENALTY".into())]
        );
        assert_eq!(
            codes(
                check_decision(&input(ObjectionOutcome::Rejected, Some(1), " "), 5_000)
                    .unwrap_err()
            ),
            vec![
                ("amended_amount".into(), "NOT_ALLOWED".into()),
                ("reason".into(), "REQUIRED".into())
            ]
        );
    }

    #[test]
    fn statuses_round_trip() {
        for status in [
            ObjectionStatus::Submitted,
            ObjectionStatus::Accepted,
            ObjectionStatus::Amended,
            ObjectionStatus::Rejected,
            ObjectionStatus::Withdrawn,
        ] {
            assert_eq!(ObjectionStatus::from_db(status.db_value()), Some(status));
            assert_eq!(
                serde_json::to_value(status).unwrap(),
                serde_json::Value::String(status.db_value().to_owned())
            );
        }
    }

    #[test]
    fn legacy_deducted_rows_count_their_whole_amount() {
        assert_eq!(deducted_of(1_000, 0, Some(Utc::now())), 1_000);
        assert_eq!(deducted_of(1_000, 400, None), 400);
        // Fully deducted at an AMENDED amount: only what was taken.
        assert_eq!(deducted_of(1_000, 400, Some(Utc::now())), 400);
    }
}
