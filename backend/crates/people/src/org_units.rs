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

/// `$1` tenant, `$2` legal entity: the units with employees of the entity (whatever their status: a
/// report of a past month covers people who left) and every unit above them, so the tree stays whole.
macro_rules! select_of_entity {
    () => {
        concat!(
            "WITH RECURSIVE kept (id, parent_id) AS ( \
               SELECT o.id, o.parent_id FROM org_units o WHERE o.tenant_id = $1 AND o.id IN ( \
                 SELECT e.org_unit_id FROM employees e WHERE e.tenant_id = $1 AND e.legal_entity_id = $2) \
               UNION \
               SELECT p.id, p.parent_id FROM org_units p JOIN kept k ON p.id = k.parent_id \
                 WHERE p.tenant_id = $1) ",
            select!(),
            " AND u.id IN (SELECT id FROM kept)"
        )
    };
}

/// Every unit. Needs `people.employee.read` company-wide.
pub async fn list(ctx: &Ctx<'_>) -> Result<OrgUnitList, AppError> {
    list_of(ctx, None).await
}

/// [`list`], or only the units where the legal entity has employees and the units above them
/// (T-0191). An entity that is unknown or another company's has none: an empty list.
pub async fn list_of(
    ctx: &Ctx<'_>,
    legal_entity_id: Option<Uuid>,
) -> Result<OrgUnitList, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_READ).await?;
    let query = match legal_entity_id {
        None => sqlx::query(concat!(select!(), " ORDER BY u.name_en, u.id"))
            .bind(tx.tenant().tenant_id.as_uuid()),
        Some(entity) => sqlx::query(concat!(select_of_entity!(), " ORDER BY u.name_en, u.id"))
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(entity),
    };
    let rows = query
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

#[cfg(test)]
mod tests {
    use access::Registry;
    use access::testing::tenant_with_roles;
    use db::testing::{TestDb, owner_tenant_tx};
    use serde_json::Value;

    use super::*;

    const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, crate::PERMISSIONS]);

    /// The pages a query read (a count, so the same on every machine).
    fn pages(plan: &Value) -> i64 {
        let read = |key: &str| plan[0]["Plan"][key].as_i64().unwrap();
        read("Shared Hit Blocks") + read("Shared Read Blocks")
    }

    /// T-0191: the filter reads no more pages than the whole list (200 units, 4,000 employees, two
    /// entities; the smaller one is in a tenth of the units). It needs no index of its own.
    #[tokio::test]
    async fn the_units_of_an_entity_cost_no_more_than_all_units() {
        let db = TestDb::create().await;
        let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
        let t = *tenant.tenant_id.as_uuid();
        let mut tx = owner_tenant_tx(db.migrator(), &tenant).await.unwrap();
        let entities: Vec<Uuid> = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
             VALUES ($1, 'منشأة', 'Small'), ($1, 'منشأة', 'Large') RETURNING id",
        )
        .bind(t)
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "WITH units AS (INSERT INTO org_units (tenant_id, code, name_ar, name_en) \
               SELECT $1, 'U' || n, 'وحدة', 'Unit ' || n FROM generate_series(1, 200) n RETURNING id, code) \
             INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
               family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id) \
             SELECT $1, units.code || '-' || n, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', \
               DATE '2020-01-01', CASE WHEN right(units.code, 1) = '0' THEN $2::uuid ELSE $3::uuid END, units.id \
             FROM units, generate_series(1, 20) n",
        )
        .bind(t)
        .bind(entities[0])
        .bind(entities[1])
        .execute(&mut *tx)
        .await
        .unwrap();
        for analyze in ["ANALYZE employees", "ANALYZE org_units"] {
            sqlx::query(analyze).execute(&mut *tx).await.unwrap();
        }
        let all: Value = sqlx::query_scalar(concat!(
            "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) ",
            select!(),
            " ORDER BY u.name_en, u.id"
        ))
        .bind(t)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let small: Value = sqlx::query_scalar(concat!(
            "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) ",
            select_of_entity!(),
            " ORDER BY u.name_en, u.id"
        ))
        .bind(t)
        .bind(entities[0])
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert!(pages(&small) <= pages(&all), "{small:#}\n{all:#}");
        tx.commit().await.unwrap();
        db.drop_database().await;
    }
}
