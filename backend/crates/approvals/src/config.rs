//! Request types and approval chains (spec §3, §7; design delta D3, D4). OWNER / HR_ADMIN configure
//! (`approvals.type.manage`); everyone with `approvals.type.read` sees the types. Every change is
//! audited with before/after (spec §10). No delete: a type is disabled, a chain deactivated.
//! Editing a chain bumps its `version`; running requests keep their own snapshot.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::{DbError, TenantTx};
use kernel::{AppError, ErrorCode, PageInfo, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::Row;
use uuid::Uuid;

use crate::chain::{ChainCandidate, StepActor, StepSpec, validate_steps};
use crate::condition::{Condition, is_fact_key};
use crate::{Approvals, TYPE_MANAGE, TYPE_READ, field_error, org, query_failed};

pub const TYPE_CREATE: Action = Action::new("approvals.type.create");
pub const TYPE_UPDATE: Action = Action::new("approvals.type.update");
pub const CHAIN_CREATE: Action = Action::new("approvals.chain.create");
pub const CHAIN_UPDATE: Action = Action::new("approvals.chain.update");

/// Who may submit requests of a type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SubmitMode {
    /// Only for oneself.
    #[serde(rename = "SELF")]
    OwnSelf,
    /// Only for another person (HR on behalf).
    OnBehalf,
    Both,
}

impl SubmitMode {
    fn db_value(self) -> &'static str {
        match self {
            SubmitMode::OwnSelf => "SELF",
            SubmitMode::OnBehalf => "ON_BEHALF",
            SubmitMode::Both => "BOTH",
        }
    }

    fn from_db(value: &str) -> Self {
        match value {
            "SELF" => SubmitMode::OwnSelf,
            "ON_BEHALF" => SubmitMode::OnBehalf,
            _ => SubmitMode::Both,
        }
    }

    pub(crate) fn allows_self(self) -> bool {
        self != SubmitMode::OnBehalf
    }

    pub(crate) fn allows_on_behalf(self) -> bool {
        self != SubmitMode::OwnSelf
    }
}

/// A new request type.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RequestTypeInput {
    /// `^[a-z][a-z0-9_.]{0,62}$`, unique in the company, never changes.
    pub code: String,
    /// 1–200 characters.
    pub name_ar: String,
    /// 1–200 characters.
    pub name_en: String,
    /// Owning module of a built-in type (`leave`, `loans` …); omit for a company-defined type.
    pub module: Option<String>,
    pub enabled: bool,
    pub submit_mode: SubmitMode,
}

/// The editable fields of a request type (full replace).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RequestTypeUpdate {
    pub name_ar: String,
    pub name_en: String,
    pub enabled: bool,
    pub submit_mode: SubmitMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequestType {
    pub id: Uuid,
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub module: Option<String>,
    pub enabled: bool,
    pub submit_mode: SubmitMode,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Every request type of the company (a bounded configuration list: always one page).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequestTypePage {
    pub items: Vec<RequestType>,
    pub page: PageInfo,
}

/// A chain (create and full replace).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ChainInput {
    /// 1–200 characters.
    pub name: String,
    /// 0–10000; higher wins; unique among the active chains of the type.
    pub priority: i32,
    /// Safe condition (`all` / `any` / `{field, op, value}`); null = matches everything (fallback).
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Object>))]
    pub condition: Option<Value>,
    /// 1–20 ordered steps.
    pub steps: Vec<StepSpec>,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Chain {
    pub id: Uuid,
    pub request_type_id: Uuid,
    pub name: String,
    pub priority: i32,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Object>, required = true))]
    pub condition: Option<Value>,
    pub steps: Vec<StepSpec>,
    pub active: bool,
    /// +1 on every change.
    pub version: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// The chains of one request type (bounded: always one page), highest priority first.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ChainPage {
    pub items: Vec<Chain>,
    pub page: PageInfo,
}

macro_rules! type_columns {
    () => {
        "id, code, name_ar, name_en, module, enabled, submit_mode, created_at, updated_at"
    };
}

macro_rules! chain_columns {
    () => {
        "id, request_type_id, name, priority, condition, steps, active, version, created_at, updated_at"
    };
}

// --- request types --------------------------------------------------------------------------------

