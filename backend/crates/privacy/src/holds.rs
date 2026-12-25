//! Legal holds (PDPL L 18(2)(b), card T-0242 §4, migration 0078). Data tied to a case before a judicial or
//! disciplinary body is kept until the case ends: while an employee has an active hold, the retention job deletes none
//! of his kept punch positions. A hold is placed by hand (privacy center) or from a discipline record (a violation, or
//! the employee's objection to one), and lifted with a reason when the case ends. Never deleted; lifting is the only
//! change (database trigger). Placing and lifting need `privacy.hold.manage` for the whole company and are audited
//! with ids only (the reasons are free text: never logged, never audited).

use std::sync::Arc;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::{Database, TenantTx};
use kernel::{AppError, CivilDate, Clock, ErrorCode, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::{HOLD_MANAGE, field_error, invalid, query_failed, saudi_date};

pub const HOLD_PLACE: Action = Action::new("privacy.legal_hold.place");
pub const HOLD_LIFT: Action = Action::new("privacy.legal_hold.lift");
const ENTITY_TYPE: &str = "privacy_legal_hold";
/// Reasons, 1–500 characters.
pub const REASON_MAX: usize = 500;

/// The module: database and clock.
#[derive(Clone)]
pub struct Privacy {
    pub database: Database,
    pub clock: Arc<dyn Clock>,
}

impl Privacy {
    pub fn new(database: Database, clock: Arc<dyn Clock>) -> Self {
        Privacy { database, clock }
    }

    /// Today in Saudi Arabia.
    pub fn today(&self) -> NaiveDate {
        saudi_date(self.clock.now())
    }
}

/// Where a hold comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LegalHoldSource {
    /// Placed by hand in the privacy center.
    Manual,
    /// Placed from a discipline violation of the employee (`source_id` = the violation).
    DisciplineViolation,
    /// Placed from the employee's objection (grievance) to a violation (`source_id` = the objection).
    DisciplineObjection,
}

impl LegalHoldSource {
    pub const fn db_value(self) -> &'static str {
        match self {
            LegalHoldSource::Manual => "MANUAL",
            LegalHoldSource::DisciplineViolation => "DISCIPLINE_VIOLATION",
            LegalHoldSource::DisciplineObjection => "DISCIPLINE_OBJECTION",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "MANUAL" => Some(LegalHoldSource::Manual),
            "DISCIPLINE_VIOLATION" => Some(LegalHoldSource::DisciplineViolation),
            "DISCIPLINE_OBJECTION" => Some(LegalHoldSource::DisciplineObjection),
            _ => None,
        }
    }
}

/// A legal hold on an employee's kept personal data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LegalHold {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub source: LegalHoldSource,
    /// The violation or objection it was placed from; null for MANUAL.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub source_id: Option<Uuid>,
    pub reason: String,
    pub placed_by_membership_id: Uuid,
    pub placed_at: Timestamp,
    /// The hold ends by itself after this day; null = until lifted.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub until: Option<CivilDate>,
    /// Not lifted and not past `until`: the employee's kept positions are not deleted.
    pub active: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub lifted_by_membership_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub lifted_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub lift_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LegalHoldList {
    /// Newest first.
    pub items: Vec<LegalHold>,
}

/// A new hold.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LegalHoldInput {
    pub employee_id: Uuid,
    pub source: LegalHoldSource,
    /// Required for DISCIPLINE_VIOLATION / DISCIPLINE_OBJECTION (a case of the same employee); absent for MANUAL.
    #[serde(default)]
    pub source_id: Option<Uuid>,
    /// 1–500 characters.
    pub reason: String,
    /// Optional last day of the hold, today or later.
    #[serde(default)]
    pub until: Option<CivilDate>,
}

/// Lifting a hold when its case ended.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LegalHoldLiftInput {
    /// 1–500 characters.
    pub reason: String,
}

