//! The company's custody item types and the undertaking text (card T-0154 B2, spec 13 §11, §14).
//!
//! The 9 built-in types (one per [`AssetCategory`]) are seeded on first use ([`ensure_seeded`]), as
//! is the first, neutral undertaking. A type says what the item's number is (serial, plate, IMEI,
//! card), which accessories go with it, after how many months it is normally returned and whether
//! the employee must accept the undertaking. Types are archived, never deleted: assets keep theirs.
//! The undertaking is insert-only: every edit is a new version, so what an employee accepted stays
//! readable word for word.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, FieldError, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::assets::AssetCategory;
use crate::{
    ASSET_MANAGE, ASSET_READ, ASSIGNMENT_READ, Custody, REQUEST_SUBMIT, field_error, query_failed,
    unique_conflict,
};

pub const TYPE_CREATED: Action = Action::new("custody.type.create");
pub const TYPE_UPDATED: Action = Action::new("custody.type.update");
pub const UNDERTAKING_UPDATED: Action = Action::new("custody.undertaking.update");
const MAX_NAME: usize = 100;
const MAX_ACCESSORIES: usize = 20;
const MAX_ACCESSORY: usize = 60;

/// The neutral first undertaking (spec 13 §19 `custody.undertaking.seed`).
const SEED_UNDERTAKING_AR: &str = "أتعهّد بالمحافظة على العهدة واستخدامها لأغراض العمل، وإعادتها عند الطلب أو عند انتهاء الخدمة بالحالة التي استلمتها بها مع مراعاة الاستهلاك المعتاد.";
const SEED_UNDERTAKING_EN: &str = "I undertake to look after this item, use it for work, and return it on request or at the end of service in the condition received, allowing for normal wear.";

/// What the number of an item (`serial_number`) is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AssetNumberKind {
    Serial,
    Plate,
    Imei,
    CardNumber,
    /// Items of this type carry no number.
    None,
}

impl AssetNumberKind {
    pub const fn db_value(self) -> &'static str {
        match self {
            AssetNumberKind::Serial => "SERIAL",
            AssetNumberKind::Plate => "PLATE",
            AssetNumberKind::Imei => "IMEI",
            AssetNumberKind::CardNumber => "CARD_NUMBER",
            AssetNumberKind::None => "NONE",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        [
            AssetNumberKind::Serial,
            AssetNumberKind::Plate,
            AssetNumberKind::Imei,
            AssetNumberKind::CardNumber,
            AssetNumberKind::None,
        ]
        .into_iter()
        .find(|kind| kind.db_value() == value)
    }
}

/// A type of custody item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustodyType {
    pub id: Uuid,
    /// The built-in category the type belongs to (it never changes).
    pub category: AssetCategory,
    /// One of the 9 built-in types: it can be renamed and archived like any other.
    pub built_in: bool,
    pub name_ar: String,
    pub name_en: String,
    pub number_kind: AssetNumberKind,
    /// The employee can only confirm the receipt together with the undertaking.
    pub undertaking_required: bool,
    /// Normal time with the employee in months: the form proposes the return date from it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub return_months: Option<i32>,
    /// What normally goes with the item (a checklist for the hand-over).
    pub accessories: Vec<String>,
    /// `false` = archived: no new item or request uses it, existing items keep it.
    pub active: bool,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustodyTypeList {
    pub items: Vec<CustodyType>,
}

/// A new type of custody item.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyTypeInput {
    pub category: AssetCategory,
    /// 1–100 characters, unique in the company.
    pub name_ar: String,
    /// 1–100 characters.
    pub name_en: String,
    pub number_kind: AssetNumberKind,
    #[serde(default)]
    pub undertaking_required: bool,
    /// 1–120.
    pub return_months: Option<i32>,
    /// At most 20 names of 1–60 characters, without repeats.
    #[serde(default)]
    pub accessories: Vec<String>,
}

