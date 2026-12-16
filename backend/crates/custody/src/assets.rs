//! The asset catalog (card T-0124): what the company hands out as custody. An asset is AVAILABLE,
//! ASSIGNED (exactly one OPEN assignment, kept in step by [`crate::assignments`]), in MAINTENANCE,
//! LOST (T-0154: returned as lost, never handed over again) or RETIRED (sold, scrapped — never
//! changes again). Nothing is deleted.
//!
//! [`AssetState`] says which. [`AssetStatus`] is the older, coarser value: maintenance and lost count
//! as RETIRED there, because neither can be handed over.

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
    types::{self, AssetNumberKind},
    unique_conflict,
};

pub const ASSET_CREATED: Action = Action::new("custody.asset.create");
pub const ASSET_UPDATED: Action = Action::new("custody.asset.update");
pub const ASSET_RETIRED: Action = Action::new("custody.asset.retire");
pub const ASSET_MAINTENANCE: Action = Action::new("custody.asset.maintenance");
/// Largest book value: 10 million SAR.
pub const MAX_VALUE: i64 = 1_000_000_000;
const MAX_NOTE: usize = 500;

macro_rules! asset_columns {
    () => {
        "a.id, a.asset_code, a.category, a.name, a.serial_number, a.value, a.status, a.note, a.retired_at, \
         a.created_at, a.updated_at, o.id AS assignment_id, o.employee_id AS assignment_employee_id, \
         o.assigned_on AS assignment_assigned_on, t.id AS type_ref, t.name_ar AS type_name_ar, \
         t.name_en AS type_name_en, t.number_kind AS type_number_kind"
    };
}

/// The current (OPEN) assignment and the type joined to the asset `a` (no `type_id` = the built-in
/// type of its category).
macro_rules! open_join {
    () => {
        " LEFT JOIN custody_assignments o ON o.tenant_id = a.tenant_id AND o.asset_id = a.id AND o.status = 'OPEN' \
         LEFT JOIN custody_types t ON t.tenant_id = a.tenant_id \
           AND (t.id = a.type_id OR (a.type_id IS NULL AND t.seed_code = a.category))"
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
    /// Cannot be handed over: in maintenance, lost or written off (`state` says which).
    Retired,
}

impl AssetStatus {
    /// The stored states this status covers.
    const fn states(self) -> &'static [&'static str] {
        match self {
            AssetStatus::Available => &["AVAILABLE"],
            AssetStatus::Assigned => &["ASSIGNED"],
            AssetStatus::Retired => &["MAINTENANCE", "LOST", "RETIRED"],
        }
    }
}

/// Where an asset is now (T-0154).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AssetState {
    /// In stock: can be handed over.
    Available,
    /// With an employee.
    Assigned,
    /// Being repaired or checked: back to AVAILABLE when done.
    Maintenance,
    /// Not given back (returned as LOST).
    Lost,
    /// Sold, scrapped or written off: never changes again.
    Retired,
}

impl AssetState {
    pub const fn db_value(self) -> &'static str {
        match self {
            AssetState::Available => "AVAILABLE",
            AssetState::Assigned => "ASSIGNED",
            AssetState::Maintenance => "MAINTENANCE",
            AssetState::Lost => "LOST",
            AssetState::Retired => "RETIRED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        [
            AssetState::Available,
            AssetState::Assigned,
            AssetState::Maintenance,
            AssetState::Lost,
            AssetState::Retired,
        ]
        .into_iter()
        .find(|state| state.db_value() == value)
    }

    pub const fn status(self) -> AssetStatus {
        match self {
            AssetState::Available => AssetStatus::Available,
            AssetState::Assigned => AssetStatus::Assigned,
            AssetState::Maintenance | AssetState::Lost | AssetState::Retired => {
                AssetStatus::Retired
            }
        }
    }
}

/// The type of an asset, with what its number is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AssetTypeRef {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    pub number_kind: AssetNumberKind,
}

/// A custody asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Asset {
    pub id: Uuid,
    pub asset_code: String,
    pub category: AssetCategory,
    /// The company's type of the item (absent until the types were first used).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custody_type: Option<AssetTypeRef>,
    pub name: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub serial_number: Option<String>,
    /// Book value, shown on the clearance.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub value: Option<Money>,
    /// Coarse; `state` says whether a RETIRED item is in maintenance, lost or written off.
    pub status: AssetStatus,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub state: AssetState,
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
    /// A company type of the same category; omit for the built-in type of the category.
    pub type_id: Option<Uuid>,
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
    /// A company type of the same category; omit to keep the type (or, with another category, for the
    /// built-in type of that category).
    pub type_id: Option<Uuid>,
    pub name: String,
    pub serial_number: Option<String>,
    pub value: Option<Money>,
    pub note: Option<String>,
}