/// The holds of the company, or of one employee; newest first. Needs `privacy.hold.manage` (company-wide).
pub async fn list(
    privacy: &Privacy,
    caller: &Caller<'_>,
    employee_id: Option<Uuid>,
) -> Result<LegalHoldList, AppError> {
    let mut tx = privacy
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, HOLD_MANAGE).await?;
    let today = privacy.today();
    let rows = sqlx::query(LIST)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(query_failed("list legal holds"))?;
    let items = rows
        .iter()
        .map(|row| decode(row, today))
        .collect::<Result<Vec<_>, _>>()?;
    tx.commit().await?;
    Ok(LegalHoldList { items })
}

const LIST: &str = "SELECT id, employee_id, source, violation_id, objection_id, reason, placed_by_membership_id, \
     placed_at, until, lifted_by_membership_id, lifted_at, lift_reason FROM privacy_legal_holds \
     WHERE tenant_id = $1 AND ($2::uuid IS NULL OR employee_id = $2) ORDER BY placed_at DESC, id DESC LIMIT 500";

/// One hold. Needs `privacy.hold.manage` (company-wide); unknown → 404.
pub async fn get(privacy: &Privacy, caller: &Caller<'_>, id: Uuid) -> Result<LegalHold, AppError> {
    let mut tx = privacy
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, HOLD_MANAGE).await?;
    let hold = find(&mut tx, id, privacy.today())
        .await?
        .ok_or_else(AppError::not_found)?;
    tx.commit().await?;
    Ok(hold)
}

/// Places a hold. Needs `privacy.hold.manage` (company-wide). 400 `reason` INVALID_LENGTH; `source_id` REQUIRED /
/// NOT_ALLOWED / UNKNOWN_ID (not a case of this employee); `employee_id` UNKNOWN_ID; `until` IN_PAST. Audited.
pub async fn place(
    privacy: &Privacy,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &LegalHoldInput,
) -> Result<LegalHold, AppError> {
    let today = privacy.today();
    let reason = check_input(input, today)?;
    let (violation_id, objection_id) = match input.source {
        LegalHoldSource::Manual => (None, None),
        LegalHoldSource::DisciplineViolation => (input.source_id, None),
        LegalHoldSource::DisciplineObjection => (None, input.source_id),
    };
    let mut tx = privacy
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, HOLD_MANAGE).await?;
    lock_company(&mut tx).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO privacy_legal_holds (tenant_id, employee_id, source, violation_id, objection_id, reason, \
         placed_by_membership_id, until) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.employee_id)
    .bind(input.source.db_value())
    .bind(violation_id)
    .bind(objection_id)
    .bind(&reason)
    .bind(caller.principal.membership_id)
    .bind(input.until.map(|day| day.as_naive()))
    .fetch_one(&mut *tx)
    .await
    .map_err(place_failed)?;
    let event = AuditEvent {
        action: HOLD_PLACE,
        entity_type: ENTITY_TYPE,
        entity_id: Some(id),
        before: None,
        after: Some(json!({
            "employee_id": input.employee_id,
            "source": input.source.db_value(),
            "source_id": input.source_id,
            "until": input.until.map(|day| day.to_string()),
        })),
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        event,
    )
    .await?;
    let hold = find(&mut tx, id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(hold)
}

