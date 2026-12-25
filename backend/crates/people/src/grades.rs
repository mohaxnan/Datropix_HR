//! The company's own grades (card T-0249 S1): names ar / en, an optional code, the place in the
//! company's own ladder (`sort_order`, ties allowed) and on / off. An employee gets one through a
//! dated employment change ([`crate::employment_changes`], field GRADE) or when he is created.
//!
//! A grade that is switched off stays on the files that have it and is not offered for new ones
//! (a change to it is refused). A grade in use (by an employee or by a change, also a past one) is
//! never deleted: 409 IN_USE, switch it off instead.
//!
//! Read with `people.employee.read` at any scope (the head count covers only the employees the
//! reader may read, `limited`); changed with `people.employee.write` for the whole company. Every
//! change is audited.

use std::collections::HashMap;

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{Check, conflict, is_code, query_failed, trimmed, write_failed};
use crate::insights::{EmployeeScope, scope_of};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const GRADE_CREATE: Action = Action::new("people.grade.create");
pub const GRADE_UPDATE: Action = Action::new("people.grade.update");
pub const GRADE_DELETE: Action = Action::new("people.grade.delete");
const ENTITY_TYPE: &str = "grade";
/// Constraint-name fragment → API field.
const FIELDS: &[(&str, &str)] = &[("code", "code")];
/// The last place of the ladder.
pub const MAX_SORT_ORDER: i32 = 999;

/// The writable fields of a grade (create and full replace).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct GradeInput {
    /// 1–30 letters, digits, `_` or `-`; unique in the company.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Za-z0-9_-]{1,30}$"))]
    pub code: Option<String>,
    /// 1–200 characters.
    pub name_ar: String,
    /// 1–200 characters.
    pub name_en: String,
    /// The place in the company's ladder, 1–999 (the list is in this order; ties by name).
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 999))]
    pub sort_order: i32,
    /// false = switched off: kept on the files that have it, not offered for new ones.
    pub active: bool,
}

/// A grade of the company.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Grade {
    pub id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<String>,
    pub name_ar: String,
    pub name_en: String,
    pub sort_order: i32,
    pub active: bool,
    /// ACTIVE employees with this grade today, among those the reader may read.
    pub active_employee_count: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Every grade of the company, in the company's order (`sort_order`, then Arabic name).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GradeList {
    pub items: Vec<Grade>,
    /// True when the reader may read only some employees: counts cover only those.
    pub limited: bool,
}

macro_rules! select {
    () => {
        "SELECT id, code, name_ar, name_en, sort_order, active, created_at, updated_at \
         FROM grades WHERE tenant_id = $1"
    };
}

/// Needs `people.employee.read` at any scope.
pub async fn list(ctx: &Ctx<'_>) -> Result<GradeList, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let grants = ctx.caller.grants(&mut tx, EMPLOYEE_READ).await?;
    let scope = scope_of(&mut tx, &ctx.caller.principal, &grants).await?;
    let rows = sqlx::query(concat!(select!(), " ORDER BY sort_order, name_ar, id"))
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_all(&mut *tx)
        .await
        .map_err(query_failed("list grades"))?;
    let mut items = rows
        .iter()
        .map(to_grade)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read grade"))?;
    count(&mut tx, &mut items, &scope).await?;
    tx.commit().await?;
    Ok(GradeList {
        items,
        limited: !scope.is_all(),
    })
}

/// Needs `people.employee.write` for the whole company. 409 DUPLICATE on `code`. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &GradeInput,
) -> Result<Grade, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let input = validate(input)?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO grades (tenant_id, code, name_ar, name_en, sort_order, active) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.code)
    .bind(&input.name_ar)
    .bind(&input.name_en)
    .bind(input.sort_order)
    .bind(input.active)
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("create grade", FIELDS))?;
    let after = find(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    record(&mut tx, ctx, meta, GRADE_CREATE, id, None, Some(&after)).await?;
    tx.commit().await?;
    Ok(after)
}

