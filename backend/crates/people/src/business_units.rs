//! The company's own business units (card T-0249 S1): names ar / en, an optional code, an optional
//! manager and on / off. An employee gets one through a dated employment change
//! ([`crate::employment_changes`], field BUSINESS_UNIT) or when he is created.
//!
//! A unit that is switched off stays on the files that have it and is not offered for new ones
//! (a change to it is refused). A unit in use (by an employee or by a change, also a past one) is
//! never deleted: 409 IN_USE, switch it off instead.
//!
//! Read with `people.employee.read` at any scope: names and codes are the company's configuration
//! and every reader of the list needs them as filter values. What touches people follows the
//! reader's own reach: the manager is shown only when the reader may read that employee, and the
//! head count counts only the employees he may read (`limited`). Changed with
//! `people.employee.write` for the whole company. Every change is audited.

use std::collections::HashMap;

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{Check, conflict, is_code, query_failed, trimmed, write_failed};
use crate::insights::{EmployeeScope, refs_by_employee_or_membership, scope_of};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const BUSINESS_UNIT_CREATE: Action = Action::new("people.business_unit.create");
pub const BUSINESS_UNIT_UPDATE: Action = Action::new("people.business_unit.update");
pub const BUSINESS_UNIT_DELETE: Action = Action::new("people.business_unit.delete");
const ENTITY_TYPE: &str = "business_unit";
/// Constraint-name fragment → API field.
const FIELDS: &[(&str, &str)] = &[("code", "code"), ("manager", "manager_employee_id")];

/// The writable fields of a business unit (create and full replace).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct BusinessUnitInput {
    /// 1–30 letters, digits, `_` or `-`; unique in the company.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Za-z0-9_-]{1,30}$"))]
    pub code: Option<String>,
    /// 1–200 characters.
    pub name_ar: String,
    /// 1–200 characters.
    pub name_en: String,
    /// An ACTIVE employee of the company (when set or changed); null = none.
    pub manager_employee_id: Option<Uuid>,
    /// false = switched off: kept on the files that have it, not offered for new ones.
    pub active: bool,
}

/// A business unit of the company.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BusinessUnit {
    pub id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<String>,
    pub name_ar: String,
    pub name_en: String,
    /// The manager; null when there is none or when the reader may not read that employee.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub manager: Option<EmployeeRef>,
    pub active: bool,
    /// ACTIVE employees in the unit today, among those the reader may read.
    pub active_employee_count: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Every business unit of the company: switched-on ones first, then by Arabic name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BusinessUnitList {
    pub items: Vec<BusinessUnit>,
    /// True when the reader may read only some employees: managers and counts cover only those.
    pub limited: bool,
}

/// The unit as stored, before the reader's reach is applied.
struct Stored {
    id: Uuid,
    code: Option<String>,
    name_ar: String,
    name_en: String,
    manager_employee_id: Option<Uuid>,
    active: bool,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

/// Needs `people.employee.read` at any scope.
pub async fn list(ctx: &Ctx<'_>) -> Result<BusinessUnitList, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let grants = ctx.caller.grants(&mut tx, EMPLOYEE_READ).await?;
    let scope = scope_of(&mut tx, &ctx.caller.principal, &grants).await?;
    let rows = sqlx::query(
        "SELECT id, code, name_ar, name_en, manager_employee_id, active, created_at, updated_at \
         FROM business_units WHERE tenant_id = $1 ORDER BY active DESC, name_ar, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list business units"))?;
    let stored = rows
        .iter()
        .map(to_stored)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read business unit"))?;
    let items = present(&mut tx, stored, &scope).await?;
    tx.commit().await?;
    Ok(BusinessUnitList {
        items,
        limited: !scope.is_all(),
    })
}

