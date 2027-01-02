//! The role editor (T-0145, spec 06 §2–§3, decisions D1–D6): create, rename, replace grants,
//! restore defaults, delete.
//!
//! Rules (server-side; the UI only explains them):
//! - every write needs `platform.role.manage` over the whole company;
//! - **NOT_HELD**: whoever adds a code to a role, or widens the reach of one, must hold that code
//!   himself over the whole company (effective scope ALL). Nobody hands out what he lacks;
//! - **SELF_ESCALATION**: nobody adds to (or widens) a role he holds himself; removing is allowed;
//! - the `owner` role is read-only (it always holds every code, so the company keeps an owner with
//!   full powers; the last-owner rule of assignments stays in [`crate::roles`]);
//! - a reach other than ASSIGNED only for a code that is about people ([`catalog::accepts`]);
//! - optimistic concurrency: a grants change names the `version` it read (409 STALE_VERSION);
//! - every change is audited with before/after in the same transaction; adding a sensitive code
//!   also writes `security_alert.role.sensitive_grant`; a refusal for a missing permission,
//!   NOT_HELD or SELF_ESCALATION writes `security_alert.role.denied` (own transaction);
//! - a change takes effect on the next request of every holder (nothing is cached).

use std::collections::BTreeMap;

use db::{Database, DbError, TenantTx};
use kernel::{AppError, ErrorCode, FieldError};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::catalog::{self, RoleTemplate};
use crate::check::held_scopes;
use crate::roles::{RoleGrant, RoleView, denial_target_role, is_role_code, load_roles, refuse};
use crate::{
    AccessAction, AccessChange, AccessDenial, Caller, ChangeLog, DataScope, DefaultRole,
    DenialReason, GrantReach, ROLE_MANAGE, Registry, field_error, query_failed,
};

const MAX_NAME: usize = 100;
const MAX_DESCRIPTION: usize = 300;

/// `POST /v1/access/roles`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RoleCreateInput {
    pub name_ar: String,
    pub name_en: String,
    pub description_ar: Option<String>,
    pub description_en: Option<String>,
    /// Start with the grants of this role (not `owner`).
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[a-z][a-z0-9_.]{0,62}$"))]
    pub copy_from_role_code: Option<String>,
    pub template: Option<RoleTemplate>,
}

/// `PATCH /v1/access/roles/{code}`: only the fields sent change; a description sent as null is
/// cleared.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RoleUpdateInput {
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>))]
    #[serde(default, deserialize_with = "present")]
    pub name_ar: Option<Option<String>>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>))]
    #[serde(default, deserialize_with = "present")]
    pub name_en: Option<Option<String>>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>))]
    #[serde(default, deserialize_with = "present")]
    pub description_ar: Option<Option<String>>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>))]
    #[serde(default, deserialize_with = "present")]
    pub description_en: Option<Option<String>>,
}

/// A field that is present (`Some`), with its value or null.
fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(deserializer).map(Some)
}

/// `PUT /v1/access/roles/{code}/grants`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RoleGrantsInput {
    /// The complete new set (at most one entry per code).
    pub grants: Vec<RoleGrant>,
    /// The `version` the editor read.
    pub expected_version: i32,
    /// Optional, 0–300 characters; stored in the audit row.
    pub reason: Option<String>,
}

/// `POST /v1/access/roles/{code}/restore-defaults`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RestoreDefaultsInput {
    pub expected_version: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReachChange {
    pub code: String,
    pub from: GrantReach,
    pub to: GrantReach,
}

/// The role after a grants change and the difference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RoleGrantsChange {
    pub role: RoleView,
    pub added: Vec<RoleGrant>,
    pub removed: Vec<String>,
    pub reach_changed: Vec<ReachChange>,
}

/// The editor's context: database, caller, audit, registry.
#[derive(Clone, Copy)]
pub struct Editor<'a> {
    pub database: &'a Database,
    pub caller: &'a Caller<'a>,
    pub log: &'a dyn ChangeLog,
    pub registry: &'a Registry,
}

