//! Employment history: append-only events written by the employee and contract services in the
//! same transaction as the change. Never holds identity numbers or the IBAN.

use access::Permission;
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::query_failed;
use crate::pay_changes::{PastNotPaid, SalaryChangeKind};
use crate::{Ctx, EMPLOYEE_READ, papers};

/// Field of a changed recurring allowance in a SALARY_CHANGE line: this and the code of the allowance.
pub(crate) const ALLOWANCE_FIELD: &str = "allowance:";
/// Who may see what recurring allowances are worth (the permission of `payroll`, which lists them).
const PAY_READ: Permission = Permission::new("payroll.run.read");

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
    /// The recurring allowances of a salary change are fields `allowance:<code>`, only for readers with
    /// `payroll.run.read`; for others the list may be empty. `later:<date>:<field>` = the change moved this amount of a pay that
    /// was recorded for a later date already.
    pub changes: Vec<FieldChange>,
    /// Why, when the line comes from a dated employment change or a salary change from a date; null otherwise.
    pub reason: Option<String>,
    /// Of a salary change: a raise, or the correction of an amount that was entered wrong. Left out when nobody said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub salary_change_kind: Option<SalaryChangeKind>,
    /// Of a raise that was agreed from an earlier day than `effective_date` and whose months between are not paid. Left out
    /// otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub past_not_paid: Option<PastNotPaid>,
    /// The dated employment change the line comes from. Left out when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employment_change_id: Option<Uuid>,
    /// Papers of the decision that can be opened or are still being checked (T-0208): `/v1/files`, owner
    /// type `employment_change_paper` with `employment_change_id`, or, for a SALARY_CHANGE or
    /// CONTRACT_CHANGE line, `employment_event_paper` with the line's own `id`.
    #[serde(default)]
    pub file_count: i64,
    /// Papers nobody can open: harmful, or the check could not be done.
    #[serde(default)]
    pub unusable_file_count: i64,
    pub created_at: Timestamp,
}

/// An employee's history, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmploymentEventList {
    pub items: Vec<EmploymentEvent>,
}

/// Needs `people.employee.read`; the recurring allowances of a salary change (`allowance:<code>`) are left out without
/// `payroll.run.read` (q970-5). 404 when the employee is not one of the company's.
pub async fn list(ctx: &Ctx<'_>, employee_id: Uuid) -> Result<EmploymentEventList, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_READ).await?;
    let sees_allowances = match ctx.caller.require(&mut tx, PAY_READ).await {
        Ok(()) => true,
        Err(error) if error.code == ErrorCode::Forbidden => false,
        Err(error) => return Err(error),
    };
    crate::employees::ensure_exists(&mut tx, employee_id).await?;
    let rows = sqlx::query(
        "SELECT e.id, e.employee_id, e.event_type, e.effective_date, e.changes, e.reason, e.employment_change_id, e.created_at, \
           p.kind, p.agreed_from, p.past_unpaid_reason \
         FROM employment_events e \
         LEFT JOIN LATERAL (SELECT c.kind, c.agreed_from, c.past_unpaid_reason FROM contract_pay_changes c \
             WHERE c.tenant_id = e.tenant_id AND c.history_event_id = e.id AND c.effective_from = e.effective_date \
             ORDER BY c.change_no LIMIT 1) p ON true \
         WHERE e.tenant_id = $1 AND e.employee_id = $2 ORDER BY e.created_at DESC, e.id DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list employment events"))?;
    let mut items = rows
        .iter()
        .map(to_event)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read employment event"))?;
    if !sees_allowances {
        for line in &mut items {
            line.changes
                .retain(|change| !change.field.starts_with(ALLOWANCE_FIELD));
        }
    }
    let lines: Vec<Uuid> = items.iter().map(|line| line.id).collect();
    let mut moves: Vec<Uuid> = items
        .iter()
        .filter_map(|line| line.employment_change_id)
        .collect();
    moves.sort_unstable();
    moves.dedup();
    let of_lines = papers::counts(&mut tx, papers::EVENT_PAPER, &lines).await?;
    let of_moves = papers::counts(&mut tx, papers::CHANGE_PAPER, &moves).await?;
    tx.commit().await?;
    for line in &mut items {
        let count = match line.employment_change_id {
            Some(id) => of_moves.get(&id),
            None => of_lines.get(&line.id),
        };
        (line.file_count, line.unusable_file_count) = count.copied().unwrap_or_default();
    }
    Ok(EmploymentEventList { items })
}