/// Needs `people.employee.write` for the whole company. 409 DUPLICATE on `code`; 400
/// `manager_employee_id` INVALID_REFERENCE / INACTIVE. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &BusinessUnitInput,
) -> Result<BusinessUnit, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let input = validate(input)?;
    check_manager(&mut tx, None, input.manager_employee_id).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO business_units (tenant_id, code, name_ar, name_en, manager_employee_id, active) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.code)
    .bind(&input.name_ar)
    .bind(&input.name_en)
    .bind(input.manager_employee_id)
    .bind(input.active)
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("create business unit", FIELDS))?;
    let after = find(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    record(
        &mut tx,
        ctx,
        meta,
        BUSINESS_UNIT_CREATE,
        id,
        None,
        Some(&after),
    )
    .await?;
    let unit = present(&mut tx, vec![after], &EmployeeScope::All)
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(unit)
}

/// Replaces every field; switches off or on through `active`. Needs `people.employee.write` for
/// the whole company. 404 unknown unit; otherwise as [`create`]. Audited when something changes.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &BusinessUnitInput,
) -> Result<BusinessUnit, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let input = validate(input)?;
    let before = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    check_manager(
        &mut tx,
        before.manager_employee_id,
        input.manager_employee_id,
    )
    .await?;
    sqlx::query(
        "UPDATE business_units SET code = $3, name_ar = $4, name_en = $5, manager_employee_id = $6, active = $7 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&input.code)
    .bind(&input.name_ar)
    .bind(&input.name_en)
    .bind(input.manager_employee_id)
    .bind(input.active)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("update business unit", FIELDS))?;
    let after = find(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    if snapshot(&before) != snapshot(&after) {
        record(
            &mut tx,
            ctx,
            meta,
            BUSINESS_UNIT_UPDATE,
            id,
            Some(&before),
            Some(&after),
        )
        .await?;
    }
    let unit = present(&mut tx, vec![after], &EmployeeScope::All)
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(unit)
}

/// Needs `people.employee.write` for the whole company. 404 unknown unit; 409 IN_USE while an
/// employee or an employment change (also a past one) names it. Audited.
pub async fn delete(ctx: &Ctx<'_>, meta: &RequestMeta, id: Uuid) -> Result<(), AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let before = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let in_use: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM employees WHERE tenant_id = $1 AND business_unit_id = $2) \
             OR EXISTS (SELECT 1 FROM employment_changes WHERE tenant_id = $1 AND business_unit_id = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("check business unit in use"))?;
    if in_use {
        return Err(conflict(
            "id",
            "IN_USE",
            "The business unit is in use: switch it off instead.",
        ));
    }
    sqlx::query("DELETE FROM business_units WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(write_failed("delete business unit", &[]))?;
    record(
        &mut tx,
        ctx,
        meta,
        BUSINESS_UNIT_DELETE,
        id,
        Some(&before),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// 400 `manager_employee_id` INVALID_REFERENCE for an id that is not one of the company's
/// employees, INACTIVE for a new manager who is not ACTIVE (a manager who left stays until
/// someone changes him).
async fn check_manager(
    tx: &mut TenantTx,
    before: Option<Uuid>,
    wanted: Option<Uuid>,
) -> Result<(), AppError> {
    let Some(wanted) = wanted.filter(|wanted| Some(*wanted) != before) else {
        return Ok(());
    };
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM employees WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(wanted)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("check business unit manager"))?;
    let mut check = Check::default();
    match status.as_deref() {
        None => check.fail("manager_employee_id", "INVALID_REFERENCE"),
        Some("ACTIVE") => {}
        Some(_) => check.fail("manager_employee_id", "INACTIVE"),
    }
    check.finish()
}

async fn find(tx: &mut TenantTx, id: Uuid) -> Result<Option<Stored>, AppError> {
    let row = sqlx::query(
        "SELECT id, code, name_ar, name_en, manager_employee_id, active, created_at, updated_at \
         FROM business_units WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find business unit"))?;
    row.as_ref()
        .map(to_stored)
        .transpose()
        .map_err(query_failed("read business unit"))
}

/// The units as `scope` may see them: the managers he may read, the people he may read counted.
async fn present(
    tx: &mut TenantTx,
    stored: Vec<Stored>,
    scope: &EmployeeScope,
) -> Result<Vec<BusinessUnit>, AppError> {
    let ids: Vec<Uuid> = stored.iter().map(|unit| unit.id).collect();
    let counts: HashMap<Uuid, i64> = sqlx::query_as::<_, (Uuid, i64)>(
        "SELECT business_unit_id, count(*) FROM employees \
         WHERE tenant_id = $1 AND business_unit_id = ANY ($2) AND status = 'ACTIVE' \
           AND ($3::uuid[] IS NULL OR id = ANY ($3)) \
         GROUP BY business_unit_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .bind(scope.ids())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count business unit employees"))?
    .into_iter()
    .collect();
    let managers: Vec<Uuid> = stored
        .iter()
        .filter_map(|unit| unit.manager_employee_id)
        .filter(|manager| scope.covers(*manager))
        .collect();
    let people = refs_by_employee_or_membership(tx, &managers).await?;
    Ok(stored
        .into_iter()
        .map(|unit| BusinessUnit {
            manager: unit
                .manager_employee_id
                .filter(|manager| scope.covers(*manager))
                .and_then(|manager| people.get(&manager).cloned()),
            active_employee_count: counts.get(&unit.id).copied().unwrap_or_default(),
            id: unit.id,
            code: unit.code,
            name_ar: unit.name_ar,
            name_en: unit.name_en,
            active: unit.active,
            created_at: Timestamp::from(unit.created_at),
            updated_at: Timestamp::from(unit.updated_at),
        })
        .collect())
}

