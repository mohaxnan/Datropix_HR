//! The violation table as DATA (card T-0124): one row per violation type with the penalty of the
//! 1st, 2nd … occurrence (1 to 10 steps, the last one for every later one). Seeded from [`crate::rules::DEFAULT_TYPES`] the first time a company uses
//! discipline (flagged `needs_verification`); HR adds and edits rows (a row a person saved is no
//! longer flagged). A recorded violation freezes its penalty, so editing the table never changes
//! the past. A type is deactivated; only one the company added and never used is deleted (T-0299).

use access::Caller;
use approvals::audience::Audience;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::rules::{ABSENCE_11_14_OLD, DEFAULT_TYPES, Penalty, table_problems};
use crate::{
    Discipline, RULE_MANAGE, VIOLATION_READ, VIOLATION_RECORD, VIOLATION_REPORT, audience,
    categories, conflict, ensure_setup, field_error, holds_on, invalid, query_failed,
    require_on_employee,
};

pub const TYPE_CREATED: Action = Action::new("discipline.violation_type.create");
pub const TYPE_UPDATED: Action = Action::new("discipline.violation_type.update");
pub const TYPE_DELETED: Action = Action::new("discipline.violation_type.delete");

macro_rules! type_columns {
    () => {
        "id, code, category, name_ar, name_en, penalties, active, needs_verification, updated_at, \
         number, severity, attachments_required, applies_to"
    };
}

/// How serious a violation is (T-0299). Who records one may state another than the rule's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ViolationSeverity {
    Low,
    Medium,
    High,
}

impl ViolationSeverity {
    pub const fn db_value(self) -> &'static str {
        match self {
            ViolationSeverity::Low => "LOW",
            ViolationSeverity::Medium => "MEDIUM",
            ViolationSeverity::High => "HIGH",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        [
            ViolationSeverity::Low,
            ViolationSeverity::Medium,
            ViolationSeverity::High,
        ]
        .into_iter()
        .find(|one| one.db_value() == value)
    }

    /// The column `severity` of `row`.
    pub(crate) fn from_row(row: &sqlx::postgres::PgRow) -> Result<Option<Self>, sqlx::Error> {
        row.try_get::<Option<String>, _>("severity")?
            .map(|text| {
                Self::from_db(&text).ok_or_else(|| sqlx::Error::Decode("unknown severity".into()))
            })
            .transpose()
    }
}

/// One violation type of the table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationType {
    pub id: Uuid,
    pub code: String,
    /// The code of its category (`/v1/discipline/categories`).
    pub category: String,
    pub name_ar: String,
    pub name_en: String,
    /// The penalty of the 1st, 2nd … occurrence; the last one applies to every later occurrence.
    pub penalties: Vec<Penalty>,
    pub active: bool,
    /// Seeded from the model regulation and not yet saved by a person: verify before relying on it.
    pub needs_verification: bool,
    pub updated_at: Timestamp,
    /// The company's own number of the rule (T-0299).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub number: i32,
    /// Of a violation of this type, unless who records it states another.
    pub severity: Option<ViolationSeverity>,
    /// LAW: a rule of the schedule of the law; OWN: one the company added.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub source: ViolationRuleSource,
    /// For each of `penalties`: is it the law's?
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub step_sources: Vec<ViolationRuleSource>,
    /// The law's penalties of this rule; empty for a rule the company added.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub law_penalties: Vec<Penalty>,
    /// No violation of it is recorded or reported without a file.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub attachments_required: bool,
    /// Whom it applies to; all empty = everyone. Null for who may not manage the rules.
    pub applies_to: Option<Audience>,
}

/// LAW: as in the schedule of the law. OWN: the company's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ViolationRuleSource {
    Law,
    Own,
}

/// The law's penalties of rule `code`; empty when the company added it.
fn law_of(code: &str) -> &'static [Penalty] {
    DEFAULT_TYPES
        .iter()
        .find(|row| row.code == code)
        .map_or(&[], |row| &row.penalties)
}

/// Each step against the law's of the same occurrence.
fn step_sources(penalties: &[Penalty], law: &[Penalty]) -> Vec<ViolationRuleSource> {
    penalties
        .iter()
        .enumerate()
        .map(|(i, step)| {
            if law.get(i) == Some(step) {
                ViolationRuleSource::Law
            } else {
                ViolationRuleSource::Own
            }
        })
        .collect()
}

/// Back to the law's penalties.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ViolationTypeResetInput {
    /// Only the penalty of this occurrence (1 = the first); omitted: all.
    pub occurrence: Option<i32>,
}

