//! How serious a violation can be (T-0327): a list of the company, each a code with a name in Arabic and in English, its place
//! in the order and whether it is still offered. The three it starts with are only a start: the company renames them, adds
//! others and switches off what it does not use. Nothing is deleted, because rules, violations and reports hold the code.

use std::collections::HashMap;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::categories::{check_names, code_ok, require_reader};
use crate::{Discipline, RULE_MANAGE, conflict, ensure_setup, field_error, invalid, query_failed};

pub const SEVERITY_CREATED: Action = Action::new("discipline.severity.create");
pub const SEVERITY_UPDATED: Action = Action::new("discipline.severity.update");

/// What a company starts with: (code, Arabic, English, place).
const DEFAULT_SEVERITIES: [(&str, &str, &str, i32); 3] = [
    ("LOW", "منخفضة", "Low", 10),
    ("MEDIUM", "متوسطة", "Medium", 20),
    ("HIGH", "عالية", "High", 30),
];
/// Room left behind the last one for another.
const STEP: i32 = 10;
const MAX_POSITION: i32 = 1_000_000;

/// The code of a severity of `/v1/discipline/severities`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ViolationSeverity(String);

impl ViolationSeverity {
    pub fn new(code: impl Into<String>) -> Self {
        ViolationSeverity(code.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The column `severity` of `row`.
    pub(crate) fn from_row(row: &sqlx::postgres::PgRow) -> Result<Option<Self>, sqlx::Error> {
        Ok(row.try_get::<Option<String>, _>("severity")?.map(Self))
    }
}

#[cfg(feature = "openapi")]
impl utoipa::PartialSchema for ViolationSeverity {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        utoipa::openapi::schema::ObjectBuilder::new()
            .schema_type(utoipa::openapi::schema::Type::String)
            .pattern(Some("^[A-Z][A-Z0-9_]{1,39}$"))
            .description(Some(
                "How serious a violation is: the code of a severity of `/v1/discipline/severities`.",
            ))
            .into()
    }
}
#[cfg(feature = "openapi")]
impl utoipa::ToSchema for ViolationSeverity {}

/// How serious a violation can be, in the words of the company.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationSeverityLevel {
    /// What `severity` of a rule, a violation and a report holds.
    pub code: ViolationSeverity,
    pub name_ar: String,
    pub name_en: String,
    /// The least serious has the lowest.
    pub position: i32,
    /// Switched off, it is not offered any more; what holds it keeps it.
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationSeverityLevelList {
    pub items: Vec<ViolationSeverityLevel>,
}

/// A new severity.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ViolationSeverityLevelInput {
    /// `^[A-Z][A-Z0-9_]{1,39}$`, unique in the company. Omitted or null: the server makes one.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Z][A-Z0-9_]{1,39}$"))]
    pub code: Option<String>,
    /// 1–100 characters.
    pub name_ar: String,
    /// 1–100 characters.
    pub name_en: String,
    /// 0–1000000. Omitted or null: behind the most serious one.
    pub position: Option<i32>,
}

/// What a severity is called, where it stands and whether it is offered; its code stays.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ViolationSeverityLevelUpdate {
    /// 1–100 characters.
    pub name_ar: String,
    /// 1–100 characters.
    pub name_en: String,
    pub active: bool,
    /// 0–1000000. Omitted or null: stays as it is.
    pub position: Option<i32>,
}

/// The place of `code` in the order when the company has no row of it: where it starts, else behind all.
pub(crate) fn default_position(code: &str) -> i32 {
    DEFAULT_SEVERITIES
        .iter()
        .find(|(one, ..)| *one == code)
        .map_or(i32::MAX, |(.., position)| *position)
}

/// The severities of a company that has none yet.
pub(crate) async fn seed_defaults(tx: &mut TenantTx) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let any: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM discipline_severities WHERE tenant_id = $1)",
    )
    .bind(tenant)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check severities"))?;
    if any {
        return Ok(());
    }
    for (code, name_ar, name_en, position) in DEFAULT_SEVERITIES {
        sqlx::query(
            "INSERT INTO discipline_severities (tenant_id, code, name_ar, name_en, position) \
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT (tenant_id, code) DO NOTHING",
        )
        .bind(tenant)
        .bind(code)
        .bind(name_ar)
        .bind(name_en)
        .bind(position)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("seed severities"))?;
    }
    Ok(())
}

/// May a record hold `wanted` now? 400 `severity` UNKNOWN or INACTIVE. `kept` (what it, or the rule it follows, holds already) is
/// never asked about, so nobody is stopped by a severity that was switched off later.
pub(crate) async fn check(
    tx: &mut TenantTx,
    wanted: Option<&ViolationSeverity>,
    kept: Option<&ViolationSeverity>,
) -> Result<(), AppError> {
    let Some(wanted) = wanted.filter(|_| wanted != kept) else {
        return Ok(());
    };
    let active: Option<bool> = sqlx::query_scalar(
        "SELECT active FROM discipline_severities WHERE tenant_id = $1 AND code = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(wanted.as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find severity"))?;
    match active {
        Some(true) => Ok(()),
        Some(false) => Err(invalid("severity", "INACTIVE")),
        None => Err(invalid("severity", "UNKNOWN")),
    }
}

