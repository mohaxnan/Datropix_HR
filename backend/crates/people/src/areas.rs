//! The company's own areas above its work locations (card T-0249 S2): names ar / en, an optional
//! code, the country (ISO 3166-1 alpha-3, the list of [`crate::countries`]), an optional area
//! manager and on / off. A work location belongs to at most one area
//! ([`crate::work_locations`], field `area_id`); an employee is in the area of his work location.
//!
//! An area that is switched off stays on the locations that have it and is not offered for new
//! ones (a location moved to it is refused). An area in use (by a work location) is never deleted:
//! 409 IN_USE, switch it off instead.
//!
//! Read with `people.employee.read` at any scope: names, codes and countries are the company's
//! configuration and every reader of the list needs them as filter values. What touches people
//! follows the reader's own reach: the manager is shown only when the reader may read that
//! employee, and the head count counts only the employees he may read (`limited`). Changed with
//! `people.employee.write` for the whole company. Every change is audited.
//!
//! [`manager_for`] answers the org role «manager of his area» for one employee (read by the
//! clearance tasks of T-0258 S2).

use std::collections::HashMap;

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{Check, conflict, is_code, query_failed, trimmed, write_failed};
use crate::countries::is_known_country;
use crate::insights::{EmployeeScope, refs_by_employee_or_membership, scope_of};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const AREA_CREATE: Action = Action::new("people.area.create");
pub const AREA_UPDATE: Action = Action::new("people.area.update");
pub const AREA_DELETE: Action = Action::new("people.area.delete");
const ENTITY_TYPE: &str = "area";
/// Constraint-name fragment → API field.
const FIELDS: &[(&str, &str)] = &[
    ("code", "code"),
    ("country", "country"),
    ("manager", "manager_employee_id"),
];

/// The writable fields of an area (create and full replace).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AreaInput {
    /// 1–30 letters, digits, `_` or `-`; unique in the company.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Za-z0-9_-]{1,30}$"))]
    pub code: Option<String>,
    /// 1–200 characters.
    pub name_ar: String,
    /// 1–200 characters.
    pub name_en: String,
    /// ISO 3166-1 alpha-3 code of a known country (for example SAU, ARE), as nationality.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Z]{3}$", example = "SAU"))]
    pub country: String,
    /// An ACTIVE employee of the company (when set or changed); null = none.
    pub manager_employee_id: Option<Uuid>,
    /// false = switched off: kept on the locations that have it, not offered for new ones.
    pub active: bool,
}

/// An area of the company.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Area {
    pub id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<String>,
    pub name_ar: String,
    pub name_en: String,
    /// ISO 3166-1 alpha-3.
    pub country: String,
    /// The area manager; null when there is none or when the reader may not read that employee.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub manager: Option<EmployeeRef>,
    pub active: bool,
    /// Work locations in the area (also archived ones).
    pub work_location_count: i64,
    /// ACTIVE employees who work in the area today, among those the reader may read.
    pub active_employee_count: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Every area of the company: switched-on ones first, then by Arabic name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AreaList {
    pub items: Vec<Area>,
    /// True when the reader may read only some employees: managers and counts cover only those.
    pub limited: bool,
}

/// The area as stored, before the reader's reach is applied.
struct Stored {
    id: Uuid,
    code: Option<String>,
    name_ar: String,
    name_en: String,
    country: String,
    manager_employee_id: Option<Uuid>,
    active: bool,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

/// Needs `people.employee.read` at any scope.
pub async fn list(ctx: &Ctx<'_>) -> Result<AreaList, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let grants = ctx.caller.grants(&mut tx, EMPLOYEE_READ).await?;
    let scope = scope_of(&mut tx, &ctx.caller.principal, &grants).await?;
    let rows = sqlx::query(
        "SELECT id, code, name_ar, name_en, country, manager_employee_id, active, created_at, updated_at \
         FROM areas WHERE tenant_id = $1 ORDER BY active DESC, name_ar, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list areas"))?;
    let stored = rows
        .iter()
        .map(to_stored)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read area"))?;
    let items = present(&mut tx, stored, &scope).await?;
    tx.commit().await?;
    Ok(AreaList {
        items,
        limited: !scope.is_all(),
    })
}

/// Needs `people.employee.write` for the whole company. 400 `country` INVALID_VALUE (not a known
/// country); 409 DUPLICATE on `code`; 400 `manager_employee_id` INVALID_REFERENCE / INACTIVE. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &AreaInput,
) -> Result<Area, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let input = validate(input)?;
    check_manager(&mut tx, None, input.manager_employee_id).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO areas (tenant_id, code, name_ar, name_en, country, manager_employee_id, active) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.code)
    .bind(&input.name_ar)
    .bind(&input.name_en)
    .bind(&input.country)
    .bind(input.manager_employee_id)
    .bind(input.active)
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("create area", FIELDS))?;
    let after = find(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    record(&mut tx, ctx, meta, AREA_CREATE, id, None, Some(&after)).await?;
    let area = present(&mut tx, vec![after], &EmployeeScope::All)
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(area)
}