/// The editable fields of a type (full replacement).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyTypeUpdate {
    /// 1–100 characters, unique in the company.
    pub name_ar: String,
    /// 1–100 characters.
    pub name_en: String,
    pub number_kind: AssetNumberKind,
    pub undertaking_required: bool,
    /// 1–120.
    pub return_months: Option<i32>,
    /// At most 20 names of 1–60 characters, without repeats.
    pub accessories: Vec<String>,
    /// `false` archives the type.
    pub active: bool,
}

/// One wording of the custody undertaking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustodyUndertaking {
    /// What an acknowledgement points at.
    pub id: Uuid,
    pub version: i32,
    pub text_ar: String,
    pub text_en: String,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustodyUndertakingList {
    pub items: Vec<CustodyUndertaking>,
}

/// A new wording of the undertaking.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyUndertakingInput {
    /// 10–2000 characters.
    pub text_ar: String,
    /// 10–2000 characters.
    pub text_en: String,
}

/// (category, Arabic name, English name, number).
const SEEDS: [(AssetCategory, &str, &str, AssetNumberKind); 9] = [
    (
        AssetCategory::Laptop,
        "حاسب محمول",
        "Laptop",
        AssetNumberKind::Serial,
    ),
    (
        AssetCategory::Phone,
        "هاتف جوال",
        "Phone",
        AssetNumberKind::Imei,
    ),
    (
        AssetCategory::Vehicle,
        "مركبة",
        "Vehicle",
        AssetNumberKind::Plate,
    ),
    (
        AssetCategory::AccessCard,
        "بطاقة دخول",
        "Access card",
        AssetNumberKind::CardNumber,
    ),
    (
        AssetCategory::SimCard,
        "شريحة اتصال",
        "SIM card",
        AssetNumberKind::CardNumber,
    ),
    (AssetCategory::Key, "مفتاح", "Key", AssetNumberKind::None),
    (
        AssetCategory::Tool,
        "أداة أو معدّة",
        "Tool or equipment",
        AssetNumberKind::Serial,
    ),
    (
        AssetCategory::Uniform,
        "زي موحّد",
        "Uniform",
        AssetNumberKind::None,
    ),
    (
        AssetCategory::Other,
        "أخرى",
        "Other",
        AssetNumberKind::Serial,
    ),
];

/// Writes the built-in types and the first undertaking when they are missing. Runs in the caller's
/// transaction; concurrent first uses are safe (ON CONFLICT).
pub async fn ensure_seeded(tx: &mut TenantTx) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let missing: bool = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM custody_types WHERE tenant_id = $1 AND seed_code IS NOT NULL) < 9 \
             OR NOT EXISTS (SELECT 1 FROM custody_undertakings WHERE tenant_id = $1)",
    )
    .bind(tenant)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check custody types"))?;
    if !missing {
        return Ok(());
    }
    for (category, name_ar, name_en, number) in SEEDS {
        sqlx::query(
            "INSERT INTO custody_types (tenant_id, category, seed_code, name_ar, name_en, number_kind) \
             VALUES ($1, $2, $2, $3, $4, $5) ON CONFLICT DO NOTHING",
        )
        .bind(tenant)
        .bind(category.db_value())
        .bind(name_ar)
        .bind(name_en)
        .bind(number.db_value())
        .execute(&mut **tx)
        .await
        .map_err(query_failed("seed custody type"))?;
    }
    sqlx::query(
        "INSERT INTO custody_undertakings (tenant_id, version, text_ar, text_en) VALUES ($1, 1, $2, $3) \
         ON CONFLICT DO NOTHING",
    )
    .bind(tenant)
    .bind(SEED_UNDERTAKING_AR)
    .bind(SEED_UNDERTAKING_EN)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("seed custody undertaking"))?;
    Ok(())
}

// --- validation ---------------------------------------------------------------------------------

fn name(value: &str, field: &str, problems: &mut Vec<FieldError>) -> String {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > MAX_NAME {
        problems.push(field_error(field, "INVALID_LENGTH"));
    }
    value.to_owned()
}