/// A rule on or off.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ViolationTypeActiveInput {
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationTypeList {
    pub items: Vec<ViolationType>,
}

/// A new violation type.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ViolationTypeInput {
    /// `^[a-z][a-z0-9_]{1,59}$`, unique.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[a-z][a-z0-9_]{1,59}$"))]
    pub code: String,
    /// The code of a category of `/v1/discipline/categories`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Z][A-Z0-9_]{1,39}$"))]
    pub category: String,
    /// 1–300 characters.
    pub name_ar: String,
    /// 1–300 characters.
    pub name_en: String,
    /// 1 to 10 steps, the 1st occurrence first; the last one applies to every later occurrence.
    pub penalties: Vec<Penalty>,
    pub active: bool,
    /// Omitted or null: none is stated.
    pub severity: Option<ViolationSeverity>,
    /// Omitted or null: stays as it is.
    pub attachments_required: Option<bool>,
    /// Whom it applies to; omitted or null: stays as it is.
    pub applies_to: Option<Audience>,
}

impl ViolationTypeInput {
    fn details(&self) -> ViolationTypeUpdate {
        ViolationTypeUpdate {
            category: self.category.clone(),
            name_ar: self.name_ar.clone(),
            name_en: self.name_en.clone(),
            penalties: self.penalties.clone(),
            active: self.active,
            severity: Some(self.severity),
            attachments_required: self.attachments_required,
            applies_to: self.applies_to.clone(),
        }
    }
}

/// A field sent as `null` is `Some(None)`; a field not sent stays `None` (serde default).
fn present<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// The editable part of a violation type (full replacement).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ViolationTypeUpdate {
    /// The code of a category of `/v1/discipline/categories`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Z][A-Z0-9_]{1,39}$"))]
    pub category: String,
    /// 1–300 characters.
    pub name_ar: String,
    /// 1–300 characters.
    pub name_en: String,
    /// 1 to 10 steps, the 1st occurrence first; the last one applies to every later occurrence.
    pub penalties: Vec<Penalty>,
    pub active: bool,
    /// Omitted: stays as it is; null: none is stated any more.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<ViolationSeverity>))]
    #[serde(default, deserialize_with = "present")]
    pub severity: Option<Option<ViolationSeverity>>,
    /// Omitted or null: stays as it is.
    pub attachments_required: Option<bool>,
    /// Whom it applies to; omitted or null: stays as it is.
    pub applies_to: Option<Audience>,
}

fn code_ok(code: &str) -> bool {
    let mut chars = code.chars();
    (2..=60).contains(&code.len())
        && chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn check_details(details: &ViolationTypeUpdate, problems: &mut Vec<kernel::FieldError>) {
    if !categories::code_ok(&details.category) {
        problems.push(field_error("category", "INVALID_FORMAT"));
    }
    for (field, value) in [("name_ar", &details.name_ar), ("name_en", &details.name_en)] {
        let length = value.trim().chars().count();
        if length == 0 || length > 300 {
            problems.push(field_error(field, "INVALID_LENGTH"));
        }
    }
    for (field, code) in table_problems(&details.penalties) {
        problems.push(field_error(field, code));
    }
}

/// Seeds the default table when the company has no violation type yet, else corrects the one default
/// that proposed dismissal too early (caller's transaction).
pub(crate) async fn seed_defaults(tx: &mut TenantTx) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let any: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM discipline_violation_types WHERE tenant_id = $1)",
    )
    .bind(tenant)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check violation types"))?;
    if any {
        return correct_absence_11_14(tx).await;
    }
    for row in DEFAULT_TYPES {
        sqlx::query(
            "INSERT INTO discipline_violation_types (tenant_id, code, category, name_ar, name_en, penalties) \
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (tenant_id, code) DO NOTHING",
        )
        .bind(tenant)
        .bind(row.code)
        .bind(row.category)
        .bind(row.name_ar)
        .bind(row.name_en)
        .bind(serde_json::to_value(row.penalties).map_err(|_| AppError::internal())?)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("seed violation types"))?;
    }
    Ok(())
}

