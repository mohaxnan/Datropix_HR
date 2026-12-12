//! The asset catalog (card T-0124): what the company hands out as custody. An asset is AVAILABLE,
//! ASSIGNED (exactly one OPEN assignment, kept in step by [`crate::assignments`]) or RETIRED
//! (sold, scrapped, lost — never changes again). Nothing is deleted.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::{
    ASSET_MANAGE, ASSET_READ, Custody, clean_text, conflict, field_error, invalid, query_failed,
    unique_conflict,
};

pub const ASSET_CREATED: Action = Action::new("custody.asset.create");
pub const ASSET_UPDATED: Action = Action::new("custody.asset.update");
pub const ASSET_RETIRED: Action = Action::new("custody.asset.retire");
/// Largest book value: 10 million SAR.
pub const MAX_VALUE: i64 = 1_000_000_000;
const MAX_NOTE: usize = 500;

macro_rules! asset_columns {
    () => {
        "a.id, a.asset_code, a.category, a.name, a.serial_number, a.value, a.status, a.note, a.retired_at, \
         a.created_at, a.updated_at, o.id AS assignment_id, o.employee_id AS assignment_employee_id, \
         o.assigned_on AS assignment_assigned_on"
    };
}

/// The current (OPEN) assignment joined to the asset `a`.
macro_rules! open_join {
    () => {
        " LEFT JOIN custody_assignments o ON o.tenant_id = a.tenant_id AND o.asset_id = a.id AND o.status = 'OPEN'"
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AssetCategory {
    Laptop,
    Phone,
    Vehicle,
    AccessCard,
    SimCard,
    Key,
    Tool,
    Uniform,
    Other,
}

impl AssetCategory {
    pub const fn db_value(self) -> &'static str {
        match self {
            AssetCategory::Laptop => "LAPTOP",
            AssetCategory::Phone => "PHONE",
            AssetCategory::Vehicle => "VEHICLE",
            AssetCategory::AccessCard => "ACCESS_CARD",
            AssetCategory::SimCard => "SIM_CARD",
            AssetCategory::Key => "KEY",
            AssetCategory::Tool => "TOOL",
            AssetCategory::Uniform => "UNIFORM",
            AssetCategory::Other => "OTHER",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Some(match value {
            "LAPTOP" => AssetCategory::Laptop,
            "PHONE" => AssetCategory::Phone,
            "VEHICLE" => AssetCategory::Vehicle,
            "ACCESS_CARD" => AssetCategory::AccessCard,
            "SIM_CARD" => AssetCategory::SimCard,
            "KEY" => AssetCategory::Key,
            "TOOL" => AssetCategory::Tool,
            "UNIFORM" => AssetCategory::Uniform,
            "OTHER" => AssetCategory::Other,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AssetStatus {
    /// In stock: can be assigned.
    Available,
    /// With an employee (one OPEN assignment).
    Assigned,
    /// Sold, scrapped or written off: never changes again.
    Retired,
}

impl AssetStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            AssetStatus::Available => "AVAILABLE",
            AssetStatus::Assigned => "ASSIGNED",
            AssetStatus::Retired => "RETIRED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "AVAILABLE" => Some(AssetStatus::Available),
            "ASSIGNED" => Some(AssetStatus::Assigned),
            "RETIRED" => Some(AssetStatus::Retired),
            _ => None,
        }
    }
}

/// A custody asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Asset {
    pub id: Uuid,
    pub asset_code: String,
    pub category: AssetCategory,
    pub name: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub serial_number: Option<String>,
    /// Book value, shown on the clearance.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub value: Option<Money>,
    pub status: AssetStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    /// The OPEN assignment while ASSIGNED.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub current_assignment_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub current_employee_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assigned_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub retired_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AssetPage {
    pub items: Vec<Asset>,
    pub page: PageInfo,
}

/// A new asset.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AssetInput {
    /// The company's tag / inventory number, 1–40 characters, unique.
    pub asset_code: String,
    pub category: AssetCategory,
    /// 1–200 characters, e.g. "Dell Latitude 5440".
    pub name: String,
    /// Up to 100 characters.
    pub serial_number: Option<String>,
    /// Book value in halalas, 0 … 1 000 000 000.
    pub value: Option<Money>,
    /// Up to 500 characters.
    pub note: Option<String>,
}

/// The editable details of an asset (full replacement; the code and the status do not change here).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AssetUpdate {
    pub category: AssetCategory,
    pub name: String,
    pub serial_number: Option<String>,
    pub value: Option<Money>,
    pub note: Option<String>,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct AssetFilter {
    pub status: Option<AssetStatus>,
    pub category: Option<AssetCategory>,
}

struct Clean {
    name: String,
    serial_number: Option<String>,
    value: Option<i64>,
    note: Option<String>,
}

fn check_details(
    name: &str,
    serial_number: Option<&str>,
    value: Option<Money>,
    note: Option<&str>,
    problems: &mut Vec<kernel::FieldError>,
) -> Clean {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        problems.push(field_error("name", "INVALID_LENGTH"));
    }
    let value = value.map(Money::halalas);
    if value.is_some_and(|v| !(0..=MAX_VALUE).contains(&v)) {
        problems.push(field_error("value", "OUT_OF_RANGE"));
    }
    Clean {
        name: name.to_owned(),
        serial_number: clean_text(serial_number, "serial_number", 100, problems),
        value,
        note: clean_text(note, "note", MAX_NOTE, problems),
    }
}