impl Editor<'_> {
    /// Opens the caller's tenant transaction after checking `platform.role.manage` over the whole
    /// company. A refusal is recorded (after the request's transaction is rolled back).
    async fn begin_managing(
        &self,
        attempted: AccessAction,
        role_code: &str,
    ) -> Result<TenantTx, AppError> {
        let mut tx = self
            .database
            .begin_tenant(&self.caller.principal.tenant)
            .await?;
        match self.caller.require(&mut tx, ROLE_MANAGE).await {
            Ok(()) => Ok(tx),
            Err(error) if error.code == ErrorCode::Forbidden => {
                drop(tx);
                let denial =
                    self.denial(attempted, DenialReason::MissingPermission, role_code, &[]);
                Err(refuse(self.database, self.caller, self.log, denial, error).await)
            }
            Err(error) => Err(error),
        }
    }

    fn denial(
        &self,
        attempted: AccessAction,
        reason: DenialReason,
        role_code: &str,
        codes: &[String],
    ) -> AccessDenial {
        AccessDenial {
            attempted,
            reason,
            membership_id: self.caller.principal.membership_id,
            target: denial_target_role(role_code, codes),
        }
    }
}

/// One role row as the editor needs it (locked).
struct RoleRow {
    id: Uuid,
    code: String,
    is_system: bool,
    version: i32,
    grants: BTreeMap<String, GrantReach>,
}

async fn lock_role(tx: &mut TenantTx, code: &str) -> Result<Option<RoleRow>, AppError> {
    if !is_role_code(code) {
        return Ok(None);
    }
    let Some(row) = sqlx::query(
        "SELECT id, code, is_system, version FROM roles WHERE tenant_id = $1 AND code = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock role"))?
    else {
        return Ok(None);
    };
    let read = || -> Result<(Uuid, String, bool, i32), sqlx::Error> {
        Ok((
            row.try_get("id")?,
            row.try_get("code")?,
            row.try_get("is_system")?,
            row.try_get("version")?,
        ))
    };
    let (id, code, is_system, version) = read().map_err(query_failed("read role"))?;
    let grants = current_grants(tx, id).await?;
    Ok(Some(RoleRow {
        id,
        code,
        is_system,
        version,
        grants,
    }))
}

async fn current_grants(
    tx: &mut TenantTx,
    role_id: Uuid,
) -> Result<BTreeMap<String, GrantReach>, AppError> {
    let rows = sqlx::query(
        "SELECT permission_code, reach FROM role_permissions WHERE tenant_id = $1 AND role_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(role_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read role grants"))?;
    rows.iter()
        .map(|row| {
            let code: String = row.try_get("permission_code")?;
            let reach: String = row.try_get("reach")?;
            let reach = GrantReach::from_db(&reach)
                .ok_or_else(|| sqlx::Error::Decode("unknown grant reach".into()))?;
            Ok((code, reach))
        })
        .collect::<Result<BTreeMap<_, _>, sqlx::Error>>()
        .map_err(query_failed("decode role grant"))
}

fn read_only() -> AppError {
    AppError::validation(vec![field_error("role_code", "READ_ONLY")])
}

/// Checks a requested grant set: registered codes, no duplicates, reach allowed for the code.
fn validate_grants(
    registry: &Registry,
    grants: &[RoleGrant],
) -> Result<BTreeMap<String, GrantReach>, AppError> {
    let mut errors = Vec::new();
    let mut set = BTreeMap::new();
    for (index, grant) in grants.iter().enumerate() {
        // Only a registered code is echoed as a field name (it is then a known constant).
        let Some(def) = registry.get(&grant.code) else {
            errors.push(field_error(
                format!("grants[{index}].code"),
                "UNKNOWN_PERMISSION",
            ));
            continue;
        };
        let code = def.permission.code();
        if !catalog::accepts(code, grant.reach) {
            errors.push(field_error(code, "NOT_SCOPED"));
        }
        if set.insert(code.to_owned(), grant.reach).is_some() {
            errors.push(field_error(code, "DUPLICATE"));
        }
    }
    if errors.is_empty() {
        Ok(set)
    } else {
        Err(AppError::validation(errors))
    }
}

/// The difference between two grant sets: (added, removed, reach changed, escalating codes).
/// Escalating = added, or a reach change whose new reach is not inside the old one.
type Diff = (Vec<RoleGrant>, Vec<String>, Vec<ReachChange>, Vec<String>);

