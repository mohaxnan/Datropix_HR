//! The categories of a company's violation table (T-0299): a code that the rules hold and a name in Arabic and in English.
//! The three of the ready rules are only a start: the company renames, adds and deletes as it likes. One that a rule is in
//! stays, and a rule takes no category that is not here.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::{
    Discipline, RULE_MANAGE, VIOLATION_READ, VIOLATION_RECORD, VIOLATION_REPORT, conflict,
    ensure_setup, field_error, query_failed,
};

pub const CATEGORY_CREATED: Action = Action::new("discipline.category.create");
pub const CATEGORY_UPDATED: Action = Action::new("discipline.category.update");
pub const CATEGORY_DELETED: Action = Action::new("discipline.category.delete");

/// The categories of [`crate::rules::DEFAULT_TYPES`]: (code, Arabic, English).
const DEFAULT_CATEGORIES: [(&str, &str, &str); 3] = [
    ("WORK_HOURS", "مواعيد العمل", "Working hours"),
    ("WORK_ORGANISATION", "تنظيم العمل", "Work organisation"),
    ("BEHAVIOUR", "سلوك العامل", "Conduct"),
];

const MAX_NAME: usize = 100;

/// A category of the violation table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationCategory {
    /// What `category` of a rule holds.
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationCategoryList {
    pub items: Vec<ViolationCategory>,
}

/// A new category.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ViolationCategoryInput {
    /// `^[A-Z][A-Z0-9_]{1,39}$`, unique in the company. Omitted or null: the server makes one.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Z][A-Z0-9_]{1,39}$"))]
    pub code: Option<String>,
    /// 1–100 characters.
    pub name_ar: String,
    /// 1–100 characters.
    pub name_en: String,
}

/// The names of a category; its code stays.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ViolationCategoryUpdate {
    /// 1–100 characters.
    pub name_ar: String,
    /// 1–100 characters.
    pub name_en: String,
}

/// Also the form of `category` of a rule.
pub(crate) fn code_ok(code: &str) -> bool {
    let mut chars = code.chars();
    (2..=40).contains(&code.len())
        && chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

fn check_names(name_ar: &str, name_en: &str, problems: &mut Vec<kernel::FieldError>) {
    for (field, name) in [("name_ar", name_ar), ("name_en", name_en)] {
        if !(1..=MAX_NAME).contains(&name.trim().chars().count()) {
            problems.push(field_error(field, "INVALID_LENGTH"));
        }
    }
}

/// The categories of a company that has none yet: the ready ones, and one for every other code its rules hold, named by that
/// code until somebody names it. A company that has rules never has none again: a category with a rule in it is not deleted.
pub(crate) async fn seed_defaults(tx: &mut TenantTx) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let any: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM discipline_categories WHERE tenant_id = $1)",
    )
    .bind(tenant)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check violation categories"))?;
    if any {
        return Ok(());
    }
    for (code, name_ar, name_en) in DEFAULT_CATEGORIES {
        sqlx::query(
            "INSERT INTO discipline_categories (tenant_id, code, name_ar, name_en) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (tenant_id, code) DO NOTHING",
        )
        .bind(tenant)
        .bind(code)
        .bind(name_ar)
        .bind(name_en)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("seed violation categories"))?;
    }
    sqlx::query(
        "INSERT INTO discipline_categories (tenant_id, code, name_ar, name_en) \
         SELECT DISTINCT tenant_id, category, category, category FROM discipline_violation_types WHERE tenant_id = $1 \
         ON CONFLICT (tenant_id, code) DO NOTHING",
    )
    .bind(tenant)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("seed the categories of the rules"))?;
    Ok(())
}

/// Is there a category `code`? If so it is not deleted until the caller's transaction ends: for whoever saves a rule in it.
/// In the api only: the lock needs an UPDATE right, which `app_worker` does not have on this table (q0185-2).
pub(crate) async fn keep(tx: &mut TenantTx, code: &str) -> Result<bool, AppError> {
    let found: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM discipline_categories WHERE tenant_id = $1 AND code = $2 FOR KEY SHARE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("hold violation category"))?;
    Ok(found.is_some())
}

