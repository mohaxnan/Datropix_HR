//! Writing on the sheet: decide, undo, leave a person out, the manager's opinion and the team
//! review. Permission first, then the sheet row is locked, then the days are computed and the rules
//! are checked under that lock. Audited without any reason or note.

use std::collections::HashSet;

use access::{AccessDenied, Caller, Grants};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, ErrorCode, Timestamp};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::days::{Decidable, check_text};
use super::read::exclusion_wire;
use super::{
    MAX_DECISIONS, Person, Records, Scope, SheetDecisionCode, SheetDecisionInput,
    SheetDecisionOutcome, SheetDecisionResult, SheetDecisionsInput, SheetDecisionsResult,
    SheetExclusion, SheetExclusionInput, SheetOf, SheetOpinion, SheetOpinionInput,
    SheetRefusalCode, SheetTeamReviewResult, StoredExclusion, covers, ensure_sheet, is_owner,
    month_of, names_of, open_for_write, people_of, records_of, refusal, unknown,
};
use crate::{Attendance, SHEET_MANAGE, SHEET_REVIEW, employee_target, invalid, query_failed};

pub const SHEET_DECIDE: Action = Action::new("time.sheet.decide");
pub const SHEET_UNDO: Action = Action::new("time.sheet.undo");
pub const SHEET_EXCLUDE: Action = Action::new("time.sheet.exclude");
pub const SHEET_INCLUDE: Action = Action::new("time.sheet.include");
pub const SHEET_OPINION: Action = Action::new("time.sheet.opinion");
pub const SHEET_TEAM_REVIEW: Action = Action::new("time.sheet.team_review");

// --- shared ---------------------------------------------------------------------------------------

/// The sheet row, created when it is the first answer of the month, locked until the transaction
/// ends. 409 on a confirmed sheet.
async fn lock_sheet(tx: &mut TenantTx, scope: &Scope) -> Result<Uuid, AppError> {
    let id = ensure_sheet(tx, scope.of(), scope.month).await?;
    let version: Option<Uuid> = sqlx::query_scalar(
        "SELECT current_version_id FROM time_sheets WHERE tenant_id = $1 AND id = $2 FOR NO KEY UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("lock attendance sheet"))?;
    // The second test: it was confirmed when the call began and was reopened meanwhile, so the scope
    // still holds the confirmed people and policy.
    if version.is_some() || scope.version().is_some() {
        return Err(refusal(
            ErrorCode::Conflict,
            "month",
            "SHEET_CONFIRMED",
            "This attendance sheet is confirmed. Reopen it to change it.",
        ));
    }
    Ok(id)
}

/// The sheet as it is under the lock: an answer stored while this call waited is seen.
pub(super) async fn lock_scope(tx: &mut TenantTx, scope: &mut Scope) -> Result<Uuid, AppError> {
    let id = lock_sheet(tx, scope).await?;
    scope.stored = super::stored_sheet(tx, scope.of(), scope.month).await?;
    Ok(id)
}

/// One person of the sheet this caller may act on: 404 when he is not on it (403 for a caller with a
/// limited reach, who is not told more), 403 out of reach, 403
/// for the caller's own record (the account owner may).
async fn person_of(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    grants: &Grants,
    scope: &Scope,
    employee: Uuid,
) -> Result<Person, AppError> {
    let person = people_of(tx, caller, scope, Some(&HashSet::from([employee])))
        .await?
        .pop()
        .ok_or_else(|| unknown(grants))?;
    if !covers(grants, caller, &person) {
        return Err(AccessDenied.into());
    }
    if person.own && !is_owner(tx, caller).await? {
        return Err(own_record("employee_id"));
    }
    Ok(person)
}

pub(crate) fn own_record(field: &str) -> AppError {
    refusal(
        ErrorCode::Forbidden,
        field,
        "OWN_RECORD",
        "Nobody decides his own attendance record.",
    )
}

pub(super) async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    (entity_type, entity_id): (&'static str, Uuid),
    (before, after): (Option<Value>, Option<Value>),
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type,
            entity_id: Some(entity_id),
            before,
            after,
        },
    )
    .await
    .map(|_| ())
}

// --- decisions ------------------------------------------------------------------------------------