/// Appends one event (caller's transaction) and returns its id.
pub(crate) async fn append(
    tx: &mut TenantTx,
    employee_id: Uuid,
    event_type: EmploymentEventType,
    effective_date: NaiveDate,
    changes: &[FieldChange],
) -> Result<Uuid, AppError> {
    insert(
        tx,
        employee_id,
        event_type,
        effective_date,
        changes,
        (None, None),
    )
    .await
}

/// Like [`append`], with the reason HR wrote (a salary change, T-0278).
pub(crate) async fn append_with_reason(
    tx: &mut TenantTx,
    employee_id: Uuid,
    event_type: EmploymentEventType,
    effective_date: NaiveDate,
    changes: &[FieldChange],
    reason: &str,
) -> Result<Uuid, AppError> {
    insert(
        tx,
        employee_id,
        event_type,
        effective_date,
        changes,
        (Some(reason), None),
    )
    .await
}

/// Like [`append`], with the (reason, id) of the dated change behind the line.
pub(crate) async fn append_for(
    tx: &mut TenantTx,
    employee_id: Uuid,
    event_type: EmploymentEventType,
    effective_date: NaiveDate,
    changes: &[FieldChange],
    cause: Option<(&str, Uuid)>,
) -> Result<Uuid, AppError> {
    insert(
        tx,
        employee_id,
        event_type,
        effective_date,
        changes,
        (cause.map(|(reason, _)| reason), cause.map(|(_, id)| id)),
    )
    .await
}

async fn insert(
    tx: &mut TenantTx,
    employee_id: Uuid,
    event_type: EmploymentEventType,
    effective_date: NaiveDate,
    changes: &[FieldChange],
    (reason, employment_change_id): (Option<&str>, Option<Uuid>),
) -> Result<Uuid, AppError> {
    let changes = serde_json::to_value(changes).map_err(|_| AppError::internal())?;
    sqlx::query_scalar(
        "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date, changes, \
           reason, employment_change_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(event_type.db_value())
    .bind(effective_date)
    .bind(changes)
    .bind(reason)
    .bind(employment_change_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("append employment event"))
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
    let kind: Option<String> = row.try_get("kind")?;
    let agreed_from: Option<NaiveDate> = row.try_get("agreed_from")?;
    let not_paid: Option<String> = row.try_get("past_unpaid_reason")?;
    let past_not_paid = agreed_from.zip(not_paid).map(|(day, reason)| PastNotPaid {
        agreed_from: CivilDate::from_naive(day),
        reason,
    });
    Ok(EmploymentEvent {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        event_type: EmploymentEventType::from_db(&event_type)
            .ok_or_else(|| sqlx::Error::Decode("unknown employment event type".into()))?,
        effective_date: CivilDate::from_naive(effective_date),
        changes: serde_json::from_value(changes)
            .map_err(|error| sqlx::Error::Decode(Box::new(error)))?,
        reason: row.try_get("reason")?,
        salary_change_kind: kind
            .map(|kind| {
                SalaryChangeKind::from_db(&kind)
                    .ok_or_else(|| sqlx::Error::Decode("unknown kind of a salary change".into()))
            })
            .transpose()?,
        past_not_paid,
        employment_change_id: row.try_get("employment_change_id")?,
        file_count: 0,
        unusable_file_count: 0,
        created_at: Timestamp::from(created_at),
    })
}