/// The list filter.
#[derive(Debug, Clone, Default)]
pub struct AssetFilter {
    pub status: Option<AssetStatus>,
    pub state: Option<AssetState>,
    pub category: Option<AssetCategory>,
    pub type_id: Option<Uuid>,
    /// Part of the asset code, the number or the name.
    pub search: Option<String>,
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
    types::ensure_seeded(&mut tx).await?;
    let type_id = checked_type(&mut tx, input.type_id, input.category, None).await?;
    let id = insert(&mut tx, &code, input.category, type_id, &clean).await?;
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

/// The company type of an asset: of the same category, and not archived unless the asset already has
/// it. 400 `type_id` UNKNOWN / ARCHIVED / OTHER_CATEGORY.
async fn checked_type(
    tx: &mut TenantTx,
    type_id: Option<Uuid>,
    category: AssetCategory,
    current: Option<Uuid>,
) -> Result<Option<Uuid>, AppError> {
    let Some(id) = type_id else { return Ok(None) };
    let found = if current == Some(id) {
        types::load(tx, id).await?.ok_or_else(AppError::internal)?
    } else {
        types::usable(tx, id).await?
    };
    if found.category != category {
        return Err(invalid("type_id", "OTHER_CATEGORY"));
    }
    Ok(Some(id))
}

async fn insert(
    tx: &mut TenantTx,
    code: &str,
    category: AssetCategory,
    type_id: Option<Uuid>,
    clean: &Clean,
) -> Result<Uuid, AppError> {
    sqlx::query_scalar(
        "INSERT INTO custody_assets (tenant_id, asset_code, category, name, serial_number, value, note, type_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(category.db_value())
    .bind(&clean.name)
    .bind(&clean.serial_number)
    .bind(clean.value)
    .bind(&clean.note)
    .bind(type_id)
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
    if before.state == AssetState::Retired {
        return Err(retired());
    }
    let current = before.custody_type.as_ref().map(|t| t.id);
    // A client that does not know types yet must not lose the type by editing another field.
    let wanted = input
        .type_id
        .or(current.filter(|_| before.category == input.category));
    let type_id = checked_type(&mut tx, wanted, input.category, current).await?;
    sqlx::query(
        "UPDATE custody_assets SET category = $3, name = $4, serial_number = $5, value = $6, note = $7, \
             type_id = $8 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.category.db_value())
    .bind(&clean.name)
    .bind(&clean.serial_number)
    .bind(clean.value)
    .bind(&clean.note)
    .bind(type_id)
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
    match before.state {
        AssetState::Retired => return Err(retired()),
        AssetState::Assigned => {
            return Err(conflict(
                "The asset is with an employee: record its return first.",
                "status",
                "ASSIGNED",
            ));
        }
        AssetState::Available | AssetState::Maintenance | AssetState::Lost => {}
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
            before: Some(json!({ "status": before.state })),
            after: Some(json!({ "status": after.state })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Sends an AVAILABLE asset to maintenance (`in_maintenance`), or takes it back into stock: repaired,
/// or a LOST one that was found. Needs `custody.asset.manage`. 404 unknown; 409 NOT_AVAILABLE /
/// NOT_IN_MAINTENANCE. Audited.
pub async fn set_maintenance(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    in_maintenance: bool,
) -> Result<Asset, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ASSET_MANAGE).await?;
    let before = lock(&mut tx, id).await?;
    let (allowed, to) = if in_maintenance {
        (
            before.state == AssetState::Available,
            AssetState::Maintenance,
        )
    } else {
        (
            matches!(before.state, AssetState::Maintenance | AssetState::Lost),
            AssetState::Available,
        )
    };
    if !allowed {
        return Err(if in_maintenance {
            conflict(
                "Only an item in stock can be sent to maintenance.",
                "state",
                "NOT_AVAILABLE",
            )
        } else {
            conflict(
                "The item is neither in maintenance nor lost.",
                "state",
                "NOT_IN_MAINTENANCE",
            )
        });
    }
    set_state(&mut tx, id, to).await?;
    let after = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ASSET_MAINTENANCE,
            entity_type: "custody_asset",
            entity_id: Some(id),
            before: Some(json!({ "status": before.state })),
            after: Some(json!({ "status": after.state })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Moves a (locked) asset to `state`; RETIRED goes through [`retire`].
pub(crate) async fn set_state(
    tx: &mut TenantTx,
    id: Uuid,
    state: AssetState,
) -> Result<(), AppError> {
    sqlx::query("UPDATE custody_assets SET status = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(state.db_value())
        .execute(&mut **tx)
        .await
        .map_err(query_failed("move asset"))?;
    Ok(())
}

fn retired() -> AppError {
    conflict("A retired asset cannot change.", "status", "RETIRED")
}

/// What the audit row keeps (no free text).
fn audit_view(asset: &Asset) -> serde_json::Value {
    json!({
        "asset_code": asset.asset_code, "category": asset.category, "name": asset.name,
        "value": asset.value, "status": asset.state, "type_id": asset.custody_type.as_ref().map(|t| t.id),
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
    let search = filter
        .search
        .as_deref()
        .map(|text| text.trim().to_lowercase())
        .filter(|text| !text.is_empty());
    if search.as_deref().is_some_and(|s| s.chars().count() > 100) {
        return Err(invalid("q", "TOO_LONG"));
    }
    let rows = sqlx::query(concat!(
        "SELECT ",
        asset_columns!(),
        " FROM custody_assets a",
        open_join!(),
        " WHERE a.tenant_id = $1 \
           AND ($2::text[] IS NULL OR a.status = ANY($2)) AND ($3::text IS NULL OR a.category = $3) \
           AND ($4::text IS NULL OR a.asset_code > $4) \
           AND ($6::text IS NULL OR a.status = $6) AND ($7::uuid IS NULL OR t.id = $7) \
           AND ($8::text IS NULL OR strpos(lower(a.asset_code), $8) > 0 \
                OR strpos(lower(a.serial_number), $8) > 0 OR strpos(lower(a.name), $8) > 0) \
         ORDER BY a.asset_code LIMIT $5"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.status.map(AssetStatus::states))
    .bind(filter.category.map(AssetCategory::db_value))
    .bind(after)
    .bind(i64::from(page.limit) + 1)
    .bind(filter.state.map(AssetState::db_value))
    .bind(filter.type_id)
    .bind(search)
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

/// The joined type `t` of an asset (None: the built-in types are not seeded yet).
pub(crate) fn type_ref(row: &sqlx::postgres::PgRow) -> Result<Option<AssetTypeRef>, sqlx::Error> {
    let Some(id) = row.try_get::<Option<Uuid>, _>("type_ref")? else {
        return Ok(None);
    };
    let number: String = row.try_get("type_number_kind")?;
    Ok(Some(AssetTypeRef {
        id,
        name_ar: row.try_get("type_name_ar")?,
        name_en: row.try_get("type_name_en")?,
        number_kind: AssetNumberKind::from_db(&number)
            .ok_or_else(|| sqlx::Error::Decode("unknown number kind".into()))?,
    }))
}

fn to_asset(row: &sqlx::postgres::PgRow) -> Result<Asset, sqlx::Error> {
    let category: String = row.try_get("category")?;
    let state: String = row.try_get("status")?;
    let state =
        AssetState::from_db(&state).ok_or_else(|| sqlx::Error::Decode("unknown status".into()))?;
    let at = |column: &str| -> Result<DateTime<Utc>, sqlx::Error> { row.try_get(column) };
    let retired: Option<DateTime<Utc>> = row.try_get("retired_at")?;
    let assigned_on: Option<NaiveDate> = row.try_get("assignment_assigned_on")?;
    let value: Option<i64> = row.try_get("value")?;
    Ok(Asset {
        id: row.try_get("id")?,
        asset_code: row.try_get("asset_code")?,
        category: AssetCategory::from_db(&category)
            .ok_or_else(|| sqlx::Error::Decode("unknown category".into()))?,
        custody_type: type_ref(row)?,
        name: row.try_get("name")?,
        serial_number: row.try_get("serial_number")?,
        value: value.map(Money::from_halalas),
        status: state.status(),
        state,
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
            type_id: None,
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
    fn what_cannot_be_handed_over_reads_as_retired() {
        for state in [
            AssetState::Available,
            AssetState::Assigned,
            AssetState::Maintenance,
            AssetState::Lost,
            AssetState::Retired,
        ] {
            assert_eq!(AssetState::from_db(state.db_value()), Some(state));
            assert!(state.status().states().contains(&state.db_value()));
        }
        assert_eq!(AssetState::Maintenance.status(), AssetStatus::Retired);
        assert_eq!(AssetState::Lost.status(), AssetStatus::Retired);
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