/// Lifts a hold; the next retention run may delete what it kept. Needs `privacy.hold.manage` (company-wide). 400
/// `reason` INVALID_LENGTH; 404 unknown; 409 `id` ALREADY_LIFTED. Audited.
pub async fn lift(
    privacy: &Privacy,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &LegalHoldLiftInput,
) -> Result<LegalHold, AppError> {
    let reason = check_reason(&input.reason)?;
    let mut tx = privacy
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, HOLD_MANAGE).await?;
    let lifted = sqlx::query(
        "UPDATE privacy_legal_holds SET lifted_by_membership_id = $3, lifted_at = now(), lift_reason = $4 \
         WHERE tenant_id = $1 AND id = $2 AND lifted_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(caller.principal.membership_id)
    .bind(&reason)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("lift legal hold"))?;
    let today = privacy.today();
    if lifted.rows_affected() == 0 {
        return match find(&mut tx, id, today).await? {
            Some(_) => Err(AppError {
                code: ErrorCode::Conflict,
                message: "This legal hold is already lifted.".to_owned(),
                details: vec![field_error("id", "ALREADY_LIFTED")],
            }),
            None => Err(AppError::not_found()),
        };
    }
    let event = AuditEvent {
        action: HOLD_LIFT,
        entity_type: ENTITY_TYPE,
        entity_id: Some(id),
        before: Some(json!({"lifted": false})),
        after: Some(json!({"lifted": true})),
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        event,
    )
    .await?;
    let hold = find(&mut tx, id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(hold)
}

/// Serialises placing a hold with a retention batch of the same company (transaction-scoped advisory lock): a hold
/// placed while a batch runs waits for its commit, and every later batch reads it.
pub async fn lock_company(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('privacy.legal_hold:' || $1::text, 0))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock legal holds"))?;
    Ok(())
}

/// The employees of the transaction's company with an active hold on `today` (the retention job skips all their kept
/// positions).
pub async fn held_employees(tx: &mut TenantTx, today: NaiveDate) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT DISTINCT employee_id FROM privacy_legal_holds \
         WHERE tenant_id = $1 AND lifted_at IS NULL AND (until IS NULL OR until >= $2) ORDER BY employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(today)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read active legal holds"))
}

fn check_input(input: &LegalHoldInput, today: NaiveDate) -> Result<String, AppError> {
    let mut problems = Vec::new();
    let reason = input.reason.trim();
    if reason.is_empty() || reason.chars().count() > REASON_MAX {
        problems.push(field_error("reason", "INVALID_LENGTH"));
    }
    match (input.source, input.source_id) {
        (LegalHoldSource::Manual, Some(_)) => {
            problems.push(field_error("source_id", "NOT_ALLOWED"))
        }
        (LegalHoldSource::DisciplineViolation | LegalHoldSource::DisciplineObjection, None) => {
            problems.push(field_error("source_id", "REQUIRED"));
        }
        _ => {}
    }
    if input.until.is_some_and(|until| until.as_naive() < today) {
        problems.push(field_error("until", "IN_PAST"));
    }
    if problems.is_empty() {
        Ok(reason.to_owned())
    } else {
        Err(AppError::validation(problems))
    }
}

fn check_reason(reason: &str) -> Result<String, AppError> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > REASON_MAX {
        return Err(invalid("reason", "INVALID_LENGTH"));
    }
    Ok(reason.to_owned())
}

/// A foreign key names what is unknown: the employee, or a case that is not his (or not of this company).
fn place_failed(error: sqlx::Error) -> AppError {
    let constraint = error
        .as_database_error()
        .and_then(|e| e.constraint())
        .map(str::to_owned);
    match constraint.as_deref() {
        Some("privacy_legal_holds_employee_fk") => invalid("employee_id", "UNKNOWN_ID"),
        Some("privacy_legal_holds_violation_fk" | "privacy_legal_holds_objection_fk") => {
            invalid("source_id", "UNKNOWN_ID")
        }
        _ => query_failed("insert legal hold")(error),
    }
}

async fn find(
    tx: &mut TenantTx,
    id: Uuid,
    today: NaiveDate,
) -> Result<Option<LegalHold>, AppError> {
    let row = sqlx::query(FIND)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read legal hold"))?;
    row.map(|row| decode(&row, today)).transpose()
}

const FIND: &str = "SELECT id, employee_id, source, violation_id, objection_id, reason, placed_by_membership_id, \
     placed_at, until, lifted_by_membership_id, lifted_at, lift_reason FROM privacy_legal_holds \
     WHERE tenant_id = $1 AND id = $2";