/// Needs `approvals.type.read`.
pub async fn list_types(
    engine: &Approvals,
    caller: &Caller<'_>,
) -> Result<RequestTypePage, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, TYPE_READ).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        type_columns!(),
        " FROM approval_request_types WHERE tenant_id = $1 ORDER BY code"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list request types"))?;
    tx.commit().await?;
    let items = rows
        .iter()
        .map(to_type)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read request type"))?;
    Ok(RequestTypePage {
        items,
        page: PageInfo::last(),
    })
}

/// Needs `approvals.type.manage`. Audited.
pub async fn create_type(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &RequestTypeInput,
) -> Result<RequestType, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    let mut problems = names_problems(&input.name_ar, &input.name_en);
    if !crate::chain::is_role_code(&input.code) {
        problems.push(field_error("code", "INVALID_VALUE"));
    }
    if input
        .module
        .as_deref()
        .is_some_and(|module| !is_fact_key(module))
    {
        problems.push(field_error("module", "INVALID_VALUE"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let row = sqlx::query(concat!("INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en, module, enabled, submit_mode) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING ", type_columns!()))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.code)
    .bind(input.name_ar.trim())
    .bind(input.name_en.trim())
    .bind(&input.module)
    .bind(input.enabled)
    .bind(input.submit_mode.db_value())
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_conflict("code", "A request type with this code already exists."))?;
    let created = to_type(&row).map_err(query_failed("read request type"))?;
    record(
        &mut tx,
        caller,
        meta,
        TYPE_CREATE,
        "approval_request_type",
        created.id,
        None,
        Some(type_snapshot(&created)),
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `approvals.type.manage`. Audited. 404 for an unknown id.
pub async fn update_type(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &RequestTypeUpdate,
) -> Result<RequestType, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    let problems = names_problems(&input.name_ar, &input.name_en);
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let before = find_type(&mut tx, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let row = sqlx::query(concat!("UPDATE approval_request_types SET name_ar = $3, name_en = $4, enabled = $5, submit_mode = $6 \
         WHERE tenant_id = $1 AND id = $2 RETURNING ", type_columns!()))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.name_ar.trim())
    .bind(input.name_en.trim())
    .bind(input.enabled)
    .bind(input.submit_mode.db_value())
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("update request type"))?;
    let after = to_type(&row).map_err(query_failed("read request type"))?;
    record(
        &mut tx,
        caller,
        meta,
        TYPE_UPDATE,
        "approval_request_type",
        id,
        Some(type_snapshot(&before)),
        Some(type_snapshot(&after)),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// A module's built-in request type and its default chain (e.g. `leave`, card T-0118).
#[derive(Debug, Clone)]
pub struct BuiltinType {
    pub code: &'static str,
    pub module: &'static str,
    pub name_ar: &'static str,
    pub name_en: &'static str,
    /// Steps of the fallback chain (priority 0, no condition) created with the type.
    pub default_steps: Vec<StepSpec>,
}

/// Creates the built-in type with its default chain in the caller's transaction the first time
/// the owning module needs it (idempotent, safe under concurrency: the unique code decides). An
/// existing type is never touched — the company edits it like any other (`approvals.type.manage`).
pub async fn ensure_builtin_type(tx: &mut TenantTx, builtin: &BuiltinType) -> Result<(), AppError> {
    validate_steps(&builtin.default_steps)?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let created: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en, module) \
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (tenant_id, code) DO NOTHING RETURNING id",
    )
    .bind(tenant)
    .bind(builtin.code)
    .bind(builtin.name_ar)
    .bind(builtin.name_en)
    .bind(builtin.module)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("insert built-in request type"))?;
    if let Some(request_type_id) = created {
        sqlx::query(
            "INSERT INTO approval_chains (tenant_id, request_type_id, name, priority, steps) \
             VALUES ($1, $2, 'Default', 0, $3)",
        )
        .bind(tenant)
        .bind(request_type_id)
        .bind(steps_json(&builtin.default_steps)?)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("insert built-in chain"))?;
    }
    Ok(())
}

pub(crate) async fn find_type(
    tx: &mut TenantTx,
    id: Uuid,
) -> Result<Option<RequestType>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        type_columns!(),
        " FROM approval_request_types WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find request type"))?;
    row.as_ref()
        .map(to_type)
        .transpose()
        .map_err(query_failed("read request type"))
}

pub(crate) async fn find_type_by_code(
    tx: &mut TenantTx,
    code: &str,
) -> Result<Option<RequestType>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        type_columns!(),
        " FROM approval_request_types WHERE tenant_id = $1 AND code = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find request type"))?;
    row.as_ref()
        .map(to_type)
        .transpose()
        .map_err(query_failed("read request type"))
}