impl SheetRefusalCode {
    const fn text(self) -> &'static str {
        match self {
            SheetRefusalCode::NotFound => "NOT_FOUND",
            SheetRefusalCode::OutOfReach => "OUT_OF_REACH",
            SheetRefusalCode::OwnRecord => "OWN_RECORD",
            SheetRefusalCode::DayChanged => "DAY_CHANGED",
            SheetRefusalCode::AlreadyDecided => "ALREADY_DECIDED",
            SheetRefusalCode::NotApplicable => "NOT_APPLICABLE",
            SheetRefusalCode::ReasonRequired => "REASON_REQUIRED",
            SheetRefusalCode::InvalidReason => "INVALID_REASON",
            SheetRefusalCode::InvalidMinutes => "INVALID_MINUTES",
            SheetRefusalCode::Duplicate => "DUPLICATE",
        }
    }

    /// The refusal of the only decision of a call.
    fn into_error(self) -> AppError {
        let (code, field, message) = match self {
            SheetRefusalCode::NotFound => return AppError::not_found(),
            SheetRefusalCode::OwnRecord => return own_record("decisions[0].employee_id"),
            SheetRefusalCode::OutOfReach => (
                ErrorCode::Forbidden,
                "decisions[0].employee_id",
                "You do not have permission to do this.",
            ),
            SheetRefusalCode::DayChanged => (
                ErrorCode::Conflict,
                "decisions[0].facts_key",
                "This day changed. Read it again before you decide.",
            ),
            SheetRefusalCode::AlreadyDecided => (
                ErrorCode::Conflict,
                "decisions[0].work_date",
                "This row is already decided.",
            ),
            SheetRefusalCode::NotApplicable | SheetRefusalCode::Duplicate => (
                ErrorCode::Conflict,
                "decisions[0].decision",
                "This day has nothing to decide that way.",
            ),
            SheetRefusalCode::ReasonRequired | SheetRefusalCode::InvalidReason => (
                ErrorCode::ValidationFailed,
                "decisions[0].reason",
                "The request has invalid fields.",
            ),
            SheetRefusalCode::InvalidMinutes => (
                ErrorCode::ValidationFailed,
                "decisions[0].accepted_minutes",
                "The request has invalid fields.",
            ),
        };
        refusal(code, field, self.text(), message)
    }
}

/// What to store for an accepted decision.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Checked<'a> {
    reason: Option<&'a str>,
    pub(super) accepted_minutes: Option<i64>,
}

/// The fields of a decision on a row with `computed` overtime minutes, of which HR was offered `offered`. Any
/// other number than the offer is explained.
fn check_fields(
    input: &SheetDecisionInput,
    computed: i64,
    offered: i64,
) -> Result<Checked<'_>, SheetRefusalCode> {
    let reason = check_text(input.reason.as_deref(), 3, 300)
        .map_err(|()| SheetRefusalCode::InvalidReason)?;
    let accepts = input.decision == SheetDecisionCode::Accepted;
    let accepted_minutes = match input.accepted_minutes {
        Some(minutes) if accepts && (1..=computed).contains(&minutes) => Some(minutes),
        None if !accepts => None,
        _ => return Err(SheetRefusalCode::InvalidMinutes),
    };
    let other = accepted_minutes.is_some_and(|minutes| minutes != offered);
    if reason.is_none() && (other || input.decision.needs_reason()) {
        return Err(SheetRefusalCode::ReasonRequired);
    }
    Ok(Checked {
        reason,
        accepted_minutes,
    })
}

