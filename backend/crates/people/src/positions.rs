//! Positions (job titles ar/en + SSCO occupation code). Deleted only when no employee holds it.

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{Check, is_ssco, query_failed, trimmed, write_failed};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const POSITION_CREATE: Action = Action::new("people.position.create");
pub const POSITION_UPDATE: Action = Action::new("people.position.update");
pub const POSITION_DELETE: Action = Action::new("people.position.delete");
const ENTITY_TYPE: &str = "position";

/// The writable fields of a position (create and full replace).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PositionInput {
    /// 1–200 characters.
    pub title_ar: String,
    /// 1–200 characters.
    pub title_en: String,
    /// Saudi Standard Classification of Occupations code, 4–10 digits.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[0-9]{4,10}$"))]
    pub ssco_code: Option<String>,
}

/// A position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Position {
    pub id: Uuid,
    pub title_ar: String,
    pub title_en: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub ssco_code: Option<String>,
    /// Employees holding this position (ACTIVE only).
    pub active_employee_count: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Every position of the company, by English title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PositionList {
    pub items: Vec<Position>,
}

macro_rules! select {
    () => {
        "SELECT p.id, p.title_ar, p.title_en, p.ssco_code, p.created_at, p.updated_at, \
         (SELECT count(*) FROM employees e WHERE e.tenant_id = p.tenant_id AND e.position_id = p.id \
            AND e.status = 'ACTIVE') AS active_employee_count \
         FROM positions p WHERE p.tenant_id = $1"
    };
}

/// Needs `people.employee.read`.
pub async fn list(ctx: &Ctx<'_>) -> Result<PositionList, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_READ).await?;
    let rows = sqlx::query(concat!(select!(), " ORDER BY p.title_en, p.id"))
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_all(&mut *tx)
        .await
        .map_err(query_failed("list positions"))?;
    tx.commit().await?;
    let items = rows
        .iter()
        .map(to_position)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read position"))?;
    Ok(PositionList { items })
}

/// Needs `people.employee.read`. 404 when not one of the company's positions.
pub async fn get(ctx: &Ctx<'_>, id: Uuid) -> Result<Position, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_READ).await?;
    let position = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    tx.commit().await?;
    Ok(position)
}

/// Needs `people.employee.write`. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &PositionInput,
) -> Result<Position, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    let input = validate(input)?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO positions (tenant_id, title_ar, title_en, ssco_code) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.title_ar)
    .bind(&input.title_en)
    .bind(&input.ssco_code)
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("create position", &[]))?;
    let position = find(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    record(
        &mut tx,
        ctx,
        meta,
        POSITION_CREATE,
        id,
        None,
        Some(&position),
    )
    .await?;
    tx.commit().await?;
    Ok(position)
}

/// Replaces every writable field. Needs `people.employee.write`. Audited when something changes.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &PositionInput,
) -> Result<Position, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    let input = validate(input)?;
    let before = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    sqlx::query(
        "UPDATE positions SET title_ar = $3, title_en = $4, ssco_code = $5 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&input.title_ar)
    .bind(&input.title_en)
    .bind(&input.ssco_code)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("update position", &[]))?;
    let after = find(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    if snapshot(&before) != snapshot(&after) {
        record(
            &mut tx,
            ctx,
            meta,
            POSITION_UPDATE,
            id,
            Some(&before),
            Some(&after),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(after)
}

/// Needs `people.employee.write`. 409 IN_USE while an employee holds it.
pub async fn delete(ctx: &Ctx<'_>, meta: &RequestMeta, id: Uuid) -> Result<(), AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    let before = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    sqlx::query("DELETE FROM positions WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(write_failed("delete position", &[]))?;
    record(&mut tx, ctx, meta, POSITION_DELETE, id, Some(&before), None).await?;
    tx.commit().await?;
    Ok(())
}

async fn find(tx: &mut TenantTx, id: Uuid) -> Result<Option<Position>, AppError> {
    let row = sqlx::query(concat!(select!(), " AND p.id = $2"))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find position"))?;
    row.as_ref()
        .map(to_position)
        .transpose()
        .map_err(query_failed("read position"))
}

struct Validated {
    title_ar: String,
    title_en: String,
    ssco_code: Option<String>,
}

fn validate(input: &PositionInput) -> Result<Validated, AppError> {
    let mut check = Check::default();
    let validated = Validated {
        title_ar: check.text("title_ar", &input.title_ar, 200),
        title_en: check.text("title_en", &input.title_en, 200),
        ssco_code: check.opt_format("ssco_code", &input.ssco_code, trimmed, is_ssco),
    };
    check.finish()?;
    Ok(validated)
}

fn to_position(row: &sqlx::postgres::PgRow) -> Result<Position, sqlx::Error> {
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    let updated_at: DateTime<Utc> = row.try_get("updated_at")?;
    Ok(Position {
        id: row.try_get("id")?,
        title_ar: row.try_get("title_ar")?,
        title_en: row.try_get("title_en")?,
        ssco_code: row.try_get("ssco_code")?,
        active_employee_count: row.try_get("active_employee_count")?,
        created_at: Timestamp::from(created_at),
        updated_at: Timestamp::from(updated_at),
    })
}

fn snapshot(position: &Position) -> serde_json::Value {
    serde_json::json!({
        "title_ar": position.title_ar,
        "title_en": position.title_en,
        "ssco_code": position.ssco_code,
    })
}

async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    before: Option<&Position>,
    after: Option<&Position>,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: ENTITY_TYPE,
            entity_id: Some(id),
            before: before.map(snapshot),
            after: after.map(snapshot),
        },
    )
    .await?;
    Ok(())
}