/// Replaces every field; switches off or on through `active`. Needs `people.employee.write` for
/// the whole company. 404 unknown area; otherwise as [`create`]. Audited when something changes.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &AreaInput,
) -> Result<Area, AppError> {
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
        "UPDATE areas SET code = $3, name_ar = $4, name_en = $5, country = $6, manager_employee_id = $7, \
           active = $8 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&input.code)
    .bind(&input.name_ar)
    .bind(&input.name_en)
    .bind(&input.country)
    .bind(input.manager_employee_id)
    .bind(input.active)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("update area", FIELDS))?;
    let after = find(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    if snapshot(&before) != snapshot(&after) {
        record(
            &mut tx,
            ctx,
            meta,
            AREA_UPDATE,
            id,
            Some(&before),
            Some(&after),
        )
        .await?;
    }
    let area = present(&mut tx, vec![after], &EmployeeScope::All)
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(area)
}

/// Needs `people.employee.write` for the whole company. 404 unknown area; 409 IN_USE while a work
/// location (also an archived one) is in it. Audited.
pub async fn delete(ctx: &Ctx<'_>, meta: &RequestMeta, id: Uuid) -> Result<(), AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let before = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let in_use: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM work_locations WHERE tenant_id = $1 AND area_id = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("check area in use"))?;
    if in_use {
        return Err(conflict(
            "id",
            "IN_USE",
            "The area has work locations: switch it off instead.",
        ));
    }
    sqlx::query("DELETE FROM areas WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(write_failed("delete area", &[]))?;
    record(&mut tx, ctx, meta, AREA_DELETE, id, Some(&before), None).await?;
    tx.commit().await?;
    Ok(())
}

/// The org role «manager of his area» (T-0258 S2): the manager of the area of the employee's work
/// location, inside the caller's transaction. `None`: not an employee of this company, no work
/// location, a location without an area, or an area without a manager. The manager is returned
/// as recorded, also when he has left or is the employee himself: the caller decides what a role
/// that resolves to nobody or to the employee does. No permission check (as
/// [`crate::heads`]): the caller checks its own first.
pub async fn manager_for(tx: &mut TenantTx, employee_id: Uuid) -> Result<Option<Uuid>, AppError> {
    let manager: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT a.manager_employee_id FROM employees e \
         JOIN work_locations l ON l.tenant_id = e.tenant_id AND l.id = e.work_location_id \
         JOIN areas a ON a.tenant_id = l.tenant_id AND a.id = l.area_id \
         WHERE e.tenant_id = $1 AND e.id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find area manager"))?;
    Ok(manager.flatten())
}

/// 400 `area_id` INVALID_REFERENCE for an id that is not one of the company's areas, INACTIVE for
/// an area that is switched off. Only checked when the area of a location is set or changed: a
/// location keeps an area that was switched off after it was put there.
pub(crate) async fn check_area(
    tx: &mut TenantTx,
    before: Option<Uuid>,
    wanted: Option<Uuid>,
) -> Result<(), AppError> {
    let Some(wanted) = wanted.filter(|wanted| Some(*wanted) != before) else {
        return Ok(());
    };
    let active: Option<bool> =
        sqlx::query_scalar("SELECT active FROM areas WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(wanted)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("check area"))?;
    let mut check = Check::default();
    match active {
        None => check.fail("area_id", "INVALID_REFERENCE"),
        Some(true) => {}
        Some(false) => check.fail("area_id", "INACTIVE"),
    }
    check.finish()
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
            .map_err(query_failed("check area manager"))?;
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
        "SELECT id, code, name_ar, name_en, country, manager_employee_id, active, created_at, updated_at \
         FROM areas WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find area"))?;
    row.as_ref()
        .map(to_stored)
        .transpose()
        .map_err(query_failed("read area"))
}