/// A company seeded with the wrong `absence_11_14_days` row gets the corrected one, as long as nobody
/// saved the row: a row a person saved is the company's own. Recorded violations keep their frozen
/// penalty. Audited as the system; later calls change nothing.
async fn correct_absence_11_14(tx: &mut TenantTx) -> Result<(), AppError> {
    const CODE: &str = "absence_11_14_days";
    let Some(row) = DEFAULT_TYPES.iter().find(|row| row.code == CODE) else {
        return Ok(());
    };
    let json = |penalties| serde_json::to_value(penalties).map_err(|_| AppError::internal());
    let (old, new) = (json(ABSENCE_11_14_OLD)?, json(row.penalties)?);
    let id: Option<Uuid> = sqlx::query_scalar(
        "UPDATE discipline_violation_types SET penalties = $4 \
         WHERE tenant_id = $1 AND code = $2 AND needs_verification AND penalties = $3 RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(CODE)
    .bind(&old)
    .bind(&new)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("correct violation type"))?;
    if let Some(id) = id {
        audit::record(
            tx,
            &Actor::System,
            &RequestMeta::default(),
            AuditEvent {
                action: TYPE_UPDATED,
                entity_type: "discipline_violation_type",
                entity_id: Some(id),
                before: Some(json!({ "code": CODE, "penalties": old })),
                after: Some(json!({ "code": CODE, "penalties": new })),
            },
        )
        .await?;
    }
    Ok(())
}

/// Needs `discipline.violation.read` at any scope (the regulation is published to every employee).
/// By category, then code. With `employee_id`: needs `discipline.violation.record` or `discipline.violation.report` on
/// him instead, and only the active rules that apply to him. Whom a rule applies to is shown to who manages the rules.
pub async fn list(
    module: &Discipline,
    caller: &Caller<'_>,
    employee_id: Option<Uuid>,
) -> Result<ViolationTypeList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    match employee_id {
        None => {
            caller.grants(&mut tx, VIOLATION_READ).await?;
        }
        Some(employee) => {
            if !holds_on(&mut tx, caller, VIOLATION_RECORD, employee).await? {
                require_on_employee(&mut tx, caller, VIOLATION_REPORT, employee).await?;
            }
        }
    }
    ensure_setup(&mut tx).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        type_columns!(),
        " FROM discipline_violation_types WHERE tenant_id = $1 ORDER BY category, code"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list violation types"))?;
    let mut items = rows
        .iter()
        .map(to_type)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode violation type"))?;
    if let Some(employee) = employee_id {
        let mut his = Vec::with_capacity(items.len());
        for rule in items {
            if rule.active && audience::applies(module, &mut tx, &rule, employee).await? {
                his.push(rule);
            }
        }
        items = his;
    }
    let manages = !caller
        .access
        .grants(&mut tx, &caller.principal, RULE_MANAGE)
        .await?
        .is_empty();
    if !manages {
        for rule in &mut items {
            rule.applies_to = None;
        }
    }
    tx.commit().await?;
    Ok(ViolationTypeList { items })
}