/// For who reads, records or reports violations, at any scope: the oldest first.
pub async fn list(
    module: &Discipline,
    caller: &Caller<'_>,
) -> Result<ViolationCategoryList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let mut reads = false;
    for permission in [VIOLATION_RECORD, VIOLATION_REPORT] {
        reads = reads
            || !caller
                .access
                .grants(&mut tx, &caller.principal, permission)
                .await?
                .is_empty();
    }
    if !reads {
        caller.grants(&mut tx, VIOLATION_READ).await?;
    }
    ensure_setup(&mut tx).await?;
    let rows = sqlx::query(
        "SELECT code, name_ar, name_en FROM discipline_categories WHERE tenant_id = $1 ORDER BY created_at, code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list violation categories"))?;
    let items = rows
        .iter()
        .map(to_category)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode violation category"))?;
    tx.commit().await?;
    Ok(ViolationCategoryList { items })
}

/// Needs `discipline.rule.manage` (company-wide). 409 DUPLICATE `code`, `name_ar` or `name_en`: lists show the names only. Audited.
pub async fn create(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &ViolationCategoryInput,
) -> Result<ViolationCategory, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let mut problems = Vec::new();
    if input.code.as_deref().is_some_and(|code| !code_ok(code)) {
        problems.push(field_error("code", "INVALID_FORMAT"));
    }
    check_names(&input.name_ar, &input.name_en, &mut problems);
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    ensure_setup(&mut tx).await?;
    let created = ViolationCategory {
        code: input.code.clone().unwrap_or_else(new_code),
        name_ar: input.name_ar.trim().to_owned(),
        name_en: input.name_en.trim().to_owned(),
    };
    refuse_same_names(&mut tx, &created, None).await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO discipline_categories (tenant_id, code, name_ar, name_en) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (tenant_id, code) DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&created.code)
    .bind(&created.name_ar)
    .bind(&created.name_en)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert violation category"))?;
    let Some(id) = id else {
        return Err(conflict(
            "A category with this code already exists.",
            "code",
            "DUPLICATE",
        ));
    };
    let event = changed(CATEGORY_CREATED, id, None, Some(&created));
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