/// The areas as `scope` may see them: the managers he may read, the people he may read counted.
async fn present(
    tx: &mut TenantTx,
    stored: Vec<Stored>,
    scope: &EmployeeScope,
) -> Result<Vec<Area>, AppError> {
    let ids: Vec<Uuid> = stored.iter().map(|area| area.id).collect();
    let locations: HashMap<Uuid, i64> = sqlx::query_as::<_, (Uuid, i64)>(
        "SELECT area_id, count(*) FROM work_locations \
         WHERE tenant_id = $1 AND area_id = ANY ($2) GROUP BY area_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count area work locations"))?
    .into_iter()
    .collect();
    let people: HashMap<Uuid, i64> = sqlx::query_as::<_, (Uuid, i64)>(
        "SELECT l.area_id, count(*) FROM employees e \
         JOIN work_locations l ON l.tenant_id = e.tenant_id AND l.id = e.work_location_id \
         WHERE e.tenant_id = $1 AND l.area_id = ANY ($2) AND e.status = 'ACTIVE' \
           AND ($3::uuid[] IS NULL OR e.id = ANY ($3)) \
         GROUP BY l.area_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .bind(scope.ids())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count area employees"))?
    .into_iter()
    .collect();
    let managers: Vec<Uuid> = stored
        .iter()
        .filter_map(|area| area.manager_employee_id)
        .filter(|manager| scope.covers(*manager))
        .collect();
    let refs = refs_by_employee_or_membership(tx, &managers).await?;
    Ok(stored
        .into_iter()
        .map(|area| Area {
            manager: area
                .manager_employee_id
                .filter(|manager| scope.covers(*manager))
                .and_then(|manager| refs.get(&manager).cloned()),
            work_location_count: locations.get(&area.id).copied().unwrap_or_default(),
            active_employee_count: people.get(&area.id).copied().unwrap_or_default(),
            id: area.id,
            code: area.code,
            name_ar: area.name_ar,
            name_en: area.name_en,
            country: area.country,
            active: area.active,
            created_at: Timestamp::from(area.created_at),
            updated_at: Timestamp::from(area.updated_at),
        })
        .collect())
}

#[derive(Debug)]
struct Validated {
    code: Option<String>,
    name_ar: String,
    name_en: String,
    country: String,
    manager_employee_id: Option<Uuid>,
    active: bool,
}

fn validate(input: &AreaInput) -> Result<Validated, AppError> {
    let mut check = Check::default();
    let country = input.country.trim().to_owned();
    let validated = Validated {
        code: check.opt_format("code", &input.code, trimmed, is_code),
        name_ar: check.text("name_ar", &input.name_ar, 200),
        name_en: check.text("name_en", &input.name_en, 200),
        manager_employee_id: input.manager_employee_id,
        active: input.active,
        country,
    };
    if !is_known_country(&validated.country) {
        check.fail("country", "INVALID_VALUE");
    }
    check.finish()?;
    Ok(validated)
}

fn to_stored(row: &sqlx::postgres::PgRow) -> Result<Stored, sqlx::Error> {
    Ok(Stored {
        id: row.try_get("id")?,
        code: row.try_get("code")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        country: row.try_get("country")?,
        manager_employee_id: row.try_get("manager_employee_id")?,
        active: row.try_get("active")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn snapshot(area: &Stored) -> serde_json::Value {
    serde_json::json!({
        "code": area.code,
        "name_ar": area.name_ar,
        "name_en": area.name_en,
        "country": area.country,
        "manager_employee_id": area.manager_employee_id,
        "active": area.active,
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

    fn input(code: Option<&str>, name: &str, country: &str) -> AreaInput {
        AreaInput {
            code: code.map(str::to_owned),
            name_ar: name.to_owned(),
            name_en: name.to_owned(),
            country: country.to_owned(),
            manager_employee_id: None,
            active: true,
        }
    }

    #[test]
    fn names_are_trimmed_and_codes_and_countries_checked() {
        let valid = validate(&input(Some(" WEST "), " West ", " SAU ")).unwrap();
        assert_eq!(valid.code.as_deref(), Some("WEST"));
        assert_eq!(valid.name_ar, "West");
        assert_eq!(valid.country, "SAU");
        let error = validate(&input(Some("no spaces"), " ", "XYZ")).unwrap_err();
        let fields: Vec<&str> = error.details.iter().map(|d| d.field.as_str()).collect();
        assert_eq!(fields, ["code", "name_ar", "name_en", "country"]);
        assert!(validate(&input(None, "West", "sa")).is_err());
        assert!(validate(&input(None, "West", "SA")).is_err());
    }

    #[test]
    fn the_country_and_active_keys_are_needed() {
        let parse = serde_json::from_str::<AreaInput>;
        assert!(
            parse(r#"{"code":null,"name_ar":"أ","name_en":"A","country":"ARE","manager_employee_id":null,"active":true}"#)
                .is_ok()
        );
        assert!(
            parse(r#"{"name_ar":"أ","name_en":"A","manager_employee_id":null,"active":true}"#)
                .is_err()
        );
    }
}