/// Accessory names, trimmed: at most 20 of 1–60 characters, no repeats.
pub(crate) fn clean_accessories(
    values: &[String],
    field: &str,
    problems: &mut Vec<FieldError>,
) -> Vec<String> {
    let cleaned: Vec<String> = values.iter().map(|v| v.trim().to_owned()).collect();
    if cleaned.len() > MAX_ACCESSORIES {
        problems.push(field_error(field, "TOO_MANY"));
    } else if cleaned
        .iter()
        .any(|v| v.is_empty() || v.chars().count() > MAX_ACCESSORY)
    {
        problems.push(field_error(field, "INVALID_LENGTH"));
    } else if (1..cleaned.len()).any(|i| cleaned[..i].contains(&cleaned[i])) {
        problems.push(field_error(field, "DUPLICATE"));
    }
    cleaned
}

struct Clean {
    name_ar: String,
    name_en: String,
    accessories: Vec<String>,
}

fn check(
    name_ar: &str,
    name_en: &str,
    return_months: Option<i32>,
    accessories: &[String],
) -> Result<Clean, AppError> {
    let mut problems = Vec::new();
    let clean = Clean {
        name_ar: name(name_ar, "name_ar", &mut problems),
        name_en: name(name_en, "name_en", &mut problems),
        accessories: clean_accessories(accessories, "accessories", &mut problems),
    };
    if return_months.is_some_and(|months| !(1..=120).contains(&months)) {
        problems.push(field_error("return_months", "OUT_OF_RANGE"));
    }
    if problems.is_empty() {
        Ok(clean)
    } else {
        Err(AppError::validation(problems))
    }
}

// --- types --------------------------------------------------------------------------------------

macro_rules! type_columns {
    () => {
        "id, category, seed_code IS NOT NULL AS built_in, name_ar, name_en, number_kind, undertaking_required, \
         return_months, accessories, active, updated_at"
    };
}

/// Every type, archived ones last. For the catalog readers and for everyone who may request an item.
pub async fn list(module: &Custody, caller: &Caller<'_>) -> Result<CustodyTypeList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    if caller.grants(&mut tx, REQUEST_SUBMIT).await.is_err() {
        caller.grants(&mut tx, ASSET_READ).await?;
    }
    ensure_seeded(&mut tx).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        type_columns!(),
        " FROM custody_types WHERE tenant_id = $1 ORDER BY active DESC, seed_code IS NULL, name_ar, id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list custody types"))?;
    let items = rows
        .iter()
        .map(to_type)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode custody type"))?;
    tx.commit().await?;
    Ok(CustodyTypeList { items })
}

/// Needs `custody.asset.manage`. 409 DUPLICATE `name_ar`. Audited.
pub async fn create(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &CustodyTypeInput,
) -> Result<CustodyType, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ASSET_MANAGE).await?;
    let clean = check(
        &input.name_ar,
        &input.name_en,
        input.return_months,
        &input.accessories,
    )?;
    ensure_seeded(&mut tx).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO custody_types (tenant_id, category, name_ar, name_en, number_kind, undertaking_required, \
         return_months, accessories) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.category.db_value())
    .bind(&clean.name_ar)
    .bind(&clean.name_en)
    .bind(input.number_kind.db_value())
    .bind(input.undertaking_required)
    .bind(input.return_months)
    .bind(&clean.accessories)
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_conflict(
        "name_ar",
        "A type with this name already exists.",
        "insert custody type",
    ))?;
    let created = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    record(&mut tx, caller, meta, TYPE_CREATED, None, &created).await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `custody.asset.manage`. 404 unknown; 409 DUPLICATE `name_ar`. Audited.
