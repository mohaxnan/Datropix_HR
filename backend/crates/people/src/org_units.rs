//! The organisation tree: departments / sections with a parent. No cycles (checked on write).
//! A unit is deleted only when it has no child units and no employees (409 IN_USE otherwise).

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{Check, is_code, query_failed, trimmed, write_failed};
use crate::heads::OrgUnitHead;
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const ORG_UNIT_CREATE: Action = Action::new("people.org_unit.create");
pub const ORG_UNIT_UPDATE: Action = Action::new("people.org_unit.update");
pub const ORG_UNIT_DELETE: Action = Action::new("people.org_unit.delete");
const ENTITY_TYPE: &str = "org_unit";
const FIELDS: &[(&str, &str)] = &[("code", "code"), ("parent_id", "parent_id")];

/// The writable fields of an org unit (create and full replace).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct OrgUnitInput {
    /// Optional short code, unique within the company: letters, digits, `_`, `-` (1–30).
    pub code: Option<String>,
    /// 1–200 characters.
    pub name_ar: String,
    /// 1–200 characters.
    pub name_en: String,
    /// The parent unit; null for a top-level unit. A unit cannot be its own ancestor.
    pub parent_id: Option<Uuid>,
}

/// An org unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OrgUnit {
    pub id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<String>,
    pub name_ar: String,
    pub name_en: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub parent_id: Option<Uuid>,
    /// Employees directly in this unit (ACTIVE only).
    pub active_employee_count: i64,
    /// The head of the unit (T-0171); null = none. Always sent by the server.
    pub head: Option<OrgUnitHead>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Every org unit of the company (flat; build the tree from `parent_id`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OrgUnitList {
    pub items: Vec<OrgUnit>,
}

macro_rules! select {
    () => {
        "SELECT u.id, u.code, u.name_ar, u.name_en, u.parent_id, u.created_at, u.updated_at, \
         (SELECT count(*) FROM employees e WHERE e.tenant_id = u.tenant_id AND e.org_unit_id = u.id \
            AND e.status = 'ACTIVE') AS active_employee_count \
         FROM org_units u WHERE u.tenant_id = $1"
    };
}

/// Needs `people.employee.read`.
pub async fn list(ctx: &Ctx<'_>) -> Result<OrgUnitList, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_READ).await?;
    let rows = sqlx::query(concat!(select!(), " ORDER BY u.name_en, u.id"))
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_all(&mut *tx)
        .await
        .map_err(query_failed("list org units"))?;
    let mut items = rows
        .iter()
        .map(to_unit)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read org unit"))?;
    crate::heads::attach(&mut tx, &mut items).await?;
    tx.commit().await?;
    Ok(OrgUnitList { items })
}

/// Needs `people.employee.read`. 404 when not one of the company's units.
pub async fn get(ctx: &Ctx<'_>, id: Uuid) -> Result<OrgUnit, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_READ).await?;
    let unit = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    tx.commit().await?;
    Ok(unit)
}

/// Needs `people.employee.write`. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &OrgUnitInput,
) -> Result<OrgUnit, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    let input = validate(input)?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, code, name_ar, name_en, parent_id) VALUES ($1, $2, $3, $4, $5) \
         RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.code)
    .bind(&input.name_ar)
    .bind(&input.name_en)
    .bind(input.parent_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("create org unit", FIELDS))?;
    let unit = find(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    record(&mut tx, ctx, meta, ORG_UNIT_CREATE, id, None, Some(&unit)).await?;
    tx.commit().await?;
    Ok(unit)
}

/// Replaces every writable field. Needs `people.employee.write`. 400 `parent_id` CYCLE when the new
/// parent is the unit itself or one of its descendants. Audited when something changes.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &OrgUnitInput,
) -> Result<OrgUnit, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    let input = validate(input)?;
    let before = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    if let Some(parent) = input.parent_id
        && is_descendant_or_self(&mut tx, parent, id).await?
    {
        let mut check = Check::default();
        check.fail("parent_id", "CYCLE");
        check.finish()?;
    }
    sqlx::query(
        "UPDATE org_units SET code = $3, name_ar = $4, name_en = $5, parent_id = $6 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&input.code)
    .bind(&input.name_ar)
    .bind(&input.name_en)
    .bind(input.parent_id)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("update org unit", FIELDS))?;
    let after = find(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    record_change(&mut tx, ctx, meta, ORG_UNIT_UPDATE, &before, &after).await?;
    tx.commit().await?;
    Ok(after)
}