#[derive(Debug)]
struct Validated {
    code: Option<String>,
    name_ar: String,
    name_en: String,
    manager_employee_id: Option<Uuid>,
    active: bool,
}

fn validate(input: &BusinessUnitInput) -> Result<Validated, AppError> {
    let mut check = Check::default();
    let validated = Validated {
        code: check.opt_format("code", &input.code, trimmed, is_code),
        name_ar: check.text("name_ar", &input.name_ar, 200),
        name_en: check.text("name_en", &input.name_en, 200),
        manager_employee_id: input.manager_employee_id,
        active: input.active,
    };
    check.finish()?;
    Ok(validated)
}

fn to_stored(row: &sqlx::postgres::PgRow) -> Result<Stored, sqlx::Error> {
    Ok(Stored {
        id: row.try_get("id")?,
        code: row.try_get("code")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        manager_employee_id: row.try_get("manager_employee_id")?,
        active: row.try_get("active")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn snapshot(unit: &Stored) -> serde_json::Value {
    serde_json::json!({
        "code": unit.code,
        "name_ar": unit.name_ar,
        "name_en": unit.name_en,
        "manager_employee_id": unit.manager_employee_id,
        "active": unit.active,
    })
}

async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    before: Option<&Stored>,
    after: Option<&Stored>,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn input(code: Option<&str>, name: &str) -> BusinessUnitInput {
        BusinessUnitInput {
            code: code.map(str::to_owned),
            name_ar: name.to_owned(),
            name_en: name.to_owned(),
            manager_employee_id: None,
            active: true,
        }
    }

    #[test]
    fn names_are_trimmed_and_codes_checked() {
        let valid = validate(&input(Some(" RETAIL "), " Retail ")).unwrap();
        assert_eq!(valid.code.as_deref(), Some("RETAIL"));
        assert_eq!(valid.name_ar, "Retail");
        let error = validate(&input(Some("no spaces"), " ")).unwrap_err();
        let fields: Vec<&str> = error.details.iter().map(|d| d.field.as_str()).collect();
        assert_eq!(fields, ["code", "name_ar", "name_en"]);
        assert!(validate(&input(None, &"x".repeat(201))).is_err());
    }

    #[test]
    fn the_active_key_is_needed() {
        let parse = serde_json::from_str::<BusinessUnitInput>;
        assert!(
            parse(r#"{"code":null,"name_ar":"أ","name_en":"A","manager_employee_id":null,"active":true}"#)
                .is_ok()
        );
        assert!(parse(r#"{"name_ar":"أ","name_en":"A"}"#).is_err());
    }
}