/// The name of each severity of the company in Arabic and in English, by its code; switched off ones too. For a paper or a page that
/// shows a record to somebody who may read it (no permission check). Empty until the module ran for the company.
pub async fn names(tx: &mut TenantTx) -> Result<HashMap<String, (String, String)>, AppError> {
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT code, name_ar, name_en FROM discipline_severities WHERE tenant_id = $1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read severity names"))?;
    Ok(rows
        .into_iter()
        .map(|(code, ar, en)| (code, (ar, en)))
        .collect())
}

/// The severities, the least serious first (no permission check: the callers checked theirs).
async fn all(tx: &mut TenantTx) -> Result<Vec<ViolationSeverityLevel>, AppError> {
    ensure_setup(tx).await?;
    sqlx::query(
        "SELECT code, name_ar, name_en, position, active FROM discipline_severities WHERE tenant_id = $1 \
         ORDER BY position, created_at, code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list severities"))?
    .iter()
    .map(to_level)
    .collect::<Result<Vec<_>, _>>()
    .map_err(query_failed("decode severity"))
}

/// For who reads, records or reports violations, at any scope: the least serious first, switched off ones too.
pub async fn list(
    module: &Discipline,
    caller: &Caller<'_>,
) -> Result<ViolationSeverityLevelList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    require_reader(&mut tx, caller).await?;
    let items = all(&mut tx).await?;
    tx.commit().await?;
    Ok(ViolationSeverityLevelList { items })
}

/// The severities of the caller's company for who chooses them in a condition of an approval path. The caller's right to
/// that was checked before.
pub async fn choices(
    module: &Discipline,
    caller: &Caller<'_>,
) -> Result<Vec<ViolationSeverityLevel>, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let items = all(&mut tx).await?;
    tx.commit().await?;
    Ok(items)
}

fn check_input(
    name_ar: &str,
    name_en: &str,
    position: Option<i32>,
    problems: &mut Vec<kernel::FieldError>,
) {
    check_names(name_ar, name_en, problems);
    if position.is_some_and(|position| !(0..=MAX_POSITION).contains(&position)) {
        problems.push(field_error("position", "OUT_OF_RANGE"));
    }
}