fn diff(before: &BTreeMap<String, GrantReach>, after: &BTreeMap<String, GrantReach>) -> Diff {
    let mut added = Vec::new();
    let mut changed = Vec::new();
    let mut escalating = Vec::new();
    for (code, reach) in after {
        match before.get(code) {
            None => {
                added.push(RoleGrant {
                    code: code.clone(),
                    reach: *reach,
                });
                escalating.push(code.clone());
            }
            Some(old) if old != reach => {
                changed.push(ReachChange {
                    code: code.clone(),
                    from: *old,
                    to: *reach,
                });
                if !old.contains(*reach) {
                    escalating.push(code.clone());
                }
            }
            Some(_) => {}
        }
    }
    let removed = before
        .keys()
        .filter(|code| !after.contains_key(*code))
        .cloned()
        .collect();
    (added, removed, changed, escalating)
}

/// NOT_HELD: the codes among `codes` the caller does not hold over the whole company.
async fn not_held(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    codes: &[String],
) -> Result<Vec<String>, AppError> {
    if codes.is_empty() {
        return Ok(Vec::new());
    }
    let held = held_scopes(tx, &caller.principal, None).await?;
    Ok(codes
        .iter()
        .filter(|code| {
            !held
                .iter()
                .any(|(held_code, scope)| held_code == *code && *scope == DataScope::All)
        })
        .cloned()
        .collect())
}

fn not_held_error(codes: &[String]) -> AppError {
    AppError {
        code: ErrorCode::Forbidden,
        message: "You can't grant a permission or reach you don't hold.".to_owned(),
        details: codes
            .iter()
            .map(|code| FieldError {
                field: code.clone(),
                code: "NOT_HELD".to_owned(),
            })
            .collect(),
    }
}

/// Whether the caller's membership holds the role (any scope).
async fn holds_role(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    role_code: &str,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM membership_roles WHERE tenant_id = $1 AND membership_id = $2 \
           AND role_code = $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .bind(role_code)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read own roles"))
}

fn grants_json(grants: &BTreeMap<String, GrantReach>) -> serde_json::Value {
    json!(
        grants
            .iter()
            .map(|(code, reach)| json!({"code": code, "reach": reach.db_value()}))
            .collect::<Vec<_>>()
    )
}

fn sensitive_of<'a>(codes: impl Iterator<Item = &'a String>) -> Vec<String> {
    codes
        .filter(|code| catalog::meta(code).sensitive)
        .cloned()
        .collect()
}

/// Writes the grant set of a role (delete removed, insert added, update reach), bumps the version,
/// marks a default role customized (unless `restoring`) and the current catalog reviewed.
async fn write_grants(
    tx: &mut TenantTx,
    registry: &Registry,
    role: &RoleRow,
    after: &BTreeMap<String, GrantReach>,
    restoring: bool,
) -> Result<(), AppError> {
    let tenant_id = *tx.tenant().tenant_id.as_uuid();
    let removed: Vec<&str> = role
        .grants
        .keys()
        .filter(|c| !after.contains_key(*c))
        .map(String::as_str)
        .collect();
    if !removed.is_empty() {
        sqlx::query(
            "DELETE FROM role_permissions WHERE tenant_id = $1 AND role_id = $2 \
             AND permission_code = ANY($3::text[])",
        )
        .bind(tenant_id)
        .bind(role.id)
        .bind(&removed)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("remove grants"))?;
    }
    let (codes, reaches): (Vec<&str>, Vec<&str>) = after
        .iter()
        .filter(|(code, reach)| role.grants.get(*code) != Some(*reach))
        .map(|(code, reach)| (code.as_str(), reach.db_value()))
        .unzip();
    if !codes.is_empty() {
        sqlx::query(
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach) \
             SELECT $1, $2, code, reach FROM unnest($3::text[], $4::text[]) AS g (code, reach) \
             ON CONFLICT (tenant_id, role_id, permission_code) DO UPDATE SET reach = EXCLUDED.reach",
        )
        .bind(tenant_id)
        .bind(role.id)
        .bind(&codes)
        .bind(&reaches)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("write grants"))?;
    }
    let catalog: Vec<&str> = registry.iter().map(|def| def.permission.code()).collect();
    sqlx::query(
        "UPDATE roles SET version = version + 1, customized = $3, reviewed_codes = $4 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant_id)
    .bind(role.id)
    .bind(role.is_system && !restoring)
    .bind(&catalog)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("bump role version"))?;
    // T-0156: a later check in this request reads the new grants.
    crate::request_cache::clear();
    Ok(())
}