/// Saves 1-200 decisions (`time.sheet.manage` covering each person). One decision answers with its
/// own error; several answer row by row and the good ones are kept. Audited, one event a decision.
pub async fn decide(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    of: impl Into<SheetOf>,
    month: &str,
    input: &SheetDecisionsInput,
) -> Result<SheetDecisionsResult, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let decisions = &input.decisions;
    if decisions.is_empty() {
        return Err(invalid("decisions", "REQUIRED"));
    }
    if decisions.len() > MAX_DECISIONS {
        return Err(invalid("decisions", "TOO_MANY"));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (grants, mut scope) =
        open_for_write(module, &mut tx, caller, SHEET_MANAGE, of, range).await?;
    let sheet = lock_scope(&mut tx, &mut scope).await?;
    let ids: HashSet<Uuid> = decisions.iter().map(|d| d.employee_id).collect();
    let people = people_of(&mut tx, caller, &scope, Some(&ids)).await?;
    let records = records_of(module, &mut tx, &scope, &people).await?;
    let own_refused = people.iter().any(|person| person.own) && !is_owner(&mut tx, caller).await?;

    let mut seen: HashSet<(Uuid, NaiveDate, Decidable)> = HashSet::new();
    let mut results = Vec::with_capacity(decisions.len());
    for input in decisions {
        let item = input.decision.item();
        let person = people.iter().find(|p| p.facts.id == input.employee_id);
        let checked = match person {
            None if grants.has_all() => Err(SheetRefusalCode::NotFound),
            None => Err(SheetRefusalCode::OutOfReach),
            Some(person) if !covers(&grants, caller, person) => Err(SheetRefusalCode::OutOfReach),
            Some(person) if person.own && own_refused => Err(SheetRefusalCode::OwnRecord),
            Some(_) if !seen.insert((input.employee_id, input.work_date.as_naive(), item)) => {
                Err(SheetRefusalCode::Duplicate)
            }
            Some(_) => check_decision(&records, input),
        };
        let (decision_id, code) = match checked {
            Ok(checked) => {
                let id = store(&mut tx, caller, sheet, &records, input, &checked).await?;
                record(
                    &mut tx,
                    caller,
                    meta,
                    SHEET_DECIDE,
                    ("time_sheet_decision", id),
                    (
                        None,
                        Some(json!({
                            "sheet_id": sheet, "employee_id": input.employee_id,
                            "work_date": input.work_date, "item": item.db_value(),
                            "decision": input.decision.db_value(),
                            "accepted_minutes": checked.accepted_minutes,
                        })),
                    ),
                )
                .await?;
                (Some(id), None)
            }
            Err(code) if decisions.len() == 1 => return Err(code.into_error()),
            Err(code) => (None, Some(code)),
        };
        results.push(SheetDecisionResult {
            employee_id: input.employee_id,
            work_date: input.work_date,
            decision: input.decision,
            outcome: if decision_id.is_some() {
                SheetDecisionOutcome::Saved
            } else {
                SheetDecisionOutcome::Refused
            },
            decision_id,
            code,
        });
    }
    tx.commit().await?;
    let total = i64::try_from(results.len()).map_err(|_| AppError::internal())?;
    let saved = i64::try_from(results.iter().filter(|r| r.decision_id.is_some()).count())
        .map_err(|_| AppError::internal())?;
    Ok(SheetDecisionsResult {
        saved,
        refused: total - saved,
        results,
    })
}

/// The day against the facts the decision was based on, then the row, then the fields.
pub(super) fn check_decision<'a>(
    records: &Records,
    input: &'a SheetDecisionInput,
) -> Result<Checked<'a>, SheetRefusalCode> {
    let item = input.decision.item();
    if records.exclusions.contains_key(&input.employee_id) {
        return Err(SheetRefusalCode::NotApplicable);
    }
    let day = records
        .day(input.employee_id, input.work_date.as_naive())
        .ok_or(SheetRefusalCode::NotApplicable)?;
    if day.facts(item).key() != input.facts_key {
        return Err(SheetRefusalCode::DayChanged);
    }
    if !day.has(item)
        || (input.decision == SheetDecisionCode::NotWorked && !day.may_be_not_worked())
    {
        return Err(SheetRefusalCode::NotApplicable);
    }
    if records.decision(input.employee_id, day, item).is_some() {
        return Err(SheetRefusalCode::AlreadyDecided);
    }
    check_fields(input, day.overtime_minutes, day.offered_minutes())
}

pub(super) async fn store(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    sheet: Uuid,
    records: &Records,
    input: &SheetDecisionInput,
    checked: &Checked<'_>,
) -> Result<Uuid, AppError> {
    let item = input.decision.item();
    let date = input.work_date.as_naive();
    let day = records
        .day(input.employee_id, date)
        .ok_or_else(AppError::internal)?;
    // The day changed after an earlier decision: it ends now and stays as history.
    if let Some(earlier) = records.decisions.get(&(input.employee_id, date, item)) {
        end_decision(tx, caller, earlier.id).await?;
    }
    let minutes = |value: i64| i32::try_from(value).map_err(|_| AppError::internal());
    let computed = (item == Decidable::Overtime)
        .then(|| minutes(day.overtime_minutes))
        .transpose()?;
    let accepted = checked.accepted_minutes.map(minutes).transpose()?;
    let facts = serde_json::to_value(day.facts(item)).map_err(|_| AppError::internal())?;
    sqlx::query_scalar(
        "INSERT INTO time_sheet_decisions (tenant_id, sheet_id, employee_id, work_date, item, decision, \
         computed_minutes, accepted_minutes, facts, reason, decided_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(input.employee_id)
    .bind(date)
    .bind(item.db_value())
    .bind(input.decision.db_value())
    .bind(computed)
    .bind(accepted)
    .bind(facts)
    .bind(checked.reason)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("store sheet decision"))
}

