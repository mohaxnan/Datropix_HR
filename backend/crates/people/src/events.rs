//! Employment history: append-only events written by the employee and contract services in the
//! same transaction as the change. Never holds identity numbers or the IBAN.

use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::query_failed;
use crate::{Ctx, EMPLOYEE_READ};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EmploymentEventType {
    Hire,
    Transfer,
    PositionChange,
    ManagerChange,
    SalaryChange,
    ContractChange,
    Termination,
}

impl EmploymentEventType {
    fn db_value(self) -> &'static str {
        match self {
            EmploymentEventType::Hire => "HIRE",
            EmploymentEventType::Transfer => "TRANSFER",
            EmploymentEventType::PositionChange => "POSITION_CHANGE",
            EmploymentEventType::ManagerChange => "MANAGER_CHANGE",
            EmploymentEventType::SalaryChange => "SALARY_CHANGE",
            EmploymentEventType::ContractChange => "CONTRACT_CHANGE",
            EmploymentEventType::Termination => "TERMINATION",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        [
            EmploymentEventType::Hire,
            EmploymentEventType::Transfer,
            EmploymentEventType::PositionChange,
            EmploymentEventType::ManagerChange,
            EmploymentEventType::SalaryChange,
            EmploymentEventType::ContractChange,
            EmploymentEventType::Termination,
        ]
        .into_iter()
        .find(|kind| kind.db_value() == value)
    }
}

/// One changed field of an event. Values are display strings (ids, dates, halalas).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FieldChange {
    pub field: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub before: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub after: Option<String>,
}

/// One entry of an employee's employment history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmploymentEvent {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub event_type: EmploymentEventType,
    pub effective_date: CivilDate,
    pub changes: Vec<FieldChange>,
    /// Why, when the line comes from a dated employment change; null otherwise.
    pub reason: Option<String>,
    pub created_at: Timestamp,
}

/// An employee's history, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmploymentEventList {
    pub items: Vec<EmploymentEvent>,
}

/// Needs `people.employee.read`. 404 when the employee is not one of the company's.
pub async fn list(ctx: &Ctx<'_>, employee_id: Uuid) -> Result<EmploymentEventList, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_READ).await?;
    crate::employees::ensure_exists(&mut tx, employee_id).await?;
    let rows = sqlx::query(
        "SELECT id, employee_id, event_type, effective_date, changes, reason, created_at \
         FROM employment_events \
         WHERE tenant_id = $1 AND employee_id = $2 ORDER BY created_at DESC, id DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list employment events"))?;
    tx.commit().await?;
    let items = rows
        .iter()
        .map(to_event)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read employment event"))?;
    Ok(EmploymentEventList { items })
}

/// Appends one event (caller's transaction).
pub(crate) async fn append(
    tx: &mut TenantTx,
    employee_id: Uuid,
    event_type: EmploymentEventType,
    effective_date: NaiveDate,
    changes: &[FieldChange],
) -> Result<(), AppError> {
    append_for(tx, employee_id, event_type, effective_date, changes, None).await
}

/// Like [`append`], with the (reason, id) of the dated change behind the line.
pub(crate) async fn append_for(
    tx: &mut TenantTx,
    employee_id: Uuid,
    event_type: EmploymentEventType,
    effective_date: NaiveDate,
    changes: &[FieldChange],
    cause: Option<(&str, Uuid)>,
) -> Result<(), AppError> {
    let changes = serde_json::to_value(changes).map_err(|_| AppError::internal())?;
    sqlx::query(
        "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date, changes, \
           reason, employment_change_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(event_type.db_value())
    .bind(effective_date)
    .bind(changes)
    .bind(cause.map(|(reason, _)| reason))
    .bind(cause.map(|(_, id)| id))
    .execute(&mut **tx)
    .await
    .map_err(query_failed("append employment event"))?;
    Ok(())
}

/// A change entry when `before != after`.
pub(crate) fn change(
    field: &str,
    before: Option<String>,
    after: Option<String>,
) -> Option<FieldChange> {
    (before != after).then(|| FieldChange {
        field: field.to_owned(),
        before,
        after,
    })
}

fn to_event(row: &sqlx::postgres::PgRow) -> Result<EmploymentEvent, sqlx::Error> {
    let event_type: String = row.try_get("event_type")?;
    let effective_date: NaiveDate = row.try_get("effective_date")?;
    let changes: serde_json::Value = row.try_get("changes")?;
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    Ok(EmploymentEvent {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        event_type: EmploymentEventType::from_db(&event_type)
            .ok_or_else(|| sqlx::Error::Decode("unknown employment event type".into()))?,
        effective_date: CivilDate::from_naive(effective_date),
        changes: serde_json::from_value(changes)
            .map_err(|error| sqlx::Error::Decode(Box::new(error)))?,
        reason: row.try_get("reason")?,
        created_at: Timestamp::from(created_at),
    })
}