/// Replaces the grants of a role. See the module rules.
pub async fn replace_grants(
    editor: Editor<'_>,
    role_code: &str,
    input: &RoleGrantsInput,
) -> Result<RoleGrantsChange, AppError> {
    let mut tx = editor
        .begin_managing(AccessAction::RoleGrantsUpdate, role_code)
        .await?;
    let reason = clean_text(input.reason.as_deref(), "reason", MAX_DESCRIPTION)?;
    let role = lock_role(&mut tx, role_code)
        .await?
        .ok_or_else(AppError::not_found)?;
    if role.code == DefaultRole::Owner.code() {
        return Err(read_only());
    }
    let after = validate_grants(editor.registry, &input.grants)?;
    apply(
        editor,
        tx,
        role,
        after,
        input.expected_version,
        reason,
        false,
    )
    .await
}

/// Puts a default role (not `owner`) back to its shipped grants, all at ASSIGNED.
pub async fn restore_defaults(
    editor: Editor<'_>,
    role_code: &str,
    input: &RestoreDefaultsInput,
) -> Result<RoleGrantsChange, AppError> {
    let mut tx = editor
        .begin_managing(AccessAction::RoleRestoreDefaults, role_code)
        .await?;
    let role = lock_role(&mut tx, role_code)
        .await?
        .ok_or_else(AppError::not_found)?;
    let default = match DefaultRole::from_code(&role.code) {
        Some(DefaultRole::Owner) => return Err(read_only()),
        Some(default) if role.is_system => default,
        _ => {
            return Err(AppError::validation(vec![field_error(
                "role_code",
                "NOT_SYSTEM_ROLE",
            )]));
        }
    };
    let after = editor
        .registry
        .defaults_of(default)
        .into_iter()
        .map(|code| (code.to_owned(), GrantReach::Assigned))
        .collect();
    apply(editor, tx, role, after, input.expected_version, None, true).await
}

/// The shared tail of a grants change: version, NOT_HELD, SELF_ESCALATION, write, audit.
async fn apply(
    editor: Editor<'_>,
    mut tx: TenantTx,
    role: RoleRow,
    after: BTreeMap<String, GrantReach>,
    expected_version: i32,
    reason: Option<String>,
    restoring: bool,
) -> Result<RoleGrantsChange, AppError> {
    let action = if restoring {
        AccessAction::RoleRestoreDefaults
    } else {
        AccessAction::RoleGrantsUpdate
    };
    if role.version != expected_version {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "Someone else changed this role. Reload it.".to_owned(),
            details: vec![field_error("expected_version", "STALE_VERSION")],
        });
    }
    let (added, removed, reach_changed, escalating) = diff(&role.grants, &after);
    let missing = not_held(&mut tx, editor.caller, &escalating).await?;
    if !missing.is_empty() {
        drop(tx);
        let denial = editor.denial(action, DenialReason::NotHeld, &role.code, &missing);
        let error = not_held_error(&missing);
        return Err(refuse(editor.database, editor.caller, editor.log, denial, error).await);
    }
    if !escalating.is_empty() && holds_role(&mut tx, editor.caller, &role.code).await? {
        drop(tx);
        let denial = editor.denial(
            action,
            DenialReason::SelfEscalation,
            &role.code,
            &escalating,
        );
        let error = AppError {
            code: ErrorCode::Forbidden,
            message: "You can't add permissions to a role you hold.".to_owned(),
            details: vec![field_error("grants", "SELF_ESCALATION")],
        };
        return Err(refuse(editor.database, editor.caller, editor.log, denial, error).await);
    }
    write_grants(&mut tx, editor.registry, &role, &after, restoring).await?;
    editor
        .log
        .record(
            &mut tx,
            AccessChange {
                action,
                entity_id: Some(role.id),
                before: Some(json!({"code": role.code, "version": role.version, "grants": grants_json(&role.grants)})),
                after: Some(json!({
                    "code": role.code,
                    "version": role.version + 1,
                    "grants": grants_json(&after),
                    "reason": reason,
                })),
            },
        )
        .await?;
    let sensitive = sensitive_of(added.iter().map(|grant| &grant.code));
    if !sensitive.is_empty() {
        record_sensitive(editor, &mut tx, role.id, &role.code, &sensitive).await?;
    }
    let view = load_roles(&mut tx, editor.registry, Some(&role.code))
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(RoleGrantsChange {
        role: view,
        added,
        removed,
        reach_changed,
    })
}