/// The audit row of a change of one unit, when something did change.
pub(crate) async fn record_change(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    before: &OrgUnit,
    after: &OrgUnit,
) -> Result<(), AppError> {
    if snapshot(before) == snapshot(after) {
        return Ok(());
    }
    record(tx, ctx, meta, action, after.id, Some(before), Some(after)).await
}

/// Needs `people.employee.write`. 409 IN_USE while child units or employees reference it.
pub async fn delete(ctx: &Ctx<'_>, meta: &RequestMeta, id: Uuid) -> Result<(), AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    let before = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    sqlx::query("DELETE FROM org_units WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(write_failed("delete org unit", &[]))?;
    record(&mut tx, ctx, meta, ORG_UNIT_DELETE, id, Some(&before), None).await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn find(tx: &mut TenantTx, id: Uuid) -> Result<Option<OrgUnit>, AppError> {
    let row = sqlx::query(concat!(select!(), " AND u.id = $2"))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find org unit"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let mut unit = to_unit(&row).map_err(query_failed("read org unit"))?;
    crate::heads::attach(tx, std::slice::from_mut(&mut unit)).await?;
    Ok(Some(unit))
}

/// True when `candidate` is `unit` or below it (walks up from the candidate).
async fn is_descendant_or_self(
    tx: &mut TenantTx,
    candidate: Uuid,
    unit: Uuid,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "WITH RECURSIVE up (id, parent_id, depth) AS ( \
           SELECT id, parent_id, 0 FROM org_units WHERE tenant_id = $1 AND id = $2 \
           UNION ALL \
           SELECT o.id, o.parent_id, up.depth + 1 FROM org_units o JOIN up ON o.id = up.parent_id \
             WHERE o.tenant_id = $1 AND up.depth < 1000) \
         SELECT EXISTS (SELECT 1 FROM up WHERE id = $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(candidate)
    .bind(unit)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check org unit cycle"))
}

struct Validated {
    code: Option<String>,
    name_ar: String,
    name_en: String,
    parent_id: Option<Uuid>,
}

fn validate(input: &OrgUnitInput) -> Result<Validated, AppError> {
    let mut check = Check::default();
    let validated = Validated {
        code: check.opt_format("code", &input.code, trimmed, is_code),
        name_ar: check.text("name_ar", &input.name_ar, 200),
        name_en: check.text("name_en", &input.name_en, 200),
        parent_id: input.parent_id,
    };
    check.finish()?;
    Ok(validated)
}

/// Without its head ([`crate::heads::attach`] adds it).
fn to_unit(row: &sqlx::postgres::PgRow) -> Result<OrgUnit, sqlx::Error> {
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    let updated_at: DateTime<Utc> = row.try_get("updated_at")?;
    Ok(OrgUnit {
        id: row.try_get("id")?,
        code: row.try_get("code")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        parent_id: row.try_get("parent_id")?,
        active_employee_count: row.try_get("active_employee_count")?,
        head: None,
        created_at: Timestamp::from(created_at),
        updated_at: Timestamp::from(updated_at),
    })
}

fn snapshot(unit: &OrgUnit) -> serde_json::Value {
    serde_json::json!({
        "code": unit.code,
        "name_ar": unit.name_ar,
        "name_en": unit.name_en,
        "parent_id": unit.parent_id,
        "head_employee_id": unit.head.as_ref().map(|head| head.employee.id),
        "head_since": unit.head.as_ref().map(|head| head.since),
    })
}

async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    before: Option<&OrgUnit>,
    after: Option<&OrgUnit>,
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