fn check_input(input: &AssetInput) -> Result<(String, Clean), AppError> {
    let mut problems = Vec::new();
    let code = input.asset_code.trim();
    if code.is_empty() || code.chars().count() > 40 {
        problems.push(field_error("asset_code", "INVALID_LENGTH"));
    }
    let clean = check_details(
        &input.name,
        input.serial_number.as_deref(),
        input.value,
        input.note.as_deref(),
        &mut problems,
    );
    if problems.is_empty() {
        Ok((code.to_owned(), clean))
    } else {
        Err(AppError::validation(problems))
    }
}

// --- create / update / retire -------------------------------------------------------------------

/// Needs `custody.asset.manage` (company-wide). 409 DUPLICATE asset code. Audited.
pub async fn create(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &AssetInput,
) -> Result<Asset, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ASSET_MANAGE).await?;
    let (code, clean) = check_input(input)?;
    let id = insert(&mut tx, &code, input.category, &clean).await?;
    let created = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ASSET_CREATED,
            entity_type: "custody_asset",
            entity_id: Some(id),
            before: None,
            after: Some(audit_view(&created)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

async fn insert(
    tx: &mut TenantTx,
    code: &str,
    category: AssetCategory,
    clean: &Clean,
) -> Result<Uuid, AppError> {
    sqlx::query_scalar(
        "INSERT INTO custody_assets (tenant_id, asset_code, category, name, serial_number, value, note) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(category.db_value())
    .bind(&clean.name)
    .bind(&clean.serial_number)
    .bind(clean.value)
    .bind(&clean.note)
    .fetch_one(&mut **tx)
    .await
    .map_err(unique_conflict(
        "asset_code",
        "An asset with this code already exists.",
        "insert asset",
    ))
}

/// Needs `custody.asset.manage`. 404 unknown; 409 RETIRED. Audited (no note text).
pub async fn update(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &AssetUpdate,
) -> Result<Asset, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ASSET_MANAGE).await?;
    let mut problems = Vec::new();
    let clean = check_details(
        &input.name,
        input.serial_number.as_deref(),
        input.value,
        input.note.as_deref(),
        &mut problems,
    );
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let before = lock(&mut tx, id).await?;
    if before.status == AssetStatus::Retired {
        return Err(retired());
    }
    sqlx::query(
        "UPDATE custody_assets SET category = $3, name = $4, serial_number = $5, value = $6, note = $7 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.category.db_value())
    .bind(&clean.name)
    .bind(&clean.serial_number)
    .bind(clean.value)
    .bind(&clean.note)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update asset"))?;
    let after = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ASSET_UPDATED,
            entity_type: "custody_asset",
            entity_id: Some(id),
            before: Some(audit_view(&before)),
            after: Some(audit_view(&after)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Needs `custody.asset.manage`. 404 unknown; 409 ASSIGNED (return it first) / RETIRED. Audited.
pub async fn retire(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<Asset, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ASSET_MANAGE).await?;
    let before = lock(&mut tx, id).await?;
    match before.status {
        AssetStatus::Retired => return Err(retired()),
        AssetStatus::Assigned => {
            return Err(conflict(
                "The asset is with an employee: record its return first.",
                "status",
                "ASSIGNED",
            ));
        }
        AssetStatus::Available => {}
    }
    sqlx::query(
        "UPDATE custody_assets SET status = 'RETIRED', retired_at = now() WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("retire asset"))?;
    let after = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ASSET_RETIRED,
            entity_type: "custody_asset",
            entity_id: Some(id),
            before: Some(json!({ "status": before.status })),
            after: Some(json!({ "status": after.status })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

fn retired() -> AppError {
    conflict("A retired asset cannot change.", "status", "RETIRED")
}

/// What the audit row keeps (no free text).
fn audit_view(asset: &Asset) -> serde_json::Value {
    json!({
        "asset_code": asset.asset_code, "category": asset.category, "name": asset.name,
        "value": asset.value, "status": asset.status,
    })
}

// --- read ---------------------------------------------------------------------------------------

/// Needs `custody.asset.read` (company-wide). 404 unknown.
pub async fn get(module: &Custody, caller: &Caller<'_>, id: Uuid) -> Result<Asset, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ASSET_READ).await?;
    let asset = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    tx.commit().await?;
    Ok(asset)
}

/// Needs `custody.asset.read` (company-wide). By asset code.
pub async fn list(
    module: &Custody,
    caller: &Caller<'_>,
    filter: AssetFilter,
    page: &PageRequest,
) -> Result<AssetPage, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ASSET_READ).await?;
    let after = page.cursor.as_deref();
    if after.is_some_and(|c| c.is_empty() || c.chars().count() > 40) {
        return Err(invalid("cursor", "INVALID_VALUE"));
    }
    let rows = sqlx::query(concat!(
        "SELECT ",
        asset_columns!(),
        " FROM custody_assets a",
        open_join!(),
        " WHERE a.tenant_id = $1 \
           AND ($2::text IS NULL OR a.status = $2) AND ($3::text IS NULL OR a.category = $3) \
           AND ($4::text IS NULL OR a.asset_code > $4) \
         ORDER BY a.asset_code LIMIT $5"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.status.map(AssetStatus::db_value))
    .bind(filter.category.map(AssetCategory::db_value))
    .bind(after)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list assets"))?;
    let mut items = rows
        .iter()
        .map(to_asset)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode asset"))?;
    tx.commit().await?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => {
                PageInfo::more(last.asset_code.clone()).map_err(|_| AppError::internal())?
            }
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(AssetPage { items, page })
}

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<Asset>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        asset_columns!(),
        " FROM custody_assets a",
        open_join!(),
        " WHERE a.tenant_id = $1 AND a.id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find asset"))?;
    row.as_ref()
        .map(to_asset)
        .transpose()
        .map_err(query_failed("decode asset"))
}

/// The asset, row-locked for the rest of the transaction (404 unknown).
pub(crate) async fn lock(tx: &mut TenantTx, id: Uuid) -> Result<Asset, AppError> {
    sqlx::query("SELECT id FROM custody_assets WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock asset"))?;
    load(tx, id).await?.ok_or_else(AppError::not_found)
}