// --- chains ---------------------------------------------------------------------------------------

/// Needs `approvals.type.manage`. 404 for an unknown type.
pub async fn list_chains(
    engine: &Approvals,
    caller: &Caller<'_>,
    request_type_id: Uuid,
) -> Result<ChainPage, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    find_type(&mut tx, request_type_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let items = chains_of(&mut tx, request_type_id).await?;
    tx.commit().await?;
    Ok(ChainPage {
        items,
        page: PageInfo::last(),
    })
}

/// Needs `approvals.type.manage`. Audited. 409 when another active chain of the type has the same
/// priority.
pub async fn create_chain(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    request_type_id: Uuid,
    input: &ChainInput,
) -> Result<Chain, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    find_type(&mut tx, request_type_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    validate_chain(&mut tx, input).await?;
    let row = sqlx::query(concat!("INSERT INTO approval_chains (tenant_id, request_type_id, name, priority, condition, steps, active) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING ", chain_columns!()))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_type_id)
    .bind(input.name.trim())
    .bind(input.priority)
    .bind(&input.condition)
    .bind(steps_json(&input.steps)?)
    .bind(input.active)
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_conflict("priority", "Another active chain of this type has the same priority."))?;
    let chain = to_chain(&row)?;
    record(
        &mut tx,
        caller,
        meta,
        CHAIN_CREATE,
        "approval_chain",
        chain.id,
        None,
        Some(chain_snapshot(&chain)),
    )
    .await?;
    tx.commit().await?;
    Ok(chain)
}

/// Full replace; bumps `version`. Needs `approvals.type.manage`. Audited.
pub async fn update_chain(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    chain_id: Uuid,
    input: &ChainInput,
) -> Result<Chain, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    validate_chain(&mut tx, input).await?;
    let before = sqlx::query(concat!(
        "SELECT ",
        chain_columns!(),
        " FROM approval_chains WHERE tenant_id = $1 AND id = $2 FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(chain_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find chain"))?
    .as_ref()
    .map(to_chain)
    .transpose()?
    .ok_or_else(AppError::not_found)?;
    let row = sqlx::query(concat!("UPDATE approval_chains SET name = $3, priority = $4, condition = $5, steps = $6, active = $7, \
         version = version + 1 WHERE tenant_id = $1 AND id = $2 RETURNING ", chain_columns!()))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(chain_id)
    .bind(input.name.trim())
    .bind(input.priority)
    .bind(&input.condition)
    .bind(steps_json(&input.steps)?)
    .bind(input.active)
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_conflict("priority", "Another active chain of this type has the same priority."))?;
    let after = to_chain(&row)?;
    record(
        &mut tx,
        caller,
        meta,
        CHAIN_UPDATE,
        "approval_chain",
        chain_id,
        Some(chain_snapshot(&before)),
        Some(chain_snapshot(&after)),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// The chains of a type, highest priority first.
pub(crate) async fn chains_of(
    tx: &mut TenantTx,
    request_type_id: Uuid,
) -> Result<Vec<Chain>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        chain_columns!(),
        " FROM approval_chains WHERE tenant_id = $1 AND request_type_id = $2 \
         ORDER BY active DESC, priority DESC, created_at"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_type_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list chains"))?;
    rows.iter().map(to_chain).collect()
}

/// A stored chain as a selection candidate. A stored condition always parses (it was validated on
/// save); if it ever does not, the chain is treated as not matching and the event is logged.
pub(crate) fn candidate(chain: &Chain) -> ChainCandidate {
    let condition = chain.condition.as_ref().map(|value| {
        Condition::parse(value).unwrap_or_else(|_| {
            tracing::error!(chain_id = %chain.id, "stored chain condition does not parse");
            // `any` of nothing never holds.
            Condition::Any(Vec::new())
        })
    });
    ChainCandidate {
        id: chain.id,
        priority: chain.priority,
        active: chain.active,
        condition,
    }
}