/// Needs `discipline.rule.manage` (company-wide). Other names for it. 404 unknown code, 409 DUPLICATE `name_ar` or `name_en` for a
/// name that changes into that of another one. Audited.
pub async fn update(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    code: &str,
    input: &ViolationCategoryUpdate,
) -> Result<ViolationCategory, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let mut problems = Vec::new();
    check_names(&input.name_ar, &input.name_en, &mut problems);
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    ensure_setup(&mut tx).await?;
    hold_all(&mut tx).await?;
    let (id, before) = find_locked(&mut tx, code).await?;
    let after = ViolationCategory {
        code: before.code.clone(),
        name_ar: input.name_ar.trim().to_owned(),
        name_en: input.name_en.trim().to_owned(),
    };
    refuse_same_names(&mut tx, &after, Some(&before)).await?;
    sqlx::query(
        "UPDATE discipline_categories SET name_ar = $3, name_en = $4 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&after.name_ar)
    .bind(&after.name_en)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update violation category"))?;
    let event = changed(CATEGORY_UPDATED, id, Some(&before), Some(&after));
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

/// Needs `discipline.rule.manage` (company-wide). 404 unknown code, 409 IN_USE while a rule is in it, switched off or not.
/// Audited.
pub async fn delete(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    code: &str,
) -> Result<(), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    let (id, before) = find_locked(&mut tx, code).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // After the lock: a rule that was being saved in it is committed by now.
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM discipline_violation_types WHERE tenant_id = $1 AND category = $2)",
    )
    .bind(tenant)
    .bind(code)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("look for rules of a category"))?;
    if used {
        return Err(conflict(
            "A rule is in this category: move it to another one first.",
            "category_code",
            "IN_USE",
        ));
    }
    sqlx::query("DELETE FROM discipline_categories WHERE tenant_id = $1 AND id = $2")
        .bind(tenant)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete violation category"))?;
    let event = changed(CATEGORY_DELETED, id, Some(&before), None);
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        event,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// One after the other: two people never give the same name at the same moment. A rule may still be saved meanwhile ([`keep`]).
async fn hold_all(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query(
        "SELECT 1 FROM discipline_categories WHERE tenant_id = $1 ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("hold the violation categories"))?;
    Ok(())
}

/// 409 for each name of `category` that another one has, whatever its capital letters. A name that stays as it was `before` is
/// not asked about: two that were the same already are told apart one at a time.
async fn refuse_same_names(
    tx: &mut TenantTx,
    category: &ViolationCategory,
    before: Option<&ViolationCategory>,
) -> Result<(), AppError> {
    hold_all(tx).await?;
    let (same_ar, same_en): (bool, bool) = sqlx::query_as(
        "SELECT COALESCE(bool_or(lower(btrim(name_ar)) = lower($3)), false), \
                COALESCE(bool_or(lower(btrim(name_en)) = lower($4)), false) \
         FROM discipline_categories WHERE tenant_id = $1 AND code <> $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&category.code)
    .bind(&category.name_ar)
    .bind(&category.name_en)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("look for a category with the same name"))?;
    let new_ar = before.is_none_or(|before| before.name_ar != category.name_ar);
    let new_en = before.is_none_or(|before| before.name_en != category.name_en);
    let mut fields = Vec::new();
    if same_ar && new_ar {
        fields.push("name_ar");
    }
    if same_en && new_en {
        fields.push("name_en");
    }
    let Some((first, rest)) = fields.split_first() else {
        return Ok(());
    };
    let mut error = conflict(
        "Another category has this name already.",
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
    format!("CATEGORY_{}", &random[16..])
}

/// The category and its id, its row locked for the rest of the transaction. 404 when there is none.
async fn find_locked(tx: &mut TenantTx, code: &str) -> Result<(Uuid, ViolationCategory), AppError> {
    let row = sqlx::query(
        "SELECT id, code, name_ar, name_en FROM discipline_categories WHERE tenant_id = $1 AND code = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find violation category"))?
    .ok_or_else(AppError::not_found)?;
    let id = row
        .try_get("id")
        .map_err(query_failed("decode violation category"))?;
    let category = to_category(&row).map_err(query_failed("decode violation category"))?;
    Ok((id, category))
}

fn to_category(row: &sqlx::postgres::PgRow) -> Result<ViolationCategory, sqlx::Error> {
    Ok(ViolationCategory {
        code: row.try_get("code")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
    })
}

fn changed(
    action: Action,
    id: Uuid,
    before: Option<&ViolationCategory>,
    after: Option<&ViolationCategory>,
) -> AuditEvent {
    AuditEvent {
        action,
        entity_type: "discipline_category",
        entity_id: Some(id),
        before: before.map(|row| json!(row)),
        after: after.map(|row| json!(row)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::DEFAULT_TYPES;

    #[test]
    fn codes() {
        assert!(code_ok("WORK_HOURS"));
        assert!(!code_ok("work"));
        assert!(!code_ok("W"));
        assert!(code_ok(&new_code()));
        assert_ne!(new_code(), new_code());
    }

    #[test]
    fn every_ready_rule_has_a_named_category() {
        for row in DEFAULT_TYPES {
            assert!(
                DEFAULT_CATEGORIES
                    .iter()
                    .any(|(code, _, _)| *code == row.category),
                "{}",
                row.code
            );
        }
    }

    #[test]
    fn both_names_are_needed() {
        let mut problems = Vec::new();
        check_names(" ", &"x".repeat(101), &mut problems);
        let found: Vec<_> = problems.into_iter().map(|p| (p.field, p.code)).collect();
        let too_short_or_long = "INVALID_LENGTH".to_owned();
        assert_eq!(
            found,
            [
                ("name_ar".to_owned(), too_short_or_long.clone()),
                ("name_en".to_owned(), too_short_or_long)
            ]
        );
    }
}