async fn record_sensitive(
    editor: Editor<'_>,
    tx: &mut TenantTx,
    role_id: Uuid,
    role_code: &str,
    codes: &[String],
) -> Result<(), AppError> {
    editor
        .log
        .record(
            tx,
            AccessChange {
                action: AccessAction::SensitiveGrant,
                entity_id: Some(role_id),
                before: None,
                after: Some(json!({"code": role_code, "added_sensitive": codes})),
            },
        )
        .await
}

/// Trims an optional text; empty = none; longer than `max` characters = 400 TOO_LONG.
fn clean_text(value: Option<&str>, field: &str, max: usize) -> Result<Option<String>, AppError> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if value.chars().count() > max {
        return Err(AppError::validation(vec![field_error(field, "TOO_LONG")]));
    }
    Ok(Some(value.to_owned()))
}

/// A required name: trimmed, 1–100 characters.
fn clean_name(value: &str, field: &str, errors: &mut Vec<FieldError>) -> String {
    let value = value.trim();
    if value.is_empty() {
        errors.push(field_error(field, "REQUIRED"));
    } else if value.chars().count() > MAX_NAME {
        errors.push(field_error(field, "TOO_LONG"));
    }
    value.to_owned()
}

fn description(value: Option<&str>, field: &str, errors: &mut Vec<FieldError>) -> Option<String> {
    match clean_text(value, field, MAX_DESCRIPTION) {
        Ok(value) => value,
        Err(error) => {
            errors.extend(error.details);
            None
        }
    }
}