/// Needs `discipline.rule.manage` (company-wide). 409 DUPLICATE `code`, `name_ar` or `name_en`: lists show the names only. Audited.
pub async fn create(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &ViolationSeverityLevelInput,
) -> Result<ViolationSeverityLevel, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let mut problems = Vec::new();
    if input.code.as_deref().is_some_and(|code| !code_ok(code)) {
        problems.push(field_error("code", "INVALID_FORMAT"));
    }
    check_input(
        &input.name_ar,
        &input.name_en,
        input.position,
        &mut problems,
    );
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    ensure_setup(&mut tx).await?;
    let code = input.code.clone().unwrap_or_else(new_code);
    refuse_same_names(&mut tx, &code, &input.name_ar, &input.name_en, None).await?;
    let row = sqlx::query(
        "INSERT INTO discipline_severities (tenant_id, code, name_ar, name_en, position) \
         VALUES ($1, $2, $3, $4, COALESCE($5, LEAST($6, (SELECT COALESCE(max(s.position), 0) + $7 \
                                                        FROM discipline_severities s WHERE s.tenant_id = $1)))) \
         ON CONFLICT (tenant_id, code) DO NOTHING RETURNING id, code, name_ar, name_en, position, active",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&code)
    .bind(input.name_ar.trim())
    .bind(input.name_en.trim())
    .bind(input.position)
    .bind(MAX_POSITION)
    .bind(STEP)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert severity"))?;
    let Some(row) = row else {
        return Err(conflict(
            "A severity with this code already exists.",
            "code",
            "DUPLICATE",
        ));
    };
    let (id, created) = with_id(&row)?;
    let event = changed(SEVERITY_CREATED, id, None, &created);
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        event,
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `discipline.rule.manage` (company-wide). Other names, another place, on or off. What holds it keeps it. 404 unknown
/// code, 409 DUPLICATE `name_ar` or `name_en` for a name that changes into that of another one. Audited.
pub async fn update(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    code: &str,
    input: &ViolationSeverityLevelUpdate,
) -> Result<ViolationSeverityLevel, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let mut problems = Vec::new();
    check_input(
        &input.name_ar,
        &input.name_en,
        input.position,
        &mut problems,
    );
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    ensure_setup(&mut tx).await?;
    hold_all(&mut tx).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let row = sqlx::query(
        "SELECT id, code, name_ar, name_en, position, active FROM discipline_severities \
         WHERE tenant_id = $1 AND code = $2 FOR UPDATE",
    )
    .bind(tenant)
    .bind(code)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find severity"))?
    .ok_or_else(AppError::not_found)?;
    let (id, before) = with_id(&row)?;
    refuse_same_names(&mut tx, code, &input.name_ar, &input.name_en, Some(&before)).await?;
    let row = sqlx::query(
        "UPDATE discipline_severities SET name_ar = $3, name_en = $4, active = $5, position = COALESCE($6, position) \
         WHERE tenant_id = $1 AND id = $2 RETURNING id, code, name_ar, name_en, position, active",
    )
    .bind(tenant)
    .bind(id)
    .bind(input.name_ar.trim())
    .bind(input.name_en.trim())
    .bind(input.active)
    .bind(input.position)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("update severity"))?;
    let (_, after) = with_id(&row)?;
    let event = changed(SEVERITY_UPDATED, id, Some(&before), &after);
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        event,
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// One after the other: two people never give the same name at the same moment.
async fn hold_all(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query(
        "SELECT 1 FROM discipline_severities WHERE tenant_id = $1 ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("hold the severities"))?;
    Ok(())
}

/// 409 for each name of severity `code` that another one has, a switched off one too, whatever its capital letters. A name that
/// stays as it was `before` is not asked about: two that were the same already are told apart one at a time. As for the categories.
async fn refuse_same_names(
    tx: &mut TenantTx,
    code: &str,
    name_ar: &str,
    name_en: &str,
    before: Option<&ViolationSeverityLevel>,
) -> Result<(), AppError> {
    hold_all(tx).await?;
    let (name_ar, name_en) = (name_ar.trim(), name_en.trim());
    let (same_ar, same_en): (bool, bool) = sqlx::query_as(
        "SELECT COALESCE(bool_or(lower(btrim(name_ar)) = lower($3)), false), \
                COALESCE(bool_or(lower(btrim(name_en)) = lower($4)), false) \
         FROM discipline_severities WHERE tenant_id = $1 AND code <> $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(name_ar)
    .bind(name_en)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("look for a severity with the same name"))?;
    let mut fields = Vec::new();
    if same_ar && before.is_none_or(|before| before.name_ar != name_ar) {
        fields.push("name_ar");
    }
    if same_en && before.is_none_or(|before| before.name_en != name_en) {
        fields.push("name_en");
    }
    let Some((first, rest)) = fields.split_first() else {
        return Ok(());
    };
    let mut error = conflict(
        "Another severity has this name already.",
        first,
        "DUPLICATE",
    );
    error
        .details
        .extend(rest.iter().map(|field| field_error(*field, "DUPLICATE")));
    Err(error)
}

/// A code nobody chose (the random half of a UUIDv7): people see the names.
fn new_code() -> String {
    let random = Uuid::now_v7().simple().to_string().to_ascii_uppercase();
    format!("SEVERITY_{}", &random[16..])
}

fn to_level(row: &sqlx::postgres::PgRow) -> Result<ViolationSeverityLevel, sqlx::Error> {
    Ok(ViolationSeverityLevel {
        code: ViolationSeverity(row.try_get("code")?),
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        position: row.try_get("position")?,
        active: row.try_get("active")?,
    })
}

fn with_id(row: &sqlx::postgres::PgRow) -> Result<(Uuid, ViolationSeverityLevel), AppError> {
    let id = row.try_get("id").map_err(query_failed("decode severity"))?;
    Ok((id, to_level(row).map_err(query_failed("decode severity"))?))
}

fn changed(
    action: Action,
    id: Uuid,
    before: Option<&ViolationSeverityLevel>,
    after: &ViolationSeverityLevel,
) -> AuditEvent {
    AuditEvent {
        action,
        entity_type: "discipline_severity",
        entity_id: Some(id),
        before: before.map(|row| json!(row)),
        after: Some(json!(after)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_company_starts_with_is_in_order() {
        assert!(DEFAULT_SEVERITIES.iter().all(|(code, ..)| code_ok(code)));
        assert!(DEFAULT_SEVERITIES.is_sorted_by_key(|(.., position)| *position));
        assert!(default_position("LOW") < default_position("HIGH"));
        assert_eq!(default_position("OTHER"), i32::MAX);
        assert!(code_ok(&new_code()));
    }

    #[test]
    fn a_place_outside_the_range_is_refused() {
        for (position, wrong) in [(None, 0), (Some(0), 0), (Some(-1), 1), (Some(1_000_001), 1)] {
            let mut problems = Vec::new();
            check_input("شديدة", "Severe", position, &mut problems);
            assert_eq!(problems.len(), wrong, "{position:?}");
        }
    }
}