pub async fn update(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CustodyTypeUpdate,
) -> Result<CustodyType, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ASSET_MANAGE).await?;
    let clean = check(
        &input.name_ar,
        &input.name_en,
        input.return_months,
        &input.accessories,
    )?;
    let before = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    sqlx::query(
        "UPDATE custody_types SET name_ar = $3, name_en = $4, number_kind = $5, undertaking_required = $6, \
         return_months = $7, accessories = $8, active = $9 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&clean.name_ar)
    .bind(&clean.name_en)
    .bind(input.number_kind.db_value())
    .bind(input.undertaking_required)
    .bind(input.return_months)
    .bind(&clean.accessories)
    .bind(input.active)
    .execute(&mut *tx)
    .await
    .map_err(unique_conflict(
        "name_ar",
        "A type with this name already exists.",
        "update custody type",
    ))?;
    let after = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    record(&mut tx, caller, meta, TYPE_UPDATED, Some(&before), &after).await?;
    tx.commit().await?;
    Ok(after)
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    before: Option<&CustodyType>,
    after: &CustodyType,
) -> Result<(), AppError> {
    let view = |t: &CustodyType| {
        json!({
            "category": t.category, "name_ar": t.name_ar, "name_en": t.name_en, "number_kind": t.number_kind,
            "undertaking_required": t.undertaking_required, "return_months": t.return_months, "active": t.active,
        })
    };
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "custody_type",
            entity_id: Some(after.id),
            before: before.map(view),
            after: Some(view(after)),
        },
    )
    .await?;
    Ok(())
}

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<CustodyType>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        type_columns!(),
        " FROM custody_types WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find custody type"))?;
    row.as_ref()
        .map(to_type)
        .transpose()
        .map_err(query_failed("decode custody type"))
}

/// An active type to file a new item or request under: 400 `type_id` UNKNOWN / ARCHIVED.
pub(crate) async fn usable(tx: &mut TenantTx, id: Uuid) -> Result<CustodyType, AppError> {
    let found = load(tx, id)
        .await?
        .ok_or_else(|| crate::invalid("type_id", "UNKNOWN"))?;
    if found.active {
        Ok(found)
    } else {
        Err(crate::invalid("type_id", "ARCHIVED"))
    }
}

fn to_type(row: &sqlx::postgres::PgRow) -> Result<CustodyType, sqlx::Error> {
    let category: String = row.try_get("category")?;
    let number: String = row.try_get("number_kind")?;
    let updated: DateTime<Utc> = row.try_get("updated_at")?;
    Ok(CustodyType {
        id: row.try_get("id")?,
        category: AssetCategory::from_db(&category)
            .ok_or_else(|| sqlx::Error::Decode("unknown category".into()))?,
        built_in: row.try_get("built_in")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        number_kind: AssetNumberKind::from_db(&number)
            .ok_or_else(|| sqlx::Error::Decode("unknown number kind".into()))?,
        undertaking_required: row.try_get("undertaking_required")?,
        return_months: row.try_get("return_months")?,
        accessories: row.try_get("accessories")?,
        active: row.try_get("active")?,
        updated_at: Timestamp::from_datetime(updated),
    })
}

// --- undertaking --------------------------------------------------------------------------------

/// The undertaking in force. For everyone who may read custody (the employee before he accepts it).
pub async fn undertaking(
    module: &Custody,
    caller: &Caller<'_>,
) -> Result<CustodyUndertaking, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ASSIGNMENT_READ).await?;
    ensure_seeded(&mut tx).await?;
    let current = current_undertaking(&mut tx).await?;
    tx.commit().await?;
    Ok(current)
}

/// Every wording the company had, newest first (at most 200). Needs `custody.asset.read`.
pub async fn undertakings(
    module: &Custody,
    caller: &Caller<'_>,
) -> Result<CustodyUndertakingList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ASSET_READ).await?;
    ensure_seeded(&mut tx).await?;
    let rows: Vec<UndertakingRow> = sqlx::query_as(
        "SELECT id, version, text_ar, text_en, created_at FROM custody_undertakings \
         WHERE tenant_id = $1 ORDER BY version DESC LIMIT 200",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list undertakings"))?;
    tx.commit().await?;
    Ok(CustodyUndertakingList {
        items: rows.into_iter().map(to_undertaking).collect(),
    })
}