pub(super) async fn end_decision(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    decision: Uuid,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE time_sheet_decisions SET ended_at = now(), ended_by_membership_id = $3 \
         WHERE tenant_id = $1 AND id = $2 AND ended_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(decision)
    .bind(caller.principal.membership_id)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(query_failed("end sheet decision"))
}

/// Ends a decision: the row is open again. Needs `time.sheet.manage` covering the person.
pub async fn undo(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    of: impl Into<SheetOf>,
    month: &str,
    decision: Uuid,
) -> Result<(), AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (grants, scope) = open_for_write(module, &mut tx, caller, SHEET_MANAGE, of, range).await?;
    // No sheet row: nothing was ever decided, and none is created for a wrong id.
    let sheet = scope.stored.ok_or_else(|| unknown(&grants))?.id;
    let row = sqlx::query(
        "SELECT employee_id, work_date, item, decision FROM time_sheet_decisions \
         WHERE tenant_id = $1 AND sheet_id = $2 AND id = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(decision)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find sheet decision"))?
    .ok_or_else(|| unknown(&grants))?;
    let decode = || query_failed("decode sheet decision");
    let employee: Uuid = row.try_get("employee_id").map_err(decode())?;
    let date: NaiveDate = row.try_get("work_date").map_err(decode())?;
    let item: String = row.try_get("item").map_err(decode())?;
    let code: String = row.try_get("decision").map_err(decode())?;
    // The person may have left the sheet since (an employment date corrected): checked on himself.
    let (facts, target) = employee_target(&mut tx, employee)
        .await?
        .ok_or_else(AppError::not_found)?;
    if !grants.covers(&caller.principal, &target) {
        return Err(AccessDenied.into());
    }
    if facts.membership_id == Some(caller.principal.membership_id)
        && !is_owner(&mut tx, caller).await?
    {
        return Err(own_record("decision_id"));
    }
    lock_sheet(&mut tx, &scope).await?;
    let in_force: bool = sqlx::query_scalar(
        "SELECT ended_at IS NULL FROM time_sheet_decisions WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(decision)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("read sheet decision"))?;
    if !in_force {
        return Err(refusal(
            ErrorCode::Conflict,
            "decision_id",
            "ALREADY_UNDONE",
            "This decision is no longer in force.",
        ));
    }
    end_decision(&mut tx, caller, decision).await?;
    record(
        &mut tx,
        caller,
        meta,
        SHEET_UNDO,
        ("time_sheet_decision", decision),
        (
            Some(json!({
                "sheet_id": sheet, "employee_id": employee, "work_date": date, "item": item,
                "decision": code,
            })),
            None,
        ),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

// --- exclusions -----------------------------------------------------------------------------------

/// Leaves a person out of the sheet with a reason; a second call replaces the reason.
pub async fn exclude(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    of: impl Into<SheetOf>,
    month: &str,
    employee: Uuid,
    input: &SheetExclusionInput,
) -> Result<SheetExclusion, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let reason = match check_text(Some(&input.reason), 3, 300) {
        Ok(Some(reason)) => reason,
        Ok(None) => return Err(invalid("reason", "REQUIRED")),
        Err(()) => return Err(invalid("reason", "INVALID_LENGTH")),
    };
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (grants, scope) = open_for_write(module, &mut tx, caller, SHEET_MANAGE, of, range).await?;
    person_of(&mut tx, caller, &grants, &scope, employee).await?;
    let sheet = lock_sheet(&mut tx, &scope).await?;
    end_exclusion(&mut tx, caller, sheet, employee).await?;
    let (id, at): (Uuid, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO time_sheet_exclusions (tenant_id, sheet_id, employee_id, reason, excluded_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5) RETURNING id, excluded_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(employee)
    .bind(reason)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("store sheet exclusion"))?;
    record(
        &mut tx,
        caller,
        meta,
        SHEET_EXCLUDE,
        ("time_sheet_exclusion", id),
        (
            None,
            Some(json!({ "sheet_id": sheet, "employee_id": employee })),
        ),
    )
    .await?;
    let by = caller.principal.membership_id;
    let names = names_of(&mut tx, &[by]).await?;
    tx.commit().await?;
    Ok(exclusion_wire(
        &StoredExclusion {
            reason: reason.to_owned(),
            by,
            at,
        },
        &names,
    ))
}

/// Takes a person back into the sheet. 404 when he is not left out.
pub async fn include(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    of: impl Into<SheetOf>,
    month: &str,
    employee: Uuid,
) -> Result<(), AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (grants, scope) = open_for_write(module, &mut tx, caller, SHEET_MANAGE, of, range).await?;
    person_of(&mut tx, caller, &grants, &scope, employee).await?;
    let sheet = lock_sheet(&mut tx, &scope).await?;
    let ended = end_exclusion(&mut tx, caller, sheet, employee)
        .await?
        .ok_or_else(AppError::not_found)?;
    record(
        &mut tx,
        caller,
        meta,
        SHEET_INCLUDE,
        ("time_sheet_exclusion", ended),
        (
            Some(json!({ "sheet_id": sheet, "employee_id": employee })),
            None,
        ),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Ends the exclusion in force and returns its id.
async fn end_exclusion(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    sheet: Uuid,
    employee: Uuid,
) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar(
        "UPDATE time_sheet_exclusions SET ended_at = now(), ended_by_membership_id = $4 \
         WHERE tenant_id = $1 AND sheet_id = $2 AND employee_id = $3 AND ended_at IS NULL RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(employee)
    .bind(caller.principal.membership_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("end sheet exclusion"))
}

// --- the manager ----------------------------------------------------------------------------------

/// The manager's answer on an absence or on overtime; a second answer replaces the first. Needs
/// `time.sheet.review` covering the person. Evidence for HR: it decides nothing.
pub async fn opinion(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    of: impl Into<SheetOf>,
    month: &str,
    input: &SheetOpinionInput,
) -> Result<SheetOpinion, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let note = check_text(input.note.as_deref(), 1, 300)
        .map_err(|()| invalid("note", "INVALID_LENGTH"))?;
    let item = input.opinion.item();
    let date = input.work_date.as_naive();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (grants, mut scope) =
        open_for_write(module, &mut tx, caller, SHEET_REVIEW, of, range).await?;
    let person = person_of(&mut tx, caller, &grants, &scope, input.employee_id).await?;
    let sheet = lock_scope(&mut tx, &mut scope).await?;
    let records = records_of(module, &mut tx, &scope, &[person]).await?;
    let applies = !records.exclusions.contains_key(&input.employee_id)
        && records
            .day(input.employee_id, date)
            .is_some_and(|day| day.has(item));
    if !applies {
        return Err(refusal(
            ErrorCode::Conflict,
            "opinion",
            "NOT_APPLICABLE",
            "This day has nothing to answer that way.",
        ));
    }
    let (id, at): (Uuid, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO time_sheet_opinions (tenant_id, sheet_id, employee_id, work_date, item, opinion, note, \
         given_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         ON CONFLICT (tenant_id, sheet_id, employee_id, work_date, item) DO UPDATE \
         SET opinion = EXCLUDED.opinion, note = EXCLUDED.note, given_by_membership_id = EXCLUDED.given_by_membership_id \
         RETURNING id, updated_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(input.employee_id)
    .bind(date)
    .bind(item.db_value())
    .bind(input.opinion.db_value())
    .bind(note)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("store sheet opinion"))?;
    record(
        &mut tx,
        caller,
        meta,
        SHEET_OPINION,
        ("time_sheet_opinion", id),
        (
            None,
            Some(json!({
                "sheet_id": sheet, "employee_id": input.employee_id, "work_date": input.work_date,
                "opinion": input.opinion.db_value(),
            })),
        ),
    )
    .await?;
    let by = caller.principal.membership_id;
    let given_by = names_of(&mut tx, &[by]).await?.remove(&by);
    tx.commit().await?;
    Ok(SheetOpinion {
        opinion: input.opinion,
        note: note.map(str::to_owned),
        given_by,
        given_at: Timestamp::from_datetime(at),
    })
}

/// The caller says that he reviewed his team (`time.sheet.review`). 403 when he reaches nobody on
/// the sheet besides himself.
pub async fn team_review(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    of: impl Into<SheetOf>,
    month: &str,
) -> Result<SheetTeamReviewResult, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (grants, scope) = open_for_write(module, &mut tx, caller, SHEET_REVIEW, of, range).await?;
    let team = people_of(&mut tx, caller, &scope, None)
        .await?
        .iter()
        .filter(|person| !person.own && covers(&grants, caller, person))
        .count();
    if team == 0 {
        return Err(AccessDenied.into());
    }
    let sheet = lock_sheet(&mut tx, &scope).await?;
    let at: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO time_sheet_events (tenant_id, sheet_id, kind, actor_membership_id) \
         VALUES ($1, $2, 'TEAM_REVIEWED', $3) RETURNING at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("store team review"))?;
    let employee_count = i64::try_from(team).map_err(|_| AppError::internal())?;
    record(
        &mut tx,
        caller,
        meta,
        SHEET_TEAM_REVIEW,
        ("time_sheet", sheet),
        (None, Some(json!({ "employee_count": employee_count }))),
    )
    .await?;
    tx.commit().await?;
    Ok(SheetTeamReviewResult {
        employee_count,
        reviewed_at: Timestamp::from_datetime(at),
    })
}