/// Replaces every field; switches off or on through `active`. Needs `people.employee.write` for
/// the whole company. 404 unknown grade; 409 DUPLICATE on `code`. Audited when something changes.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &GradeInput,
) -> Result<Grade, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let input = validate(input)?;
    let before = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    sqlx::query(
        "UPDATE grades SET code = $3, name_ar = $4, name_en = $5, sort_order = $6, active = $7 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&input.code)
    .bind(&input.name_ar)
    .bind(&input.name_en)
    .bind(input.sort_order)
    .bind(input.active)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("update grade", FIELDS))?;
    let after = find(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    if snapshot(&before) != snapshot(&after) {
        record(
            &mut tx,
            ctx,
            meta,
            GRADE_UPDATE,
            id,
            Some(&before),
            Some(&after),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(after)
}

/// Needs `people.employee.write` for the whole company. 404 unknown grade; 409 IN_USE while an
/// employee or an employment change (also a past one) names it. Audited.
pub async fn delete(ctx: &Ctx<'_>, meta: &RequestMeta, id: Uuid) -> Result<(), AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let before = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let in_use: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM employees WHERE tenant_id = $1 AND grade_id = $2) \
             OR EXISTS (SELECT 1 FROM employment_changes WHERE tenant_id = $1 AND grade_id = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("check grade in use"))?;
    if in_use {
        return Err(conflict(
            "id",
            "IN_USE",
            "The grade is in use: switch it off instead.",
        ));
    }
    sqlx::query("DELETE FROM grades WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(write_failed("delete grade", &[]))?;
    record(&mut tx, ctx, meta, GRADE_DELETE, id, Some(&before), None).await?;
    tx.commit().await?;
    Ok(())
}

/// A grade with the count of every ACTIVE employee (the writer reads the whole company).
async fn find(tx: &mut TenantTx, id: Uuid) -> Result<Option<Grade>, AppError> {
    let row = sqlx::query(concat!(select!(), " AND id = $2"))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find grade"))?;
    let Some(mut grade) = row
        .as_ref()
        .map(to_grade)
        .transpose()
        .map_err(query_failed("read grade"))?
    else {
        return Ok(None);
    };
    count(tx, std::slice::from_mut(&mut grade), &EmployeeScope::All).await?;
    Ok(Some(grade))
}

/// Fills `active_employee_count` with the ACTIVE employees `scope` may read.
async fn count(
    tx: &mut TenantTx,
    grades: &mut [Grade],
    scope: &EmployeeScope,
) -> Result<(), AppError> {
    let ids: Vec<Uuid> = grades.iter().map(|grade| grade.id).collect();
    let counts: HashMap<Uuid, i64> = sqlx::query_as::<_, (Uuid, i64)>(
        "SELECT grade_id, count(*) FROM employees \
         WHERE tenant_id = $1 AND grade_id = ANY ($2) AND status = 'ACTIVE' \
           AND ($3::uuid[] IS NULL OR id = ANY ($3)) \
         GROUP BY grade_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .bind(scope.ids())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count grade employees"))?
    .into_iter()
    .collect();
    for grade in grades {
        grade.active_employee_count = counts.get(&grade.id).copied().unwrap_or_default();
    }
    Ok(())
}

#[derive(Debug)]
struct Validated {
    code: Option<String>,
    name_ar: String,
    name_en: String,
    sort_order: i32,
    active: bool,
}

fn validate(input: &GradeInput) -> Result<Validated, AppError> {
    let mut check = Check::default();
    if !(1..=MAX_SORT_ORDER).contains(&input.sort_order) {
        check.fail("sort_order", "INVALID_VALUE");
    }
    let validated = Validated {
        code: check.opt_format("code", &input.code, trimmed, is_code),
        name_ar: check.text("name_ar", &input.name_ar, 200),
        name_en: check.text("name_en", &input.name_en, 200),
        sort_order: input.sort_order,
        active: input.active,
    };
    check.finish()?;
    Ok(validated)
}

fn to_grade(row: &sqlx::postgres::PgRow) -> Result<Grade, sqlx::Error> {
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    let updated_at: DateTime<Utc> = row.try_get("updated_at")?;
    Ok(Grade {
        id: row.try_get("id")?,
        code: row.try_get("code")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        sort_order: row.try_get("sort_order")?,
        active: row.try_get("active")?,
        active_employee_count: 0,
        created_at: Timestamp::from(created_at),
        updated_at: Timestamp::from(updated_at),
    })
}

fn snapshot(grade: &Grade) -> serde_json::Value {
    serde_json::json!({
        "code": grade.code,
        "name_ar": grade.name_ar,
        "name_en": grade.name_en,
        "sort_order": grade.sort_order,
        "active": grade.active,
    })
}

async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    before: Option<&Grade>,
    after: Option<&Grade>,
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

    fn input(sort_order: i32) -> GradeInput {
        GradeInput {
            code: Some(" G7 ".to_owned()),
            name_ar: " السابعة ".to_owned(),
            name_en: "Seventh".to_owned(),
            sort_order,
            active: true,
        }
    }

    #[test]
    fn the_place_in_the_ladder_is_one_to_999() {
        let valid = validate(&input(7)).unwrap();
        assert_eq!(valid.code.as_deref(), Some("G7"));
        assert_eq!(valid.name_ar, "السابعة");
        for wrong in [0, -1, 1000] {
            let error = validate(&input(wrong)).unwrap_err();
            assert_eq!(error.details[0].field, "sort_order", "{wrong}");
        }
        assert!(validate(&input(MAX_SORT_ORDER)).is_ok());
    }
}
