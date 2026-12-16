//! The company's own list of places of work (T-0200). A location is archived, never deleted: the
//! history of people who worked there keeps its name. An employee gets one through a dated
//! employment change.

use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{Check, db_text, is_code, query_failed, trimmed, write_failed};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const WORK_LOCATION_CREATE: Action = Action::new("people.work_location.create");
pub const WORK_LOCATION_UPDATE: Action = Action::new("people.work_location.update");
/// Constraint-name fragment → API field.
const FIELDS: &[(&str, &str)] = &[("code", "code")];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WorkLocationStatus {
    Active,
    Archived,
}

db_text!(WorkLocationStatus {
    Active => "ACTIVE",
    Archived => "ARCHIVED",
});

/// The writable fields of a work location (create and full replace).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct WorkLocationInput {
    /// 1–30 letters, digits, `_` or `-`; unique in the company.
    pub code: Option<String>,
    /// 1–200 characters.
    pub name_ar: String,
    /// 1–200 characters.
    pub name_en: String,
    /// 1–100 characters.
    pub city: Option<String>,
    /// ARCHIVED = nobody new can be moved there; people who are there stay. ACTIVE on creation.
    pub status: WorkLocationStatus,
}

/// A place of work of the company.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WorkLocation {
    pub id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<String>,
    pub name_ar: String,
    pub name_en: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub city: Option<String>,
    pub status: WorkLocationStatus,
    /// Active employees who work there today.
    pub active_employee_count: i64,
}

/// Every work location, active ones first, then by Arabic name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WorkLocationList {
    pub items: Vec<WorkLocation>,
}

/// Needs `people.employee.read`.
pub async fn list(ctx: &Ctx<'_>) -> Result<WorkLocationList, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    let items = read(&mut tx, None).await?;
    tx.commit().await?;
    Ok(WorkLocationList { items })
}

/// Needs `people.employee.write`. 409 DUPLICATE on `code`. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &WorkLocationInput,
) -> Result<WorkLocation, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let input = validate(input)?;
    if input.status == WorkLocationStatus::Archived {
        let mut check = Check::default();
        check.fail("status", "INVALID_VALUE");
        check.finish()?;
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO work_locations (tenant_id, code, name_ar, name_en, city) \
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.code)
    .bind(&input.name_ar)
    .bind(&input.name_en)
    .bind(&input.city)
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("create work location", FIELDS))?;
    let after = find(&mut tx, id).await?;
    let values = (None, Some(snapshot(&after)));
    record(&mut tx, ctx, meta, WORK_LOCATION_CREATE, id, values).await?;
    tx.commit().await?;
    Ok(after)
}

/// Replaces every field; archives or reopens through `status`. Needs `people.employee.write`.
/// Audited when something changes.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &WorkLocationInput,
) -> Result<WorkLocation, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let input = validate(input)?;
    let before = find(&mut tx, id).await?;
    sqlx::query(
        "UPDATE work_locations SET code = $3, name_ar = $4, name_en = $5, city = $6, status = $7 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&input.code)
    .bind(&input.name_ar)
    .bind(&input.name_en)
    .bind(&input.city)
    .bind(input.status.db_value())
    .execute(&mut *tx)
    .await
    .map_err(write_failed("update work location", FIELDS))?;
    let after = find(&mut tx, id).await?;
    if before != after {
        let values = (Some(snapshot(&before)), Some(snapshot(&after)));
        record(&mut tx, ctx, meta, WORK_LOCATION_UPDATE, id, values).await?;
    }
    tx.commit().await?;
    Ok(after)
}

fn validate(input: &WorkLocationInput) -> Result<WorkLocationInput, AppError> {
    let mut check = Check::default();
    let validated = WorkLocationInput {
        code: check.opt_format("code", &input.code, trimmed, is_code),
        name_ar: check.text("name_ar", &input.name_ar, 200),
        name_en: check.text("name_en", &input.name_en, 200),
        city: check.opt_text("city", &input.city, 100),
        status: input.status,
    };
    check.finish()?;
    Ok(validated)
}

async fn find(tx: &mut TenantTx, id: Uuid) -> Result<WorkLocation, AppError> {
    read(tx, Some(id))
        .await?
        .pop()
        .ok_or_else(AppError::not_found)
}

async fn read(tx: &mut TenantTx, id: Option<Uuid>) -> Result<Vec<WorkLocation>, AppError> {
    let rows = sqlx::query(
        "SELECT l.id, l.code, l.name_ar, l.name_en, l.city, l.status, \
           (SELECT count(*) FROM employees e WHERE e.tenant_id = l.tenant_id \
              AND e.work_location_id = l.id AND e.status = 'ACTIVE') AS active_employee_count \
         FROM work_locations l WHERE l.tenant_id = $1 AND ($2::uuid IS NULL OR l.id = $2) \
         ORDER BY l.status, l.name_ar, l.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read work locations"))?;
    rows.iter()
        .map(to_location)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read work location"))
}

fn to_location(row: &sqlx::postgres::PgRow) -> Result<WorkLocation, sqlx::Error> {
    let status: String = row.try_get("status")?;
    Ok(WorkLocation {
        id: row.try_get("id")?,
        code: row.try_get("code")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        city: row.try_get("city")?,
        status: WorkLocationStatus::from_db(&status)?,
        active_employee_count: row.try_get("active_employee_count")?,
    })
}

fn snapshot(location: &WorkLocation) -> serde_json::Value {
    serde_json::json!({
        "code": location.code,
        "name_ar": location.name_ar,
        "name_en": location.name_en,
        "city": location.city,
        "status": location.status,
    })
}

async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    (before, after): (Option<serde_json::Value>, Option<serde_json::Value>),
) -> Result<(), AppError> {
    let event = AuditEvent {
        action,
        entity_type: "work_location",
        entity_id: Some(id),
        before,
        after,
    };
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        event,
    )
    .await?;
    Ok(())
}