/// Names already used by another role of the tenant (case-insensitive): the TAKEN errors.
async fn taken_names(
    tx: &mut TenantTx,
    except: Option<Uuid>,
    name_ar: Option<&str>,
    name_en: Option<&str>,
) -> Result<Vec<FieldError>, AppError> {
    let row = sqlx::query(
        "SELECT \
           EXISTS (SELECT 1 FROM roles WHERE tenant_id = $1 AND lower(name_ar) = lower($3) \
                   AND ($2::uuid IS NULL OR id <> $2)) AS ar, \
           EXISTS (SELECT 1 FROM roles WHERE tenant_id = $1 AND lower(name_en) = lower($4) \
                   AND ($2::uuid IS NULL OR id <> $2)) AS en",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(except)
    .bind(name_ar)
    .bind(name_en)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check role names"))?;
    let ar: bool = row.try_get("ar").map_err(query_failed("read role names"))?;
    let en: bool = row.try_get("en").map_err(query_failed("read role names"))?;
    let mut errors = Vec::new();
    if ar {
        errors.push(field_error("name_ar", "TAKEN"));
    }
    if en {
        errors.push(field_error("name_en", "TAKEN"));
    }
    Ok(errors)
}

/// Serializes the name checks of role creates and renames in one tenant until the transaction ends
/// (two concurrent creates with the same name must not both pass [`taken_names`]).
async fn lock_role_names(tx: &mut TenantTx) -> Result<(), AppError> {
    let key = format!("access.role_names.{}", tx.tenant().tenant_id.as_uuid());
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(key)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock role names"))?;
    Ok(())
}

/// A server-generated custom role code: `c_` + 8 random hex characters (spec 06 D3).
fn new_role_code() -> String {
    let random = Uuid::now_v7().simple().to_string();
    format!("c_{}", &random[24..])
}

/// Creates a custom role: empty, a copy of a role, or a starter template.
pub async fn create_role(
    editor: Editor<'_>,
    input: &RoleCreateInput,
) -> Result<RoleView, AppError> {
    let action = AccessAction::RoleCreate;
    let mut tx = editor.begin_managing(action, "").await?;
    let mut errors = Vec::new();
    let name_ar = clean_name(&input.name_ar, "name_ar", &mut errors);
    let name_en = clean_name(&input.name_en, "name_en", &mut errors);
    let description_ar = description(
        input.description_ar.as_deref(),
        "description_ar",
        &mut errors,
    );
    let description_en = description(
        input.description_en.as_deref(),
        "description_en",
        &mut errors,
    );
    if input.copy_from_role_code.is_some() && input.template.is_some() {
        errors.push(field_error("copy_from_role_code", "NOT_ALLOWED"));
    }
    if !errors.is_empty() {
        return Err(AppError::validation(errors));
    }
    let grants: BTreeMap<String, GrantReach> = match (&input.copy_from_role_code, input.template) {
        (Some(source), _) => {
            if source == DefaultRole::Owner.code() {
                return Err(AppError::validation(vec![field_error(
                    "copy_from_role_code",
                    "READ_ONLY",
                )]));
            }
            lock_role(&mut tx, source)
                .await?
                .ok_or_else(|| {
                    AppError::validation(vec![field_error("copy_from_role_code", "UNKNOWN_ROLE")])
                })?
                .grants
        }
        (None, Some(template)) => template
            .codes(editor.registry.iter().map(|def| def.permission.code()))
            .into_iter()
            .map(|code| (code, GrantReach::Assigned))
            .collect(),
        (None, None) => BTreeMap::new(),
    };
    lock_role_names(&mut tx).await?;
    let taken = taken_names(&mut tx, None, Some(&name_ar), Some(&name_en)).await?;
    if !taken.is_empty() {
        return Err(AppError::validation(taken));
    }
    let codes: Vec<String> = grants.keys().cloned().collect();
    let missing = not_held(&mut tx, editor.caller, &codes).await?;
    if !missing.is_empty() {
        drop(tx);
        let denial = editor.denial(action, DenialReason::NotHeld, "", &missing);
        let error = not_held_error(&missing);
        return Err(refuse(editor.database, editor.caller, editor.log, denial, error).await);
    }
    let code = new_role_code();
    let catalog: Vec<&str> = editor
        .registry
        .iter()
        .map(|def| def.permission.code())
        .collect();
    let role_id: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, code, name_ar, name_en, description_ar, description_en, is_system, \
           reviewed_codes, created_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6, false, $7, $8) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&code)
    .bind(&name_ar)
    .bind(&name_en)
    .bind(&description_ar)
    .bind(&description_en)
    .bind(&catalog)
    .bind(editor.caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("create role"))?;
    if !grants.is_empty() {
        let (codes, reaches): (Vec<&str>, Vec<&str>) = grants
            .iter()
            .map(|(c, r)| (c.as_str(), r.db_value()))
            .unzip();
        sqlx::query(
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach) \
             SELECT $1, $2, code, reach FROM unnest($3::text[], $4::text[]) AS g (code, reach)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(role_id)
        .bind(&codes)
        .bind(&reaches)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("write copied grants"))?;
    }
    editor
        .log
        .record(
            &mut tx,
            AccessChange {
                action,
                entity_id: Some(role_id),
                before: None,
                after: Some(json!({
                    "code": code,
                    "name_ar": name_ar,
                    "name_en": name_en,
                    "copy_from_role_code": input.copy_from_role_code,
                    "template": input.template,
                    "grants": grants_json(&grants),
                })),
            },
        )
        .await?;
    let sensitive = sensitive_of(grants.keys());
    if !sensitive.is_empty() {
        record_sensitive(editor, &mut tx, role_id, &code, &sensitive).await?;
    }
    let view = load_roles(&mut tx, editor.registry, Some(&code))
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(view)
}