async fn validate_chain(tx: &mut TenantTx, input: &ChainInput) -> Result<(), AppError> {
    let mut problems = Vec::new();
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 200 || name.chars().any(char::is_control) {
        problems.push(field_error("name", "INVALID_VALUE"));
    }
    if !(0..=10_000).contains(&input.priority) {
        problems.push(field_error("priority", "OUT_OF_RANGE"));
    }
    if let Some(condition) = &input.condition
        && let Err(error) = Condition::parse(condition)
    {
        problems.extend(error.details);
    }
    if let Err(error) = validate_steps(&input.steps) {
        problems.extend(error.details);
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    for (i, step) in input.steps.iter().enumerate() {
        match (step.actor, step.membership_id, &step.role_code) {
            (StepActor::Person, Some(membership), _)
                if !org::is_active_member(tx, membership).await? =>
            {
                problems.push(field_error(
                    format!("steps[{i}].membership_id"),
                    "NOT_FOUND",
                ));
            }
            (StepActor::Role, _, Some(code)) if !role_exists(tx, code).await? => {
                problems.push(field_error(format!("steps[{i}].role_code"), "NOT_FOUND"));
            }
            _ => {}
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

async fn role_exists(tx: &mut TenantTx, code: &str) -> Result<bool, AppError> {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM roles WHERE tenant_id = $1 AND code = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check role"))
}

fn names_problems(name_ar: &str, name_en: &str) -> Vec<kernel::FieldError> {
    let mut problems = Vec::new();
    for (field, value) in [("name_ar", name_ar), ("name_en", name_en)] {
        let value = value.trim();
        if value.is_empty() || value.chars().count() > 200 || value.chars().any(char::is_control) {
            problems.push(field_error(field, "INVALID_VALUE"));
        }
    }
    problems
}

fn steps_json(steps: &[StepSpec]) -> Result<Value, AppError> {
    serde_json::to_value(steps).map_err(|_| AppError::internal())
}

#[allow(clippy::too_many_arguments)]
async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    entity_type: &'static str,
    entity_id: Uuid,
    before: Option<Value>,
    after: Option<Value>,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type,
            entity_id: Some(entity_id),
            before,
            after,
        },
    )
    .await
    .map(|_| ())
}

fn type_snapshot(value: &RequestType) -> Value {
    serde_json::json!({
        "code": value.code, "name_ar": value.name_ar, "name_en": value.name_en, "module": value.module,
        "enabled": value.enabled, "submit_mode": value.submit_mode,
    })
}

fn chain_snapshot(value: &Chain) -> Value {
    serde_json::json!({
        "name": value.name, "priority": value.priority, "condition": value.condition,
        "steps": value.steps, "active": value.active, "version": value.version,
    })
}

/// A unique-key clash → 409 on `field`; any other failure is logged by SQLSTATE (500).
fn unique_conflict(
    field: &'static str,
    message: &'static str,
) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        if error.sqlstate().as_deref() == Some("23505") {
            return AppError {
                code: ErrorCode::Conflict,
                message: message.to_owned(),
                details: vec![field_error(field, "DUPLICATE")],
            };
        }
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            "approvals configuration write failed"
        );
        AppError::from(error)
    }
}

fn to_type(row: &sqlx::postgres::PgRow) -> Result<RequestType, sqlx::Error> {
    let submit_mode: String = row.try_get("submit_mode")?;
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    let updated_at: DateTime<Utc> = row.try_get("updated_at")?;
    Ok(RequestType {
        id: row.try_get("id")?,
        code: row.try_get("code")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        module: row.try_get("module")?,
        enabled: row.try_get("enabled")?,
        submit_mode: SubmitMode::from_db(&submit_mode),
        created_at: Timestamp::from(created_at),
        updated_at: Timestamp::from(updated_at),
    })
}

fn to_chain(row: &sqlx::postgres::PgRow) -> Result<Chain, AppError> {
    let read = || -> Result<Chain, sqlx::Error> {
        let steps: Value = row.try_get("steps")?;
        let created_at: DateTime<Utc> = row.try_get("created_at")?;
        let updated_at: DateTime<Utc> = row.try_get("updated_at")?;
        Ok(Chain {
            id: row.try_get("id")?,
            request_type_id: row.try_get("request_type_id")?,
            name: row.try_get("name")?,
            priority: row.try_get("priority")?,
            condition: row.try_get("condition")?,
            steps: serde_json::from_value(steps)
                .map_err(|error| sqlx::Error::Decode(Box::new(error)))?,
            active: row.try_get("active")?,
            version: row.try_get("version")?,
            created_at: Timestamp::from(created_at),
            updated_at: Timestamp::from(updated_at),
        })
    };
    read().map_err(query_failed("read chain"))
}