/// One wording by its id, e.g. the `undertaking_id` of a receipt. For everyone who may read custody: it
/// is a text of the company about nobody. 404 unknown.
pub async fn undertaking_by_id(
    module: &Custody,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<CustodyUndertaking, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ASSIGNMENT_READ).await?;
    let found = read_undertaking(&mut tx, Some(id))
        .await?
        .ok_or_else(AppError::not_found)?;
    tx.commit().await?;
    Ok(found)
}

/// Writes a new version of the undertaking. Needs `custody.asset.manage`. Earlier acknowledgements
/// keep the wording they accepted. Audited (the version, not the text).
pub async fn update_undertaking(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &CustodyUndertakingInput,
) -> Result<CustodyUndertaking, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ASSET_MANAGE).await?;
    let mut problems = Vec::new();
    for (field, text) in [("text_ar", &input.text_ar), ("text_en", &input.text_en)] {
        if !(10..=2000).contains(&text.trim().chars().count()) {
            problems.push(field_error(field, "INVALID_LENGTH"));
        }
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    ensure_seeded(&mut tx).await?;
    let before = current_undertaking(&mut tx).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO custody_undertakings (tenant_id, version, text_ar, text_en, created_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(before.version + 1)
    .bind(input.text_ar.trim())
    .bind(input.text_en.trim())
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_conflict(
        "version",
        "The undertaking was changed at the same time: read it again.",
        "insert undertaking",
    ))?;
    let after = current_undertaking(&mut tx).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: UNDERTAKING_UPDATED,
            entity_type: "custody_undertaking",
            entity_id: Some(id),
            before: Some(json!({ "version": before.version })),
            after: Some(json!({ "version": after.version })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

pub(crate) async fn current_undertaking(tx: &mut TenantTx) -> Result<CustodyUndertaking, AppError> {
    read_undertaking(tx, None)
        .await?
        .ok_or_else(AppError::internal)
}

/// (id, version, Arabic text, English text, created).
type UndertakingRow = (Uuid, i32, String, String, DateTime<Utc>);

fn to_undertaking((id, version, text_ar, text_en, created): UndertakingRow) -> CustodyUndertaking {
    CustodyUndertaking {
        id,
        version,
        text_ar,
        text_en,
        created_at: Timestamp::from_datetime(created),
    }
}

/// The wording `id`, or the newest one.
pub(crate) async fn read_undertaking(
    tx: &mut TenantTx,
    id: Option<Uuid>,
) -> Result<Option<CustodyUndertaking>, AppError> {
    let row: Option<UndertakingRow> = sqlx::query_as(
        "SELECT id, version, text_ar, text_en, created_at FROM custody_undertakings \
         WHERE tenant_id = $1 AND ($2::uuid IS NULL OR id = $2) ORDER BY version DESC LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read undertaking"))?;
    Ok(row.map(to_undertaking))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| (*v).to_owned()).collect()
    }

    #[test]
    fn every_category_has_one_built_in_type() {
        let mut seen: Vec<&str> = SEEDS.iter().map(|s| s.0.db_value()).collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 9);
        for (_, _, _, number) in SEEDS {
            assert_eq!(AssetNumberKind::from_db(number.db_value()), Some(number));
        }
    }

    #[test]
    fn accessories_are_bounded_and_not_repeated() {
        let codes = |values: &[String]| {
            let mut problems = Vec::new();
            clean_accessories(values, "accessories", &mut problems);
            problems.into_iter().map(|p| p.code).collect::<Vec<_>>()
        };
        assert!(codes(&names(&[" شاحن ", "حقيبة"])).is_empty());
        assert_eq!(codes(&names(&["شاحن", " شاحن"])), ["DUPLICATE"]);
        assert_eq!(codes(&names(&["  "])), ["INVALID_LENGTH"]);
        let many: Vec<String> = (0..21).map(|n| n.to_string()).collect();
        assert_eq!(codes(&many), ["TOO_MANY"]);
    }

    #[test]
    fn the_first_undertaking_fits_the_column() {
        for text in [SEED_UNDERTAKING_AR, SEED_UNDERTAKING_EN] {
            assert!((10..=2000).contains(&text.chars().count()));
        }
    }
}