/// Renames a custom role or changes a role's descriptions.
pub async fn update_role(
    editor: Editor<'_>,
    role_code: &str,
    input: &RoleUpdateInput,
) -> Result<RoleView, AppError> {
    let mut tx = editor
        .begin_managing(AccessAction::RoleUpdate, role_code)
        .await?;
    let role = lock_role(&mut tx, role_code)
        .await?
        .ok_or_else(AppError::not_found)?;
    let before = load_roles(&mut tx, editor.registry, Some(&role.code))
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    let mut errors = Vec::new();
    let mut name = |value: &Option<Option<String>>, field: &str, current: &str| match value {
        None => current.to_owned(),
        Some(_) if role.is_system => {
            errors.push(field_error(field, "SYSTEM_ROLE"));
            current.to_owned()
        }
        Some(None) => {
            errors.push(field_error(field, "REQUIRED"));
            current.to_owned()
        }
        Some(Some(value)) => clean_name(value, field, &mut errors),
    };
    let name_ar = name(&input.name_ar, "name_ar", &before.name_ar);
    let name_en = name(&input.name_en, "name_en", &before.name_en);
    let description_ar = match &input.description_ar {
        None => before.description_ar.clone(),
        Some(value) => description(value.as_deref(), "description_ar", &mut errors),
    };
    let description_en = match &input.description_en {
        None => before.description_en.clone(),
        Some(value) => description(value.as_deref(), "description_en", &mut errors),
    };
    if !errors.is_empty() {
        return Err(AppError::validation(errors));
    }
    lock_role_names(&mut tx).await?;
    let taken = taken_names(&mut tx, Some(role.id), Some(&name_ar), Some(&name_en)).await?;
    if !taken.is_empty() {
        return Err(AppError::validation(taken));
    }
    sqlx::query(
        "UPDATE roles SET name_ar = $3, name_en = $4, description_ar = $5, description_en = $6 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(role.id)
    .bind(&name_ar)
    .bind(&name_en)
    .bind(&description_ar)
    .bind(&description_en)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update role"))?;
    let after = load_roles(&mut tx, editor.registry, Some(&role.code))
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    let names = |view: &RoleView| {
        json!({
            "code": view.code,
            "name_ar": view.name_ar,
            "name_en": view.name_en,
            "description_ar": view.description_ar,
            "description_en": view.description_en,
        })
    };
    editor
        .log
        .record(
            &mut tx,
            AccessChange {
                action: AccessAction::RoleUpdate,
                entity_id: Some(role.id),
                before: Some(names(&before)),
                after: Some(names(&after)),
            },
        )
        .await?;
    tx.commit().await?;
    Ok(after)
}

/// 409 `role_code`: no user holds the role, but something else names it (a task, a template).
pub const ROLE_NAMED: &str = "ROLE_NAMED";

/// Deletes a custom role that no user holds (409 ROLE_IN_USE otherwise) and nothing else names
/// (409 [`ROLE_NAMED`]).
pub async fn delete_role(editor: Editor<'_>, role_code: &str) -> Result<(), AppError> {
    let mut tx = editor
        .begin_managing(AccessAction::RoleDelete, role_code)
        .await?;
    let role = lock_role(&mut tx, role_code)
        .await?
        .ok_or_else(AppError::not_found)?;
    if role.is_system {
        return Err(AppError::validation(vec![field_error(
            "role_code",
            "SYSTEM_ROLE",
        )]));
    }
    let users: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM membership_roles WHERE tenant_id = $1 AND role_code = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&role.code)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("count role users"))?;
    if users > 0 {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "The role is still assigned to users.".to_owned(),
            details: vec![field_error("role_code", "ROLE_IN_USE")],
        });
    }
    let before = load_roles(&mut tx, editor.registry, Some(&role.code))
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    // role_permissions go with the role (ON DELETE CASCADE); an assignment created meanwhile makes
    // the membership_roles FK refuse the delete, and so does a task that names the role (23503 → 409 below).
    sqlx::query("DELETE FROM roles WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(role.id)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            let error = DbError::from(error);
            if error.sqlstate().as_deref() == Some("23503") {
                AppError {
                    code: ErrorCode::Conflict,
                    message: "The role is still named elsewhere, such as in a task.".to_owned(),
                    details: vec![field_error("role_code", ROLE_NAMED)],
                }
            } else {
                tracing::error!(
                    sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
                    "role delete failed"
                );
                AppError::from(error)
            }
        })?;
    editor
        .log
        .record(
            &mut tx,
            AccessChange {
                action: AccessAction::RoleDelete,
                entity_id: Some(role.id),
                before: Some(json!({
                    "code": before.code,
                    "name_ar": before.name_ar,
                    "name_en": before.name_en,
                    "grants": grants_json(&role.grants),
                })),
                after: None,
            },
        )
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[(&str, GrantReach)]) -> BTreeMap<String, GrantReach> {
        items.iter().map(|(c, r)| ((*c).to_owned(), *r)).collect()
    }

    #[test]
    fn diff_marks_additions_and_widenings_as_escalating() {
        let before = set(&[
            ("a.b.read", GrantReach::Assigned),
            ("a.b.write", GrantReach::Team),
            ("a.c.read", GrantReach::Team),
            ("a.d.read", GrantReach::Assigned),
        ]);
        let after = set(&[
            ("a.b.read", GrantReach::Team),      // narrowed: not escalating
            ("a.b.write", GrantReach::Assigned), // widened: escalating
            ("a.c.read", GrantReach::OwnSelf),   // TEAM → SELF: different people, escalating
            ("a.e.read", GrantReach::OwnSelf),   // added
        ]);
        let (added, removed, changed, escalating) = diff(&before, &after);
        assert_eq!(
            added,
            vec![RoleGrant {
                code: "a.e.read".to_owned(),
                reach: GrantReach::OwnSelf
            }]
        );
        assert_eq!(removed, vec!["a.d.read".to_owned()]);
        assert_eq!(changed.len(), 3);
        assert_eq!(escalating, vec!["a.b.write", "a.c.read", "a.e.read"]);
        let (_, removed_only, _, none) = diff(&before, &BTreeMap::new());
        assert_eq!(removed_only.len(), 4);
        assert!(none.is_empty(), "removing never escalates");
    }

    #[test]
    fn grant_validation() {
        const DEFS: &[crate::PermissionDef] = &[
            crate::PermissionDef {
                permission: crate::Permission::new("time.attendance.read"),
                description: "x",
                roles: &[],
            },
            crate::PermissionDef {
                permission: crate::Permission::new("payroll.run.lock"),
                description: "x",
                roles: &[],
            },
        ];
        const MODULES: &[&[crate::PermissionDef]] = &[DEFS];
        let registry = Registry::new(MODULES);
        let grant = |code: &str, reach| RoleGrant {
            code: code.to_owned(),
            reach,
        };
        assert!(
            validate_grants(
                &registry,
                &[
                    grant("time.attendance.read", GrantReach::Team),
                    grant("payroll.run.lock", GrantReach::Assigned)
                ]
            )
            .is_ok()
        );
        let codes = |grants: &[RoleGrant]| {
            validate_grants(&registry, grants)
                .unwrap_err()
                .details
                .into_iter()
                .map(|d| format!("{}:{}", d.field, d.code))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            codes(&[grant("payroll.run.lock", GrantReach::Team)]),
            ["payroll.run.lock:NOT_SCOPED"]
        );
        assert_eq!(
            codes(&[grant("Evil<script>", GrantReach::Assigned)]),
            ["grants[0].code:UNKNOWN_PERMISSION"]
        );
        assert_eq!(
            codes(&[
                grant("time.attendance.read", GrantReach::Team),
                grant("time.attendance.read", GrantReach::Assigned)
            ]),
            ["time.attendance.read:DUPLICATE"]
        );
    }

    #[test]
    fn generated_codes_fit_the_role_code_format() {
        let a = new_role_code();
        assert!(
            is_role_code(&a) && a.len() == 10 && a.starts_with("c_"),
            "{a}"
        );
        assert_ne!(a, new_role_code());
    }

    #[test]
    fn update_input_tells_null_from_absent() {
        let input: RoleUpdateInput =
            serde_json::from_str(r#"{"description_ar": null, "name_en": "X"}"#).unwrap();
        assert_eq!(input.description_ar, Some(None));
        assert_eq!(input.description_en, None);
        assert_eq!(input.name_en, Some(Some("X".to_owned())));
    }
}