fn decode(row: &sqlx::postgres::PgRow, today: NaiveDate) -> Result<LegalHold, AppError> {
    let read = || -> Result<LegalHold, sqlx::Error> {
        let source: String = row.try_get("source")?;
        let source = LegalHoldSource::from_db(&source)
            .ok_or_else(|| sqlx::Error::Decode("unknown legal hold source".into()))?;
        let violation_id: Option<Uuid> = row.try_get("violation_id")?;
        let objection_id: Option<Uuid> = row.try_get("objection_id")?;
        let until: Option<NaiveDate> = row.try_get("until")?;
        let lifted_at: Option<DateTime<Utc>> = row.try_get("lifted_at")?;
        let placed_at: DateTime<Utc> = row.try_get("placed_at")?;
        Ok(LegalHold {
            id: row.try_get("id")?,
            employee_id: row.try_get("employee_id")?,
            source,
            source_id: violation_id.or(objection_id),
            reason: row.try_get("reason")?,
            placed_by_membership_id: row.try_get("placed_by_membership_id")?,
            placed_at: placed_at.into(),
            until: until.map(CivilDate::from_naive),
            active: lifted_at.is_none() && until.is_none_or(|until| until >= today),
            lifted_by_membership_id: row.try_get("lifted_by_membership_id")?,
            lifted_at: lifted_at.map(Into::into),
            lift_reason: row.try_get("lift_reason")?,
        })
    };
    read().map_err(query_failed("decode legal hold"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(source: LegalHoldSource, source_id: Option<Uuid>) -> LegalHoldInput {
        LegalHoldInput {
            employee_id: Uuid::nil(),
            source,
            source_id,
            reason: "  case 12  ".into(),
            until: None,
        }
    }

    fn codes(error: AppError) -> Vec<(String, String)> {
        error
            .details
            .into_iter()
            .map(|d| (d.field, d.code))
            .collect()
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 24).unwrap_or_default()
    }

    #[test]
    fn the_source_decides_whether_a_case_is_named() {
        assert_eq!(
            check_input(&input(LegalHoldSource::Manual, None), today()).ok(),
            Some("case 12".to_owned())
        );
        let case = Some(Uuid::now_v7());
        assert!(check_input(&input(LegalHoldSource::DisciplineViolation, case), today()).is_ok());
        assert!(check_input(&input(LegalHoldSource::DisciplineObjection, case), today()).is_ok());
        let refused = |source, id| check_input(&input(source, id), today()).err().map(codes);
        assert_eq!(
            refused(LegalHoldSource::Manual, case),
            Some(vec![("source_id".into(), "NOT_ALLOWED".into())])
        );
        for source in [
            LegalHoldSource::DisciplineViolation,
            LegalHoldSource::DisciplineObjection,
        ] {
            assert_eq!(
                refused(source, None),
                Some(vec![("source_id".into(), "REQUIRED".into())])
            );
        }
    }

    #[test]
    fn reason_and_end_day_are_checked_together() {
        let mut bad = input(LegalHoldSource::Manual, None);
        bad.reason = "   ".into();
        bad.until = Some(CivilDate::from_naive(
            today().pred_opt().unwrap_or_default(),
        ));
        assert_eq!(
            check_input(&bad, today()).err().map(codes),
            Some(vec![
                ("reason".into(), "INVALID_LENGTH".into()),
                ("until".into(), "IN_PAST".into())
            ])
        );
        bad.reason = "x".repeat(REASON_MAX + 1);
        bad.until = Some(CivilDate::from_naive(today()));
        assert_eq!(
            check_input(&bad, today()).err().map(codes),
            Some(vec![("reason".into(), "INVALID_LENGTH".into())])
        );
        assert!(check_reason("ended").is_ok());
        assert!(check_reason("").is_err());
    }
}