/// Needs `discipline.rule.manage` (company-wide). 409 DUPLICATE code, 400 `category` NOT_FOUND. Audited.
pub async fn create(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &ViolationTypeInput,
) -> Result<ViolationType, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let mut problems = Vec::new();
    if !code_ok(&input.code) {
        problems.push(field_error("code", "INVALID_FORMAT"));
    }
    let d = &input.details();
    check_details(d, &mut problems);
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    ensure_setup(&mut tx).await?;
    if !categories::keep(&mut tx, &d.category).await? {
        return Err(invalid("category", "NOT_FOUND"));
    }
    if let Some(applies_to) = &d.applies_to {
        audience::check(module, &mut tx, caller, applies_to).await?;
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO discipline_violation_types (tenant_id, code, category, name_ar, name_en, penalties, active, \
         needs_verification, severity, attachments_required, applies_to) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, false, $8, $9, $10) \
         ON CONFLICT (tenant_id, code) DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.code)
    .bind(&d.category)
    .bind(d.name_ar.trim())
    .bind(d.name_en.trim())
    .bind(serde_json::to_value(&d.penalties).map_err(|_| AppError::internal())?)
    .bind(d.active)
    .bind(d.severity.flatten().map(ViolationSeverity::db_value))
    .bind(d.attachments_required.unwrap_or(false))
    .bind(stored(d.applies_to.as_ref())?)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert violation type"))?;
    let Some(id) = id else {
        return Err(conflict(
            "A violation type with this code already exists.",
            "code",
            "DUPLICATE",
        ));
    };
    let created = find(&mut tx, &input.code)
        .await?
        .ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: TYPE_CREATED,
            entity_type: "discipline_violation_type",
            entity_id: Some(id),
            before: None,
            after: Some(audit_view(&created)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `discipline.rule.manage` (company-wide). 404 unknown code. The row is no longer flagged `needs_verification`, unless it
/// was only switched on or off. Recorded violations keep their frozen penalty. Audited.
pub async fn update(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    code: &str,
    input: &ViolationTypeUpdate,
) -> Result<ViolationType, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let mut problems = Vec::new();
    check_details(input, &mut problems);
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    ensure_setup(&mut tx).await?;
    let before = find_locked(&mut tx, code).await?;
    // A rule saved by the release before may be in a category without a name; it stays where it is.
    if !categories::keep(&mut tx, &input.category).await? && input.category != before.category {
        return Err(invalid("category", "NOT_FOUND"));
    }
    // Saved as it was: whoever chose it was allowed to, and its groups are in use already.
    if let Some(applies_to) = input
        .applies_to
        .as_ref()
        .filter(|audience| before.applies_to.as_ref() != Some(audience))
    {
        audience::check(module, &mut tx, caller, applies_to).await?;
    }
    sqlx::query(
        "UPDATE discipline_violation_types SET category = $3, name_ar = $4, name_en = $5, penalties = $6, \
         active = $7, needs_verification = needs_verification AND $12, severity = CASE WHEN $13 THEN $8 ELSE severity END, \
         attachments_required = COALESCE($9, attachments_required), \
         applies_to = CASE WHEN $10 THEN $11 ELSE applies_to END WHERE tenant_id = $1 AND code = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(&input.category)
    .bind(input.name_ar.trim())
    .bind(input.name_en.trim())
    .bind(serde_json::to_value(&input.penalties).map_err(|_| AppError::internal())?)
    .bind(input.active)
    .bind(input.severity.flatten().map(ViolationSeverity::db_value))
    .bind(input.attachments_required)
    .bind(input.applies_to.is_some())
    .bind(stored(input.applies_to.as_ref())?)
    .bind(only_switched(&before, input))
    .bind(input.severity.is_some())
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update violation type"))?;
    let after = find(&mut tx, code).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: TYPE_UPDATED,
            entity_type: "discipline_violation_type",
            entity_id: Some(after.id),
            before: Some(audit_view(&before)),
            after: Some(audit_view(&after)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Needs `discipline.rule.manage` (company-wide). Switches the rule on or off and changes nothing else, so nobody undoes what a
/// colleague saved meanwhile. `needs_verification` stays. 404 unknown code. Audited when it changes something.
pub async fn switch(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    code: &str,
    input: ViolationTypeActiveInput,
) -> Result<ViolationType, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    let before = find_locked(&mut tx, code).await?;
    if before.active == input.active {
        tx.commit().await?;
        return Ok(before);
    }
    sqlx::query(
        "UPDATE discipline_violation_types SET active = $3 WHERE tenant_id = $1 AND code = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(input.active)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("switch violation type"))?;
    let after = find(&mut tx, code).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: TYPE_UPDATED,
            entity_type: "discipline_violation_type",
            entity_id: Some(after.id),
            before: Some(audit_view(&before)),
            after: Some(audit_view(&after)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Needs `discipline.rule.manage` (company-wide). Only a rule the company added (409 NOT_A_COMPANY_RULE for one of the law's
/// schedule) that no violation and no report names (409 IN_USE): any other is switched off. 404 unknown code. Audited.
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
    let rule = find_locked(&mut tx, code).await?;
    if rule.source == ViolationRuleSource::Law {
        return Err(conflict(
            "This rule is in the schedule of the law: switch it off instead.",
            "violation_code",
            "NOT_A_COMPANY_RULE",
        ));
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM discipline_violations WHERE tenant_id = $1 AND violation_code = $2) \
             OR EXISTS (SELECT 1 FROM discipline_reports WHERE tenant_id = $1 AND violation_code = $2)",
    )
    .bind(tenant)
    .bind(code)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("look for uses of a violation type"))?;
    if used {
        return Err(conflict(
            "A violation or a report names this rule: switch it off instead.",
            "violation_code",
            "IN_USE",
        ));
    }
    sqlx::query("DELETE FROM discipline_violation_types WHERE tenant_id = $1 AND code = $2")
        .bind(tenant)
        .bind(code)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete violation type"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: TYPE_DELETED,
            entity_type: "discipline_violation_type",
            entity_id: Some(rule.id),
            before: Some(audit_view(&rule)),
            after: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Keeps the rule `code` from being deleted until the caller's transaction ends: for whoever writes a record that names it.
/// New code that records a violation or a report goes through [`crate::violations::active_rule`], which calls this first.
pub(crate) async fn keep(tx: &mut TenantTx, code: &str) -> Result<(), AppError> {
    sqlx::query(
        "SELECT 1 FROM discipline_violation_types WHERE tenant_id = $1 AND code = $2 FOR KEY SHARE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("hold violation type"))?;
    Ok(())
}

/// Needs `discipline.rule.manage` (company-wide). The law's penalties again, all of them or the one of `occurrence`;
/// the rest of the rule stays, `needs_verification` too: nobody read the regulation by going back to it. 404 unknown
/// code, 409 NOT_A_LAW_RULE for a rule the company added. Recorded violations keep their frozen penalty. Audited.
pub async fn reset(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    code: &str,
    input: ViolationTypeResetInput,
) -> Result<ViolationType, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    let before = find_locked(&mut tx, code).await?;
    if before.law_penalties.is_empty() {
        return Err(conflict(
            "The company added this rule: the law has no penalties for it.",
            "violation_code",
            "NOT_A_LAW_RULE",
        ));
    }
    let penalties = back_to_law(&before.penalties, &before.law_penalties, input.occurrence)
        .map_err(|code| invalid("occurrence", code))?;
    sqlx::query(
        "UPDATE discipline_violation_types SET penalties = $3 WHERE tenant_id = $1 AND code = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(serde_json::to_value(&penalties).map_err(|_| AppError::internal())?)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("reset violation type"))?;
    let after = find(&mut tx, code).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: TYPE_UPDATED,
            entity_type: "discipline_violation_type",
            entity_id: Some(after.id),
            before: Some(audit_view(&before)),
            after: Some(audit_view(&after)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// `penalties` with the law's step of `occurrence` (None = exactly the law's). A step that was taken away comes back
/// only right after the last one there is.
fn back_to_law(
    penalties: &[Penalty],
    law: &[Penalty],
    occurrence: Option<i32>,
) -> Result<Vec<Penalty>, &'static str> {
    let Some(occurrence) = occurrence else {
        return Ok(law.to_vec());
    };
    let index = usize::try_from(occurrence)
        .ok()
        .and_then(|n| n.checked_sub(1))
        .filter(|index| *index < law.len())
        .ok_or("OUT_OF_RANGE")?;
    let mut steps = penalties.to_vec();
    if index > steps.len() {
        return Err("NOT_CONSECUTIVE");
    }
    if index == steps.len() {
        steps.push(law[index]);
    } else {
        steps[index] = law[index];
    }
    Ok(steps)
}

/// Is `input` the rule as it is, only switched on or off? Then nobody read its penalties, so it stays flagged.
fn only_switched(before: &ViolationType, input: &ViolationTypeUpdate) -> bool {
    input.active != before.active
        && input.category == before.category
        && input.name_ar.trim() == before.name_ar
        && input.name_en.trim() == before.name_en
        && input.penalties == before.penalties
        && input.severity.is_none_or(|new| new == before.severity)
        && input
            .attachments_required
            .is_none_or(|new| new == before.attachments_required)
        && input
            .applies_to
            .as_ref()
            .is_none_or(|new| Some(new) == before.applies_to.as_ref())
}

/// As the column keeps it: NULL = everyone.
fn stored(audience: Option<&Audience>) -> Result<Option<serde_json::Value>, AppError> {
    audience
        .filter(|audience| !audience.is_everyone())
        .map(|audience| serde_json::to_value(audience).map_err(|_| AppError::internal()))
        .transpose()
}

fn audit_view(row: &ViolationType) -> serde_json::Value {
    json!({
        "code": row.code, "category": row.category, "penalties": row.penalties, "active": row.active,
        "needs_verification": row.needs_verification, "severity": row.severity,
        "attachments_required": row.attachments_required, "applies_to": row.applies_to,
    })
}

/// The type with this code, its row locked for the rest of the transaction. 404 when there is none.
async fn find_locked(tx: &mut TenantTx, code: &str) -> Result<ViolationType, AppError> {
    sqlx::query(
        "SELECT 1 FROM discipline_violation_types WHERE tenant_id = $1 AND code = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock violation type"))?;
    find(tx, code).await?.ok_or_else(AppError::not_found)
}

/// The type with this code (caller's transaction).
pub(crate) async fn find(tx: &mut TenantTx, code: &str) -> Result<Option<ViolationType>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        type_columns!(),
        " FROM discipline_violation_types WHERE tenant_id = $1 AND code = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find violation type"))?;
    row.as_ref()
        .map(to_type)
        .transpose()
        .map_err(query_failed("decode violation type"))
}

fn to_type(row: &sqlx::postgres::PgRow) -> Result<ViolationType, sqlx::Error> {
    let penalties: serde_json::Value = row.try_get("penalties")?;
    let penalties: Vec<Penalty> = serde_json::from_value(penalties)
        .map_err(|_| sqlx::Error::Decode("invalid penalties".into()))?;
    let updated: DateTime<Utc> = row.try_get("updated_at")?;
    let code: String = row.try_get("code")?;
    let law = law_of(&code);
    let applies_to = row
        .try_get::<Option<serde_json::Value>, _>("applies_to")?
        .map(serde_json::from_value::<Audience>)
        .transpose()
        .map_err(|_| sqlx::Error::Decode("invalid audience".into()))?;
    Ok(ViolationType {
        id: row.try_get("id")?,
        source: if law.is_empty() {
            ViolationRuleSource::Own
        } else {
            ViolationRuleSource::Law
        },
        step_sources: step_sources(&penalties, law),
        law_penalties: law.to_vec(),
        attachments_required: row.try_get("attachments_required")?,
        applies_to: Some(applies_to.unwrap_or_default()),
        code,
        category: row.try_get("category")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        penalties,
        active: row.try_get("active")?,
        needs_verification: row.try_get("needs_verification")?,
        updated_at: Timestamp::from_datetime(updated),
        number: i32::try_from(row.try_get::<i64, _>("number")?)
            .map_err(|_| sqlx::Error::Decode("rule number too high".into()))?,
        severity: ViolationSeverity::from_row(row)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_categories() {
        assert!(code_ok("late_15"));
        assert!(!code_ok("Late"));
        assert!(!code_ok("l"));
        assert!(!code_ok("late-15"));
        for row in DEFAULT_TYPES {
            assert!(
                code_ok(row.code) && categories::code_ok(row.category),
                "{}",
                row.code
            );
        }
    }

    #[test]
    fn details_are_checked() {
        let mut problems = Vec::new();
        check_details(
            &ViolationTypeUpdate {
                category: "x".into(),
                name_ar: " ".into(),
                name_en: "Ok".into(),
                penalties: Vec::new(),
                active: true,
                severity: None,
                attachments_required: None,
                applies_to: None,
            },
            &mut problems,
        );
        let fields: Vec<_> = problems.into_iter().map(|p| (p.field, p.code)).collect();
        assert_eq!(
            fields,
            vec![
                ("category".to_owned(), "INVALID_FORMAT".to_owned()),
                ("name_ar".to_owned(), "INVALID_LENGTH".to_owned()),
                ("penalties".to_owned(), "MUST_HAVE_1_TO_10_STEPS".to_owned()),
            ]
        );
    }

    #[test]
    fn a_step_goes_back_to_the_law() {
        let law = [
            Penalty::warning(),
            Penalty::deduction(500),
            Penalty::deduction(1_000),
        ];
        let own = [Penalty::deduction(100), Penalty::deduction(500)];
        use ViolationRuleSource::{Law, Own};
        assert_eq!(step_sources(&own, &law), [Own, Law]);
        assert_eq!(step_sources(&own, &[]), [Own, Own]);
        assert_eq!(back_to_law(&own, &law, None).unwrap(), law);
        assert_eq!(
            back_to_law(&own, &law, Some(1)).unwrap(),
            [Penalty::warning(), Penalty::deduction(500)]
        );
        assert_eq!(back_to_law(&own, &law, Some(3)).unwrap()[2], law[2]);
        assert_eq!(
            back_to_law(&own[..1], &law, Some(3)),
            Err("NOT_CONSECUTIVE")
        );
        for outside in [0, -1, 4] {
            assert_eq!(back_to_law(&own, &law, Some(outside)), Err("OUT_OF_RANGE"));
        }
    }

    #[test]
    fn input_parses() {
        let input: ViolationTypeInput = serde_json::from_value(json!({
            "code": "late_x", "category": "WORK_HOURS", "name_ar": "أ", "name_en": "A", "active": true,
            "penalties": [{"kind": "WRITTEN_WARNING"}, {"kind": "DEDUCTION", "deduction_bp": 500},
                          {"kind": "SUSPENSION", "suspension_days": 1}, {"kind": "DISMISSAL_WITH_AWARD"}]
        }))
        .unwrap();
        assert_eq!(input.details().penalties.len(), 4);
    }
}