#[cfg(test)]
mod tests {
    use kernel::CivilDate;

    use super::*;

    fn input(
        decision: SheetDecisionCode,
        minutes: Option<i64>,
        reason: Option<&str>,
    ) -> SheetDecisionInput {
        SheetDecisionInput {
            employee_id: Uuid::nil(),
            work_date: CivilDate::from_naive(NaiveDate::from_ymd_opt(2026, 11, 8).unwrap()),
            decision,
            accepted_minutes: minutes,
            reason: reason.map(str::to_owned),
            facts_key: String::new(),
        }
    }

    #[test]
    fn reasons_and_minutes_follow_the_decision() {
        use SheetDecisionCode::{
            Accepted, Confirmed, Excused, Kept, NotAWorkDay, NotWorked, Refused, Waived,
        };
        use SheetRefusalCode::{InvalidMinutes, InvalidReason, ReasonRequired};
        let check = |code, minutes, reason| {
            check_fields(&input(code, minutes, reason), 120, 120)
                .map(|checked| checked.accepted_minutes)
        };
        assert_eq!(check(Confirmed, None, None), Ok(None));
        assert_eq!(check(Kept, None, Some("  ")), Ok(None));
        for code in [Excused, NotWorked, Refused, NotAWorkDay, Waived] {
            assert_eq!(check(code, None, None), Err(ReasonRequired), "{code:?}");
            assert_eq!(check(code, None, Some("سبب")), Ok(None), "{code:?}");
        }
        assert_eq!(check(Confirmed, None, Some("ab")), Err(InvalidReason));
        // Overtime: all of it without a reason, a part with one, never more than was computed.
        assert_eq!(check(Accepted, Some(120), None), Ok(Some(120)));
        assert_eq!(check(Accepted, Some(60), None), Err(ReasonRequired));
        assert_eq!(check(Accepted, Some(60), Some("part")), Ok(Some(60)));
        for minutes in [None, Some(0), Some(-5), Some(121)] {
            assert_eq!(check(Accepted, minutes, None), Err(InvalidMinutes));
        }
        assert_eq!(check(Refused, Some(10), Some("why")), Err(InvalidMinutes));
        // T-0207: an hour was approved, two were worked. The hour needs no words, more or less of it does.
        let asked = |minutes, reason| {
            check_fields(&input(Accepted, Some(minutes), reason), 120, 60)
                .map(|checked| checked.accepted_minutes)
        };
        assert_eq!(asked(60, None), Ok(Some(60)));
        for minutes in [30, 120] {
            assert_eq!(asked(minutes, None), Err(ReasonRequired));
            assert_eq!(asked(minutes, Some("why")), Ok(Some(minutes)));
        }
        assert_eq!(asked(121, Some("why")), Err(InvalidMinutes));
    }

    #[test]
    fn each_refusal_has_one_error() {
        for (code, status) in [
            (SheetRefusalCode::NotFound, 404),
            (SheetRefusalCode::OutOfReach, 403),
            (SheetRefusalCode::OwnRecord, 403),
            (SheetRefusalCode::DayChanged, 409),
            (SheetRefusalCode::AlreadyDecided, 409),
            (SheetRefusalCode::NotApplicable, 409),
            (SheetRefusalCode::ReasonRequired, 400),
            (SheetRefusalCode::InvalidReason, 400),
            (SheetRefusalCode::InvalidMinutes, 400),
            (SheetRefusalCode::Duplicate, 409),
        ] {
            let error = code.into_error();
            assert_eq!(error.code.http_status(), status, "{code:?}");
            assert_eq!(serde_json::to_value(code).unwrap(), code.text());
            if status != 404 {
                assert_eq!(error.details[0].code, code.text());
            }
        }
    }
}