fn to_asset(row: &sqlx::postgres::PgRow) -> Result<Asset, sqlx::Error> {
    let category: String = row.try_get("category")?;
    let status: String = row.try_get("status")?;
    let at = |column: &str| -> Result<DateTime<Utc>, sqlx::Error> { row.try_get(column) };
    let retired: Option<DateTime<Utc>> = row.try_get("retired_at")?;
    let assigned_on: Option<NaiveDate> = row.try_get("assignment_assigned_on")?;
    let value: Option<i64> = row.try_get("value")?;
    Ok(Asset {
        id: row.try_get("id")?,
        asset_code: row.try_get("asset_code")?,
        category: AssetCategory::from_db(&category)
            .ok_or_else(|| sqlx::Error::Decode("unknown category".into()))?,
        name: row.try_get("name")?,
        serial_number: row.try_get("serial_number")?,
        value: value.map(Money::from_halalas),
        status: AssetStatus::from_db(&status)
            .ok_or_else(|| sqlx::Error::Decode("unknown status".into()))?,
        note: row.try_get("note")?,
        current_assignment_id: row.try_get("assignment_id")?,
        current_employee_id: row.try_get("assignment_employee_id")?,
        assigned_on: assigned_on.map(CivilDate::from_naive),
        retired_at: retired.map(Timestamp::from_datetime),
        created_at: Timestamp::from_datetime(at("created_at")?),
        updated_at: Timestamp::from_datetime(at("updated_at")?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> AssetInput {
        AssetInput {
            asset_code: " LT-001 ".into(),
            category: AssetCategory::Laptop,
            name: "Laptop".into(),
            serial_number: Some("  ".into()),
            value: Some(Money::from_halalas(450_000)),
            note: None,
        }
    }

    #[test]
    fn input_is_trimmed() {
        let (code, clean) = check_input(&input()).unwrap();
        assert_eq!(code, "LT-001");
        assert_eq!(clean.serial_number, None);
        assert_eq!(clean.value, Some(450_000));
    }

    #[test]
    fn input_problems_are_listed() {
        let mut bad = input();
        bad.asset_code = String::new();
        bad.name = "x".repeat(201);
        bad.value = Some(Money::from_halalas(-1));
        let fields: Vec<_> = check_input(&bad)
            .err()
            .unwrap()
            .details
            .into_iter()
            .map(|d| d.field)
            .collect();
        assert_eq!(fields, vec!["asset_code", "name", "value"]);
    }

    #[test]
    fn categories_round_trip() {
        for category in [
            AssetCategory::Laptop,
            AssetCategory::Phone,
            AssetCategory::Vehicle,
            AssetCategory::AccessCard,
            AssetCategory::SimCard,
            AssetCategory::Key,
            AssetCategory::Tool,
            AssetCategory::Uniform,
            AssetCategory::Other,
        ] {
            assert_eq!(AssetCategory::from_db(category.db_value()), Some(category));
            assert_eq!(
                serde_json::to_value(category).unwrap(),
                json!(category.db_value())
            );
        }
    }
}
