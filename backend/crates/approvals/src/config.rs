//! Request types and approval chains (spec §3, §7; design delta D3, D4). OWNER / HR_ADMIN configure
//! (`approvals.type.manage`); everyone with `approvals.type.read` sees the types. Every change is
//! audited with before/after (spec §10). No delete: a type is disabled, a chain deactivated.
//! Editing a chain bumps its `version`; running requests keep their own snapshot.

use std::collections::BTreeSet;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::{DbError, TenantTx};
use kernel::{AppError, EmployeeRef, ErrorCode, PageInfo, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::Row;
use uuid::Uuid;

use crate::after_actions::AfterAction;
use crate::audience::Audience;
use crate::chain::{ChainCandidate, StepActor, StepSpec, validate_steps};
use crate::condition::{Condition, is_fact_key};
use crate::form::FormField;
use crate::{Approvals, TYPE_MANAGE, TYPE_READ, field_error, org, query_failed};

pub const TYPE_CREATE: Action = Action::new("approvals.type.create");
pub const TYPE_UPDATE: Action = Action::new("approvals.type.update");
pub const CHAIN_CREATE: Action = Action::new("approvals.chain.create");
pub const CHAIN_UPDATE: Action = Action::new("approvals.chain.update");
pub const CHAIN_REMOVE: Action = Action::new("approvals.chain.remove");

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

/// Groups the employee's picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RequestCategory {
    #[default]
    People,
    Time,
    Finance,
    Services,
    Other,
}

impl RequestCategory {
    pub(crate) fn db_value(self) -> &'static str {
        match self {
            RequestCategory::People => "PEOPLE",
            RequestCategory::Time => "TIME",
            RequestCategory::Finance => "FINANCE",
            RequestCategory::Services => "SERVICES",
            RequestCategory::Other => "OTHER",
        }
    }

    fn from_db(value: &str) -> Self {
        match value {
            "TIME" => RequestCategory::Time,
            "FINANCE" => RequestCategory::Finance,
            "SERVICES" => RequestCategory::Services,
            "OTHER" => RequestCategory::Other,
            _ => RequestCategory::People,
        }
    }
}

/// DRAFT (admins only) → PUBLISHED. A stopped type is `enabled = false`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TypeLifecycle {
    Draft,
    Published,
}

/// Starter templates (spec 10 §8.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RequestTemplate {
    GeneralHr,
    ExpenseClaim,
    ShiftChange,
    Training,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SubmitLimitKind {
    #[default]
    None,
    OneOpen,
    EveryNDays,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SubmitLimit {
    pub kind: SubmitLimitKind,
    /// EVERY_N_DAYS only, 1–365.
    #[serde(default)]
    pub days: Option<u16>,
}

impl SubmitLimit {
    fn normalized(self) -> Result<SubmitLimit, AppError> {
        match (self.kind, self.days) {
            (SubmitLimitKind::EveryNDays, Some(days)) if (1..=365).contains(&days) => Ok(self),
            (SubmitLimitKind::EveryNDays, _) => Err(AppError::validation(vec![field_error(
                "submit_limit.days",
                "OUT_OF_RANGE",
            )])),
            (kind, _) => Ok(SubmitLimit { kind, days: None }),
        }
    }
}

/// Who is told after the final decision (the requester always is). In-app notices carry the type
/// and the request only, never answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AfterApproval {
    /// Default true. The person a request is about is told of the approval when somebody else sent it;
    /// who sent his own is told as the requester.
    #[serde(default = "told")]
    pub notify_subject_on_approve: bool,
    /// The subject's direct manager.
    #[serde(default)]
    pub notify_manager_on_approve: bool,
    /// Up to 10 role codes; their members company-wide are told on approval.
    #[serde(default)]
    pub notify_role_codes: Vec<String>,
    /// Up to 20 specific people (memberships), told on approval.
    #[serde(default)]
    pub notify_membership_ids: Vec<Uuid>,
    /// Default true. The same for a refusal.
    #[serde(default = "told")]
    pub notify_subject_on_reject: bool,
}

/// The person a request is about is told unless the company says no.
fn told() -> bool {
    true
}

impl Default for AfterApproval {
    fn default() -> Self {
        Self {
            notify_subject_on_approve: told(),
            notify_manager_on_approve: false,
            notify_role_codes: Vec::new(),
            notify_membership_ids: Vec::new(),
            notify_subject_on_reject: told(),
        }
    }
}

/// A new request type. Without `code` (the designer): the server generates `c_` + 8 characters
/// and the type starts as a DRAFT with a fallback chain (HR admin); `template` or `copy_from_id`
/// fill it. With `code` (integrations): created PUBLISHED without a form, as before.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RequestTypeInput {
    /// `^[a-z][a-z0-9_.]{0,62}$`, unique in the company, never changes. Omit in the designer.
    /// The code of a built-in type is refused (400 `code` NOT_ALLOWED) unless `module` is its owning module.
    #[serde(default)]
    pub code: Option<String>,
    /// 1–200 characters, unique in the company.
    pub name_ar: String,
    /// 1–200 characters, unique in the company.
    pub name_en: String,
    /// Owning module of a built-in type (`leave`, `loans` …); omit for a company-defined type.
    #[serde(default)]
    pub module: Option<String>,
    /// Default true.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// Default BOTH.
    #[serde(default)]
    pub submit_mode: Option<SubmitMode>,
    /// Default PEOPLE (or the template's).
    #[serde(default)]
    pub category: Option<RequestCategory>,
    /// Shown above the form; up to 300 characters.
    #[serde(default)]
    pub description_ar: Option<String>,
    /// Shown above the form; up to 300 characters.
    #[serde(default)]
    pub description_en: Option<String>,
    /// Copy settings, chains and the latest form of this type (designer only).
    #[serde(default)]
    pub copy_from_id: Option<Uuid>,
    /// Start from a starter template (designer only).
    #[serde(default)]
    pub template: Option<RequestTemplate>,
}

/// The editable fields of a request type. The four first are required; the designer fields are
/// optional (omit to keep).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RequestTypeUpdate {
    pub name_ar: String,
    pub name_en: String,
    pub enabled: bool,
    pub submit_mode: SubmitMode,
    /// Omit to keep.
    #[serde(default)]
    pub category: Option<RequestCategory>,
    /// Omit to keep; empty clears it.
    #[serde(default)]
    pub description_ar: Option<String>,
    /// Omit to keep; empty clears it.
    #[serde(default)]
    pub description_en: Option<String>,
    /// Omit to keep.
    #[serde(default)]
    pub submit_limit: Option<SubmitLimit>,
    /// Omit to keep.
    #[serde(default)]
    pub requester_can_cancel: Option<bool>,
    /// 2–6 Latin capitals; omit to keep, empty clears it.
    #[serde(default)]
    pub reference_prefix: Option<String>,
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
    /// false = stopped: no new submissions; open requests continue.
    pub enabled: bool,
    pub submit_mode: SubmitMode,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub category: RequestCategory,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub description_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub description_en: Option<String>,
    pub lifecycle: TypeLifecycle,
    /// The form version employees fill; null = never published (or a type without a form).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub published_form_version: Option<i32>,
    /// An unpublished form draft exists (the designer's "unpublished changes" bar). Always false for a built-in type.
    pub has_draft_form: bool,
    /// false for a built-in type, by its module or its code: it takes no form fields.
    pub takes_fields: bool,
    pub audience: Audience,
    pub submit_limit: SubmitLimit,
    pub requester_can_cancel: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reference_prefix: Option<String>,
    pub after_approval: AfterApproval,
    /// Fields of the published form (0 without one, and for a built-in type).
    pub fields_count: i32,
    /// Active chains.
    pub chains_count: i32,
    /// No blocking publish-check error (spec 10 §1: the ⚠ of the list when false). A published type
    /// without pending changes is publishable when its current state passes the checks.
    pub publishable: bool,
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
    /// Up to 10, done in this order once a request on this path is approved. Left out or null: none on a new path, and a
    /// changed path keeps those it has.
    #[serde(default)]
    pub after_actions: Option<Vec<AfterAction>>,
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
    /// What is done once a request on this path is approved (T-0236). A path of a pay group has none.
    pub after_actions: Vec<AfterAction>,
    /// Everybody the steps (`membership_id`, `reassign_to_membership_id`) and the actions name, each person once (T-0236).
    pub people: Vec<ChainPerson>,
    pub active: bool,
    /// +1 on every change.
    pub version: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A person the steps or actions of a path name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ChainPerson {
    pub membership_id: Uuid,
    /// False: he is no active user of the company any more, so he can take no step and is told nothing.
    pub active: bool,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub person: Option<EmployeeRef>,
}

/// The chains of one request type (bounded: always one page), highest priority first.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ChainPage {
    pub items: Vec<Chain>,
    pub page: PageInfo,
}

/// The type's columns plus the designer counters; the subqueries name the table, so the same list
/// works in a SELECT and in a RETURNING.
macro_rules! type_columns {
    () => {
        "id, code, name_ar, name_en, module, enabled, submit_mode, created_at, updated_at, category, \
         description_ar, description_en, lifecycle, published_form_version, audience, submit_limit, \
         requester_can_cancel, reference_prefix, after_approval, \
         EXISTS (SELECT 1 FROM approval_form_versions fv WHERE fv.tenant_id = approval_request_types.tenant_id \
           AND fv.request_type_id = approval_request_types.id AND fv.published_at IS NULL) AS has_draft_form, \
         COALESCE((SELECT jsonb_array_length(fv.fields) FROM approval_form_versions fv \
           WHERE fv.tenant_id = approval_request_types.tenant_id AND fv.request_type_id = approval_request_types.id \
             AND fv.version = approval_request_types.published_form_version), 0) AS fields_count, \
         (SELECT count(*)::int FROM approval_chains ch WHERE ch.tenant_id = approval_request_types.tenant_id \
           AND ch.request_type_id = approval_request_types.id AND ch.active) AS chains_count"
    };
}
pub(crate) use type_columns;

macro_rules! chain_columns {
    () => {
        "id, request_type_id, name, priority, condition, steps, after_actions, active, version, created_at, updated_at"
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
    let mut items = rows
        .iter()
        .map(to_type)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read request type"))?;
    crate::designer::fill_publishable(engine, &mut tx, &mut items).await?;
    tx.commit().await?;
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
    let designer = input.code.is_none();
    let mut problems = names_problems(&input.name_ar, &input.name_en);
    if input
        .code
        .as_deref()
        .is_some_and(|code| !crate::chain::is_role_code(code))
    {
        problems.push(field_error("code", "INVALID_VALUE"));
    }
    if input
        .module
        .as_deref()
        .is_some_and(|module| !is_fact_key(module))
    {
        problems.push(field_error("module", "INVALID_VALUE"));
    }
    // The code of a built-in kind belongs to its module (s876-3).
    if input
        .code
        .as_deref()
        .is_some_and(|code| crate::kinds::is_taken_builtin_code(code, input.module.as_deref()))
    {
        problems.push(field_error("code", "NOT_ALLOWED"));
    }
    if !designer && input.template.is_some() {
        problems.push(field_error("template", "NOT_ALLOWED"));
    }
    if !designer && input.copy_from_id.is_some() {
        problems.push(field_error("copy_from_id", "NOT_ALLOWED"));
    }
    if input.template.is_some() && input.copy_from_id.is_some() {
        problems.push(field_error("template", "NOT_ALLOWED"));
    }
    let description_ar = description(
        input.description_ar.as_deref(),
        "description_ar",
        &mut problems,
    );
    let description_en = description(
        input.description_en.as_deref(),
        "description_en",
        &mut problems,
    );
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    if let Some(code) = input.code.as_deref() {
        let enabled = input.enabled.unwrap_or(true);
        crate::kinds::check_ready(code, input.module.as_deref(), enabled)?;
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    if designer {
        // Names are unique per company in the designer (spec 10 §2), case-insensitively.
        let clash: Option<(bool, bool)> = sqlx::query_as(
            "SELECT bool_or(lower(name_ar) = lower($2)), bool_or(lower(name_en) = lower($3)) \
             FROM approval_request_types WHERE tenant_id = $1 \
             HAVING bool_or(lower(name_ar) = lower($2) OR lower(name_en) = lower($3))",
        )
        .bind(tenant)
        .bind(input.name_ar.trim())
        .bind(input.name_en.trim())
        .fetch_optional(&mut *tx)
        .await
        .map_err(query_failed("check request type names"))?;
        if let Some((ar, en)) = clash {
            let mut details = Vec::new();
            if ar {
                details.push(field_error("name_ar", "DUPLICATE"));
            }
            if en {
                details.push(field_error("name_en", "DUPLICATE"));
            }
            return Err(AppError {
                code: ErrorCode::Conflict,
                message: "A request type with this name already exists.".to_owned(),
                details,
            });
        }
    }
    // What the new type starts from: a template, a copy of another type, or nothing.
    let source = match (input.template, input.copy_from_id) {
        (Some(template), _) => Some(crate::templates::starter(template)),
        (None, Some(id)) => Some(copy_source(&mut tx, id).await?),
        (None, None) => None,
    };
    let code = match &input.code {
        Some(code) => code.clone(),
        None => generated_code(&mut tx).await?,
    };
    let category = input
        .category
        .or(source.as_ref().map(|source| source.category))
        .unwrap_or_default();
    let fallback_description = |pick: fn(&Source) -> Option<String>| source.as_ref().and_then(pick);
    let description_ar =
        description_ar.or_else(|| fallback_description(|s| s.description_ar.clone()));
    let description_en =
        description_en.or_else(|| fallback_description(|s| s.description_en.clone()));
    let settings = source.as_ref().map(|source| &source.settings);
    let row = sqlx::query(concat!(
        "INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en, module, enabled, submit_mode, \
           category, description_ar, description_en, lifecycle, audience, submit_limit, requester_can_cancel, \
           reference_prefix, after_approval) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16) RETURNING ",
        type_columns!()
    ))
    .bind(tenant)
    .bind(&code)
    .bind(input.name_ar.trim())
    .bind(input.name_en.trim())
    .bind(&input.module)
    .bind(input.enabled.unwrap_or(true))
    .bind(
        input
            .submit_mode
            .or(settings.map(|s| s.submit_mode))
            .unwrap_or(SubmitMode::Both)
            .db_value(),
    )
    .bind(category.db_value())
    .bind(description_ar)
    .bind(description_en)
    .bind(if designer { "DRAFT" } else { "PUBLISHED" })
    .bind(settings.and_then(|s| audience_json(&s.audience)))
    .bind(json_of(&settings.map(|s| s.submit_limit).unwrap_or_default())?)
    .bind(settings.is_none_or(|s| s.requester_can_cancel))
    .bind(settings.and_then(|s| s.reference_prefix.clone()))
    .bind(
        settings
            .map(|s| json_of(&s.after_approval))
            .transpose()?,
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_conflict("code", "A request type with this code already exists."))?;
    let mut created = to_type(&row).map_err(query_failed("read request type"))?;
    if designer {
        let (fields, chains) = source
            .map(|source| (source.fields, source.chains))
            .unwrap_or_default();
        let asks_amount = crate::form::asks_amount(&fields);
        if !fields.is_empty() {
            let book = crate::form::KeyBook::from_versions([fields.as_slice()]);
            let fields = crate::form::normalize_fields(&fields, &book)?;
            crate::designer::insert_draft(
                &mut tx,
                created.id,
                1,
                &fields,
                caller.principal.membership_id,
            )
            .await?;
        }
        // A copied path keeps nothing that silence or the system may not decide (T-0160, T-0236).
        for chain in &chains {
            let module = created.module.as_deref();
            let problems =
                crate::money::problems_of(&created.code, module, asks_amount, &chain.steps);
            if !problems.is_empty() {
                return Err(AppError::validation(problems));
            }
        }
        insert_chains_with_fallback(&mut tx, created.id, &chains).await?;
        created = find_type(&mut tx, created.id)
            .await?
            .ok_or_else(AppError::internal)?;
    }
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
    crate::designer::fill_publishable(engine, &mut tx, std::slice::from_mut(&mut created)).await?;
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
    let mut problems = names_problems(&input.name_ar, &input.name_en);
    let description_ar = input
        .description_ar
        .as_deref()
        .map(|text| description(Some(text), "description_ar", &mut problems));
    let description_en = input
        .description_en
        .as_deref()
        .map(|text| description(Some(text), "description_en", &mut problems));
    let prefix = input
        .reference_prefix
        .as_deref()
        .map(str::trim)
        .map(|prefix| {
            let valid = prefix.is_empty()
                || ((2..=6).contains(&prefix.len())
                    && prefix.bytes().all(|b| b.is_ascii_uppercase()));
            if !valid {
                problems.push(field_error("reference_prefix", "INVALID_VALUE"));
            }
            (!prefix.is_empty()).then(|| prefix.to_owned())
        });
    let submit_limit = match input.submit_limit {
        Some(limit) => match limit.normalized() {
            Ok(limit) => Some(limit),
            Err(error) => {
                problems.extend(error.details);
                None
            }
        },
        None => None,
    };
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let before = find_type(&mut tx, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    crate::kinds::check_ready(&before.code, before.module.as_deref(), input.enabled)?;
    let row = sqlx::query(concat!(
        "UPDATE approval_request_types SET name_ar = $3, name_en = $4, enabled = $5, submit_mode = $6, \
           category = COALESCE($7, category), \
           description_ar = CASE WHEN $8 THEN $9 ELSE description_ar END, \
           description_en = CASE WHEN $10 THEN $11 ELSE description_en END, \
           submit_limit = COALESCE($12, submit_limit), \
           requester_can_cancel = COALESCE($13, requester_can_cancel), \
           reference_prefix = CASE WHEN $14 THEN $15 ELSE reference_prefix END \
         WHERE tenant_id = $1 AND id = $2 RETURNING ",
        type_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.name_ar.trim())
    .bind(input.name_en.trim())
    .bind(input.enabled)
    .bind(input.submit_mode.db_value())
    .bind(input.category.map(RequestCategory::db_value))
    .bind(description_ar.is_some())
    .bind(description_ar.flatten())
    .bind(description_en.is_some())
    .bind(description_en.flatten())
    .bind(submit_limit.map(|limit| json_of(&limit)).transpose()?)
    .bind(input.requester_can_cancel)
    .bind(prefix.is_some())
    .bind(prefix.flatten())
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("update request type"))?;
    let mut after = to_type(&row).map_err(query_failed("read request type"))?;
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
    crate::designer::fill_publishable(engine, &mut tx, std::slice::from_mut(&mut after)).await?;
    tx.commit().await?;
    Ok(after)
}

pub const TYPE_DELETE: Action = Action::new("approvals.type.delete");

/// Who may submit (applies at once, also to a published type). Needs `approvals.type.manage`.
/// Audited.
pub async fn set_audience(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    audience: &Audience,
) -> Result<RequestType, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    audience.validate()?;
    let mut problems = Vec::new();
    for (i, code) in audience.role_codes.iter().enumerate() {
        if !role_exists(&mut tx, code).await? {
            problems.push(field_error(format!("role_codes[{i}]"), "NOT_FOUND"));
        }
    }
    // Locked until the commit: a group cannot be deleted while it is being put to use (T-0172).
    let groups = engine.org.lock_groups(&mut tx, &audience.group_ids).await?;
    for (i, group) in audience.group_ids.iter().enumerate() {
        if !groups.contains(group) {
            problems.push(field_error(format!("group_ids[{i}]"), "NOT_FOUND"));
        }
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    engine
        .org
        .require_group_reader(&mut tx, caller, &audience.group_ids)
        .await?;
    let value = audience_json(audience);
    let mut after = update_settings(&mut tx, caller, meta, id, "audience", value).await?;
    crate::designer::fill_publishable(engine, &mut tx, std::slice::from_mut(&mut after)).await?;
    tx.commit().await?;
    Ok(after)
}

/// Notify targets after the final decision. Needs `approvals.type.manage`. Audited.
pub async fn set_after_approval(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &AfterApproval,
) -> Result<RequestType, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    let mut problems = Vec::new();
    if input.notify_role_codes.len() > 10 {
        problems.push(field_error("notify_role_codes", "TOO_MANY"));
    }
    if input.notify_membership_ids.len() > 20 {
        problems.push(field_error("notify_membership_ids", "TOO_MANY"));
    }
    if problems.is_empty() {
        for (i, code) in input.notify_role_codes.iter().enumerate() {
            if !crate::chain::is_role_code(code) || !role_exists(&mut tx, code).await? {
                problems.push(field_error(format!("notify_role_codes[{i}]"), "NOT_FOUND"));
            }
        }
        for (i, membership) in input.notify_membership_ids.iter().enumerate() {
            if !org::is_active_member(&mut tx, *membership).await? {
                problems.push(field_error(
                    format!("notify_membership_ids[{i}]"),
                    "NOT_FOUND",
                ));
            }
        }
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let value = Some(json_of(input)?);
    let mut after = update_settings(&mut tx, caller, meta, id, "after_approval", value).await?;
    crate::designer::fill_publishable(engine, &mut tx, std::slice::from_mut(&mut after)).await?;
    tx.commit().await?;
    Ok(after)
}

/// Deletes a company-defined type that was never published, with its draft form and chains.
/// Needs `approvals.type.manage`. Audited. 409 for a published or built-in type (or one a
/// delegation names).
pub async fn delete_type(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<(), AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    let before = find_type(&mut tx, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if before.lifecycle != TypeLifecycle::Draft
        || before.published_form_version.is_some()
        || before.module.is_some()
    {
        return Err(crate::conflict(
            "Only a company-defined type that was never published can be deleted.",
        ));
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let delete_failed = |error: sqlx::Error| {
        let error = DbError::from(error);
        if error.sqlstate().as_deref() == Some("23503") {
            return crate::conflict("This type is still referenced (e.g. by a delegation).");
        }
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            "delete draft request type failed"
        );
        AppError::from(error)
    };
    sqlx::query("DELETE FROM approval_chains WHERE tenant_id = $1 AND request_type_id = $2")
        .bind(tenant)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(delete_failed)?;
    sqlx::query("DELETE FROM approval_form_versions WHERE tenant_id = $1 AND request_type_id = $2")
        .bind(tenant)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(delete_failed)?;
    sqlx::query("DELETE FROM approval_request_types WHERE tenant_id = $1 AND id = $2")
        .bind(tenant)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(delete_failed)?;
    record(
        &mut tx,
        caller,
        meta,
        TYPE_DELETE,
        "approval_request_type",
        id,
        Some(type_snapshot(&before)),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The new-type settings a template or a copied type brings.
#[derive(Debug, Clone)]
pub(crate) struct Settings {
    pub submit_mode: SubmitMode,
    pub audience: Audience,
    pub submit_limit: SubmitLimit,
    pub requester_can_cancel: bool,
    pub reference_prefix: Option<String>,
    pub after_approval: AfterApproval,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            submit_mode: SubmitMode::Both,
            audience: Audience::default(),
            submit_limit: SubmitLimit::default(),
            requester_can_cancel: true,
            reference_prefix: None,
            after_approval: AfterApproval::default(),
        }
    }
}

/// What a new designer type starts from (a template or a copy).
#[derive(Debug, Clone)]
pub(crate) struct Source {
    pub category: RequestCategory,
    pub description_ar: Option<String>,
    pub description_en: Option<String>,
    pub settings: Settings,
    pub fields: Vec<FormField>,
    pub chains: Vec<ChainInput>,
}

/// Another type of the company as a starting point: settings, its latest form (draft or published,
/// keys kept so the copied conditions still point at them) and its active chains.
async fn copy_source(tx: &mut TenantTx, id: Uuid) -> Result<Source, AppError> {
    let from = find_type(tx, id)
        .await?
        .ok_or_else(|| AppError::validation(vec![field_error("copy_from_id", "NOT_FOUND")]))?;
    let fields = crate::designer::latest_fields(tx, id).await?;
    let chains = chains_of(tx, id)
        .await?
        .into_iter()
        .filter(|chain| chain.active)
        .map(|chain| ChainInput {
            name: chain.name,
            priority: chain.priority,
            condition: chain.condition,
            steps: chain.steps,
            active: true,
            after_actions: Some(chain.after_actions),
        })
        .collect();
    Ok(Source {
        category: from.category,
        description_ar: from.description_ar,
        description_en: from.description_en,
        settings: Settings {
            submit_mode: from.submit_mode,
            audience: from.audience,
            submit_limit: from.submit_limit,
            requester_can_cancel: from.requester_can_cancel,
            reference_prefix: from.reference_prefix,
            after_approval: from.after_approval,
        },
        fields,
        chains,
    })
}

/// `c_` + 8 random lowercase hex characters, unused in the company (D2).
async fn generated_code(tx: &mut TenantTx) -> Result<String, AppError> {
    for _ in 0..5 {
        let random = Uuid::now_v7().simple().to_string();
        let code = format!("c_{}", &random[random.len() - 8..]);
        if find_type_by_code(tx, &code).await?.is_none() {
            return Ok(code);
        }
    }
    Err(AppError::internal())
}

/// The chains of a new designer type, plus the non-removable fallback (no condition → HR admin)
/// when none of them is one (spec 10 §3.4).
async fn insert_chains_with_fallback(
    tx: &mut TenantTx,
    request_type_id: Uuid,
    chains: &[ChainInput],
) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let mut all: Vec<ChainInput> = chains.to_vec();
    if !all
        .iter()
        .any(|chain| chain.active && chain.condition.is_none())
    {
        let priority = (0..=10_000)
            .find(|p| !all.iter().any(|chain| chain.active && chain.priority == *p))
            .unwrap_or(0);
        all.push(fallback_chain(priority));
    }
    for chain in &all {
        validate_steps(&chain.steps)?;
        sqlx::query(
            "INSERT INTO approval_chains (tenant_id, request_type_id, name, priority, condition, steps, active, after_actions) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(tenant)
        .bind(request_type_id)
        .bind(&chain.name)
        .bind(chain.priority)
        .bind(&chain.condition)
        .bind(steps_json(&chain.steps)?)
        .bind(chain.active)
        .bind(actions_json(chain.after_actions.as_deref().unwrap_or_default())?)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("insert designer chain"))?;
    }
    Ok(())
}

/// "If no path matches: the request goes to the HR admin".
pub(crate) fn fallback_chain(priority: i32) -> ChainInput {
    ChainInput {
        name: "Fallback".to_owned(),
        priority,
        condition: None,
        steps: vec![StepSpec {
            actor: StepActor::Role,
            membership_id: None,
            role_code: Some(crate::engine::HR_ADMIN.to_owned()),
            manager_level: None,
            sla_days: 0,
            on_timeout: crate::chain::OnTimeout::Escalate,
            if_no_actor: None,
            reassign_to_membership_id: None,
        }],
        active: true,
        after_actions: None,
    }
}

/// A trimmed description: empty → None; over 300 characters or with control characters → error.
fn description(
    value: Option<&str>,
    field: &'static str,
    problems: &mut Vec<kernel::FieldError>,
) -> Option<String> {
    let value = value.map(str::trim).filter(|value| !value.is_empty())?;
    if value.chars().count() > 300 || value.chars().any(|c| c.is_control() && c != '\n') {
        problems.push(field_error(field, "INVALID_VALUE"));
        return None;
    }
    Some(value.to_owned())
}

/// The stored audience: NULL when it admits every active employee (the old meaning).
/// A request type whose audience names an employee group (T-0172: "where is this group used").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeUsingGroup {
    pub id: Uuid,
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
}

/// The request types with a path (active or not) whose condition names `group_id` in an
/// `employee.group_ids` leaf, by code (T-0236 slice 6: such a group is in use and is not deleted).
/// No permission check: the caller (the people module's list of uses) has checked its own.
pub async fn types_with_path_on_group(
    tx: &mut TenantTx,
    group_id: Uuid,
) -> Result<Vec<TypeUsingGroup>, AppError> {
    let rows: Vec<(Uuid, String, String, String, Value)> = sqlx::query_as(
        "SELECT t.id, t.code, t.name_ar, t.name_en, c.condition FROM approval_chains c \
         JOIN approval_request_types t ON t.tenant_id = c.tenant_id AND t.id = c.request_type_id \
         WHERE c.tenant_id = $1 AND c.removed_at IS NULL AND c.condition IS NOT NULL AND strpos(c.condition::text, $2) > 0 \
         ORDER BY t.code, t.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group_id.to_string())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list paths using a group"))?;
    let mut types: Vec<TypeUsingGroup> = Vec::new();
    for (id, code, name_ar, name_en, condition) in rows {
        // The id may stand in the text for another reason (a unit, an employee): only a group leaf counts.
        let names = Condition::parse(&condition)
            .is_ok_and(|parsed| crate::fact_catalog::groups_named(&parsed).contains(&group_id));
        if names && types.iter().all(|one| one.id != id) {
            types.push(TypeUsingGroup {
                id,
                code,
                name_ar,
                name_en,
            });
        }
    }
    Ok(types)
}

/// The request types (any lifecycle) whose audience names `group_id`, by code. No permission
/// check: the caller (the people module's list of uses) has checked its own.
pub async fn types_using_group(
    tx: &mut TenantTx,
    group_id: Uuid,
) -> Result<Vec<TypeUsingGroup>, AppError> {
    let rows: Vec<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT id, code, name_ar, name_en FROM approval_request_types \
         WHERE tenant_id = $1 AND audience -> 'group_ids' @> jsonb_build_array($2::text) \
         ORDER BY code, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group_id.to_string())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list request types using a group"))?;
    Ok(rows
        .into_iter()
        .map(|(id, code, name_ar, name_en)| TypeUsingGroup {
            id,
            code,
            name_ar,
            name_en,
        })
        .collect())
}

fn audience_json(audience: &Audience) -> Option<Value> {
    if audience.is_everyone() {
        None
    } else {
        serde_json::to_value(audience).ok()
    }
}

fn json_of<T: Serialize>(value: &T) -> Result<Value, AppError> {
    serde_json::to_value(value).map_err(|_| AppError::internal())
}

/// One jsonb settings column of a type, audited with before / after (ids and codes only).
async fn update_settings(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    column: &'static str,
    value: Option<Value>,
) -> Result<RequestType, AppError> {
    let before = find_type(tx, id).await?.ok_or_else(AppError::not_found)?;
    const SET_AUDIENCE: &str = concat!(
        "UPDATE approval_request_types SET audience = $3 WHERE tenant_id = $1 AND id = $2 RETURNING ",
        type_columns!()
    );
    const SET_AFTER_APPROVAL: &str = concat!(
        "UPDATE approval_request_types SET after_approval = $3 WHERE tenant_id = $1 AND id = $2 RETURNING ",
        type_columns!()
    );
    let query = if column == "audience" {
        sqlx::query(SET_AUDIENCE)
    } else {
        sqlx::query(SET_AFTER_APPROVAL)
    };
    let row = query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(value)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("update request type settings"))?;
    let after = to_type(&row).map_err(query_failed("read request type"))?;
    record(
        tx,
        caller,
        meta,
        TYPE_UPDATE,
        "approval_request_type",
        id,
        Some(type_snapshot(&before)),
        Some(type_snapshot(&after)),
    )
    .await?;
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
    // Every built-in type is classified money / not money in `crate::money` (T-0160).
    if !crate::money::is_classified_builtin(builtin.code) {
        tracing::error!(
            code = builtin.code,
            "built-in request type missing from approvals::money (money or not?)"
        );
        return Err(AppError::internal());
    }
    validate_steps(&builtin.default_steps)?;
    let path = &builtin.default_steps;
    crate::money::check_steps(builtin.code, Some(builtin.module), path)?;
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

/// Whether a request type takes requests today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeSwitch {
    pub id: Uuid,
    /// Switched on and published.
    pub enabled: bool,
    /// Active chains of the type.
    pub active_chains: i32,
    /// The type is not the built-in kind of this code: the company made its own with the code before
    /// that was refused (s876-3). The module takes no request of it.
    pub code_taken: bool,
}

impl TypeSwitch {
    /// Switched on AND given a chain, and the kind's own type: a request of it can be sent.
    pub fn takes_requests(&self) -> bool {
        self.enabled && self.active_chains > 0 && !self.code_taken
    }
}

/// Creates a built-in type that the company switches on itself (T-0257): the row is written switched
/// OFF and WITHOUT any chain, for oneself only, the first time its module needs it. Nobody is named as
/// an approver: the type takes requests once the company enables it and gives it a chain in its
/// approvals settings (`approvals.type.manage`). Idempotent and safe under concurrency (the unique
/// code decides); an existing type is never touched. `default_steps` must be empty.
pub async fn ensure_optional_builtin_type(
    tx: &mut TenantTx,
    builtin: &BuiltinType,
) -> Result<(), AppError> {
    if !crate::money::is_classified_builtin(builtin.code) || !builtin.default_steps.is_empty() {
        tracing::error!(
            code = builtin.code,
            "optional built-in request type without a descriptor, or with default steps"
        );
        return Err(AppError::internal());
    }
    sqlx::query(
        "INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en, module, enabled, submit_mode) \
         VALUES ($1, $2, $3, $4, $5, false, 'SELF') ON CONFLICT (tenant_id, code) DO NOTHING",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(builtin.code)
    .bind(builtin.name_ar)
    .bind(builtin.name_en)
    .bind(builtin.module)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("insert optional built-in request type"))?;
    Ok(())
}

/// The switch of the type `code`; `None` = the company has no such type. No permission check (the
/// owning module asks before it offers or takes a request).
pub async fn switch_of(tx: &mut TenantTx, code: &str) -> Result<Option<TypeSwitch>, AppError> {
    Ok(find_type_by_code(tx, code)
        .await?
        .map(|request_type| TypeSwitch {
            id: request_type.id,
            enabled: request_type.enabled && request_type.lifecycle == TypeLifecycle::Published,
            active_chains: request_type.chains_count,
            code_taken: crate::kinds::is_taken_builtin_code(code, request_type.module.as_deref()),
        }))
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
    let mut items = chains_of(&mut tx, request_type_id).await?;
    fill_people(engine, &mut tx, &mut items).await?;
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
    let request_type = find_type(&mut tx, request_type_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    validate_chain(engine, &mut tx, caller, &request_type, input, None).await?;
    let mut chain = insert_chain(&mut tx, request_type_id, input).await?;
    fill_people(engine, &mut tx, std::slice::from_mut(&mut chain)).await?;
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

/// Writes a checked chain.
async fn insert_chain(
    tx: &mut TenantTx,
    request_type_id: Uuid,
    input: &ChainInput,
) -> Result<Chain, AppError> {
    let row = sqlx::query(concat!("INSERT INTO approval_chains (tenant_id, request_type_id, name, priority, condition, steps, active, \
         after_actions) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING ", chain_columns!()))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_type_id)
    .bind(input.name.trim())
    .bind(input.priority)
    .bind(&input.condition)
    .bind(steps_json(&input.steps)?)
    .bind(input.active)
    .bind(actions_json(input.after_actions.as_deref().unwrap_or_default())?)
    .fetch_one(&mut **tx)
    .await
    .map_err(unique_conflict("priority", "Another active chain of this type has the same priority."))?;
    to_chain(&row)
}

/// Full replace; bumps `version`. Needs `approvals.type.manage`. `expected_version` = the version the
/// person saw (a reorder sends it for every chain it moves, q569-1): another one now → 409
/// `expected_version` STALE_VERSION and nothing changes. `None` = not checked (callers before
/// q569-1). Audited.
pub async fn update_chain(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    chain_id: Uuid,
    expected_version: Option<i32>,
    input: &ChainInput,
) -> Result<Chain, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    let before = lock_chain(&mut tx, chain_id, expected_version).await?;
    let request_type = find_type(&mut tx, before.request_type_id)
        .await?
        .ok_or_else(AppError::internal)?;
    validate_chain(
        engine,
        &mut tx,
        caller,
        &request_type,
        input,
        before.condition.as_ref(),
    )
    .await?;
    let row = sqlx::query(concat!("UPDATE approval_chains SET name = $3, priority = $4, condition = $5, steps = $6, active = $7, \
         after_actions = COALESCE($8, after_actions), version = version + 1 WHERE tenant_id = $1 AND id = $2 RETURNING ", chain_columns!()))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(chain_id)
    .bind(input.name.trim())
    .bind(input.priority)
    .bind(&input.condition)
    .bind(steps_json(&input.steps)?)
    .bind(input.active)
    .bind(input.after_actions.as_deref().map(actions_json).transpose()?)
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_conflict("priority", "Another active chain of this type has the same priority."))?;
    let mut after = to_chain(&row)?;
    fill_people(engine, &mut tx, std::slice::from_mut(&mut after)).await?;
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

/// The listed chain `chain_id`, locked until the commit. 404 for an unknown or removed one and for the chain of a record;
/// 409 `expected_version` STALE_VERSION when another version was read.
async fn lock_chain(
    tx: &mut TenantTx,
    chain_id: Uuid,
    expected_version: Option<i32>,
) -> Result<Chain, AppError> {
    let chain = sqlx::query(concat!(
        "SELECT ",
        chain_columns!(),
        " FROM approval_chains WHERE tenant_id = $1 AND id = $2 AND bound_to IS NULL AND removed_at IS NULL FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(chain_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find chain"))?
    .as_ref()
    .map(to_chain)
    .transpose()?
    .ok_or_else(AppError::not_found)?;
    if expected_version.is_some_and(|expected| expected != chain.version) {
        return Err(chain_conflict(
            "This path was changed since you read it. Read it again.",
            "expected_version",
            "STALE_VERSION",
        ));
    }
    Ok(chain)
}

fn chain_conflict(message: &str, field: &str, code: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: message.to_owned(),
        details: vec![field_error(field, code)],
    }
}

/// The name of a copied chain.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ChainCopyInput {
    /// 1–200 characters.
    pub name: String,
}

/// A new chain of the same type with the conditions, steps, actions and priority of `chain_id` and what modules hang on it
/// ([`crate::ChainPart`]). It is off until somebody switches it on. Checked like a new chain ([`create_chain`]): a stored
/// step that is refused today is named (400). Needs `approvals.type.manage`. Audited.
pub async fn copy_chain(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    chain_id: Uuid,
    input: &ChainCopyInput,
) -> Result<Chain, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    let from = lock_chain(&mut tx, chain_id, None).await?;
    let request_type = find_type(&mut tx, from.request_type_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let copy = ChainInput {
        name: input.name.clone(),
        priority: from.priority,
        condition: from.condition,
        steps: from.steps,
        active: false,
        after_actions: Some(from.after_actions),
    };
    validate_chain(engine, &mut tx, caller, &request_type, &copy, None).await?;
    let mut chain = insert_chain(&mut tx, request_type.id, &copy).await?;
    for part in &engine.chain_parts {
        part.copied(&mut tx, chain_id, chain.id, caller.principal.membership_id)
            .await?;
    }
    fill_people(engine, &mut tx, std::slice::from_mut(&mut chain)).await?;
    let mut after = chain_snapshot(&chain);
    after["copied_from"] = chain_id.to_string().into();
    record(
        &mut tx,
        caller,
        meta,
        CHAIN_CREATE,
        "approval_chain",
        chain.id,
        None,
        Some(after),
    )
    .await?;
    tx.commit().await?;
    Ok(chain)
}

/// Takes a chain off the list of its type for good. Requests that wait on it go on with their own steps. 409 `chain`
/// LAST_FALLBACK for the last active chain without conditions: a request that fits no other would have no path. Needs
/// `approvals.type.manage`. `expected_version`: see [`update_chain`]. Audited.
pub async fn remove_chain(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    chain_id: Uuid,
    expected_version: Option<i32>,
) -> Result<(), AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    // One removal at a time in a type: two people who each remove one of the last two fallbacks would leave none.
    sqlx::query(
        "SELECT t.id FROM approval_request_types t WHERE t.tenant_id = $1 AND t.id = \
           (SELECT c.request_type_id FROM approval_chains c WHERE c.tenant_id = $1 AND c.id = $2) FOR NO KEY UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(chain_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("lock the type of a chain"))?;
    let before = lock_chain(&mut tx, chain_id, expected_version).await?;
    if before.active && before.condition.is_none() {
        let another = chains_of(&mut tx, before.request_type_id)
            .await?
            .iter()
            .any(|chain| chain.id != chain_id && chain.active && chain.condition.is_none());
        if !another {
            return Err(chain_conflict(
                "This is the last active path without conditions. Requests that fit no other path need it.",
                "chain",
                "LAST_FALLBACK",
            ));
        }
    }
    sqlx::query(
        "UPDATE approval_chains SET removed_at = now(), active = false, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(chain_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("remove chain"))?;
    record(
        &mut tx,
        caller,
        meta,
        CHAIN_REMOVE,
        "approval_chain",
        chain_id,
        Some(chain_snapshot(&before)),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The chain that belongs to the record `bound_to` ([`save_bound_chain`]); `None` = it has none. No permission check
/// (the owning module asks).
pub async fn bound_chain(
    tx: &mut TenantTx,
    type_code: &str,
    bound_to: Uuid,
) -> Result<Option<Chain>, AppError> {
    sqlx::query(concat!(
        "SELECT ",
        chain_columns!(),
        " FROM approval_chains WHERE tenant_id = $1 AND bound_to = $3 AND request_type_id = \
           (SELECT t.id FROM approval_request_types t WHERE t.tenant_id = $1 AND t.code = $2)"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(type_code)
    .bind(bound_to)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the chain of a record"))?
    .as_ref()
    .map(to_chain)
    .transpose()
}

/// Writes the steps of the chain that belongs to one record of the owning module (T-0250 S3: a pay group), in the
/// module's transaction: made the first time, then changed with `version + 1`. Such a chain is chosen only when the
/// module names it at the submit ([`crate::requests::submit_in_bound`]): it is never active in the paths of its type,
/// which do not list it. The rules are those of every chain ([`create_chain`]): needs `approvals.type.manage`, the same
/// checks of the steps (400, `steps[i]…`), audited. The module holds a lock on its record.
#[allow(clippy::too_many_arguments)]
pub async fn save_bound_chain(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    type_code: &str,
    bound_to: Uuid,
    name: &str,
    steps: Vec<StepSpec>,
) -> Result<Chain, AppError> {
    caller.require(tx, TYPE_MANAGE).await?;
    let request_type = find_type_by_code(tx, type_code)
        .await?
        .ok_or_else(AppError::internal)?;
    let input = ChainInput {
        name: name.to_owned(),
        priority: 0,
        condition: None,
        steps,
        active: false,
        after_actions: None,
    };
    validate_chain(engine, tx, caller, &request_type, &input, None).await?;
    let before = bound_chain(tx, type_code, bound_to).await?;
    let row = match &before {
        None => {
            sqlx::query(concat!(
                "INSERT INTO approval_chains (tenant_id, request_type_id, name, priority, steps, active, bound_to) \
                 VALUES ($1, $2, $3, 0, $4, false, $5) RETURNING ",
                chain_columns!()
            ))
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(request_type.id)
            .bind(input.name.trim())
            .bind(steps_json(&input.steps)?)
            .bind(bound_to)
            .fetch_one(&mut **tx)
            .await
        }
        Some(chain) => {
            sqlx::query(concat!(
                "UPDATE approval_chains SET name = $3, steps = $4, version = version + 1 \
                 WHERE tenant_id = $1 AND id = $2 RETURNING ",
                chain_columns!()
            ))
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(chain.id)
            .bind(input.name.trim())
            .bind(steps_json(&input.steps)?)
            .fetch_one(&mut **tx)
            .await
        }
    }
    .map_err(query_failed("save the chain of a record"))?;
    let after = to_chain(&row)?;
    record(
        tx,
        caller,
        meta,
        if before.is_some() {
            CHAIN_UPDATE
        } else {
            CHAIN_CREATE
        },
        "approval_chain",
        after.id,
        before.as_ref().map(chain_snapshot),
        Some(chain_snapshot(&after)),
    )
    .await?;
    Ok(after)
}

/// The chains of a type, highest priority first; a removed one and one that belongs to a record ([`bound_chain`])
/// are not among them.
pub(crate) async fn chains_of(
    tx: &mut TenantTx,
    request_type_id: Uuid,
) -> Result<Vec<Chain>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        chain_columns!(),
        " FROM approval_chains WHERE tenant_id = $1 AND request_type_id = $2 AND bound_to IS NULL AND removed_at IS NULL \
         ORDER BY active DESC, priority DESC, created_at"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_type_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list chains"))?;
    rows.iter().map(to_chain).collect()
}

/// Who the steps and actions of these paths name, and whether each of them is still a user.
async fn fill_people(
    engine: &Approvals,
    tx: &mut TenantTx,
    chains: &mut [Chain],
) -> Result<(), AppError> {
    let named_by = |chain: &Chain| -> BTreeSet<Uuid> {
        chain
            .steps
            .iter()
            .flat_map(|step| [step.membership_id, step.reassign_to_membership_id])
            .flatten()
            .chain(
                chain
                    .after_actions
                    .iter()
                    .flat_map(|action| action.to.membership_ids.iter().copied()),
            )
            .collect()
    };
    let all: BTreeSet<Uuid> = chains.iter().flat_map(named_by).collect();
    if all.is_empty() {
        return Ok(());
    }
    let all: Vec<Uuid> = all.into_iter().collect();
    let active = org::active_members(tx, &all).await?;
    let names = engine.org.names(tx, &all).await?;
    for chain in chains {
        chain.people = named_by(chain)
            .into_iter()
            .map(|membership_id| ChainPerson {
                membership_id,
                active: active.contains(&membership_id),
                person: names.get(&membership_id).cloned(),
            })
            .collect();
    }
    Ok(())
}

/// An approval path and its request type as another module names them (T-0236: where a company task is used).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathName {
    pub chain_id: Uuid,
    pub name: String,
    pub active: bool,
    pub request_type_id: Uuid,
    pub type_name_ar: String,
    pub type_name_en: String,
}

/// The paths of type `request_type_id` in their order ([`chains_of`]); `None` for an unknown type. No
/// permission check (the calling module asks).
pub async fn path_names_of_type(
    tx: &mut TenantTx,
    request_type_id: Uuid,
) -> Result<Option<Vec<PathName>>, AppError> {
    let Some(of) = find_type(tx, request_type_id).await? else {
        return Ok(None);
    };
    Ok(Some(
        chains_of(tx, request_type_id)
            .await?
            .into_iter()
            .map(|chain| PathName {
                chain_id: chain.id,
                name: chain.name,
                active: chain.active,
                request_type_id,
                type_name_ar: of.name_ar.clone(),
                type_name_en: of.name_en.clone(),
            })
            .collect(),
    ))
}

/// The paths `chain_ids` of any type, by type and name. An unknown or removed one, and one that belongs to a record
/// ([`bound_chain`]), is left out. No permission check (the calling module asks).
pub async fn path_names(tx: &mut TenantTx, chain_ids: &[Uuid]) -> Result<Vec<PathName>, AppError> {
    if chain_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<(Uuid, String, bool, Uuid, String, String)> = sqlx::query_as(
        "SELECT c.id, c.name, c.active, t.id, t.name_ar, t.name_en \
         FROM approval_chains c JOIN approval_request_types t ON t.tenant_id = c.tenant_id AND t.id = c.request_type_id \
         WHERE c.tenant_id = $1 AND c.id = ANY($2) AND c.bound_to IS NULL AND c.removed_at IS NULL ORDER BY t.name_ar, c.name, c.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(chain_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read path names"))?;
    Ok(rows
        .into_iter()
        .map(
            |(chain_id, name, active, request_type_id, type_name_ar, type_name_en)| PathName {
                chain_id,
                name,
                active,
                request_type_id,
                type_name_ar,
                type_name_en,
            },
        )
        .collect())
}

/// Whether a request still waits for a decision on one of `chain_ids`, removed ones included. No permission check (the
/// calling module asks).
pub async fn requests_wait_on(tx: &mut TenantTx, chain_ids: &[Uuid]) -> Result<bool, AppError> {
    if chain_ids.is_empty() {
        return Ok(false);
    }
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM approval_requests \
         WHERE tenant_id = $1 AND chain_id = ANY($2) AND status = 'IN_APPROVAL')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(chain_ids)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find requests that wait on a chain"))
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

/// `stored` = the condition the chain has now (an update). A condition sent back unchanged is not
/// held against the fact catalogue again: a path saved before the catalogue (T-0236 slice 6) can
/// still be renamed, reordered or switched off; a changed or new condition must fit it.
///
/// Employee groups a new or changed condition names (`employee.group_ids`): each must exist
/// (`condition` GROUP_NOT_FOUND) and is locked against a delete until the save commits, and the
/// caller must be allowed to read them (403), exactly as for an audience (T-0172, T-0240).
async fn validate_chain(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    request_type: &RequestType,
    input: &ChainInput,
    stored: Option<&Value>,
) -> Result<(), AppError> {
    let mut problems = Vec::new();
    let mut groups = Vec::new();
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 200 || name.chars().any(char::is_control) {
        problems.push(field_error("name", "INVALID_VALUE"));
    }
    if !(0..=10_000).contains(&input.priority) {
        problems.push(field_error("priority", "OUT_OF_RANGE"));
    }
    if let Some(condition) = &input.condition {
        match Condition::parse(condition) {
            Err(error) => problems.extend(error.details),
            Ok(parsed) if stored != Some(condition) => {
                problems.extend(crate::fact_catalog::problems(&request_type.code, &parsed));
                groups = crate::fact_catalog::groups_named(&parsed);
                groups.sort_unstable();
                groups.dedup();
            }
            Ok(_) => {}
        }
    }
    if let Err(error) = validate_steps(&input.steps) {
        problems.extend(error.details);
    }
    // Silence decides nothing that carries money and never the last step (T-0160, s879-1, T-0236).
    problems.extend(crate::money::problems_of(
        &request_type.code,
        request_type.module.as_deref(),
        crate::designer::asks_amount(tx, request_type).await?,
        &input.steps,
    ));
    let actions = input.after_actions.as_deref().unwrap_or_default();
    problems.extend(crate::after_actions::problems_of(actions));
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    if !groups.is_empty() {
        let existing = engine.org.lock_groups(tx, &groups).await?;
        if groups.iter().any(|group| !existing.contains(group)) {
            return Err(AppError::validation(vec![field_error(
                "condition",
                "GROUP_NOT_FOUND",
            )]));
        }
        engine.org.require_group_reader(tx, caller, &groups).await?;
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
        // REASSIGN (T-0236): the named employee is an active member of this company.
        if let Some(to) = step.reassign_to_membership_id
            && !org::is_active_member(tx, to).await?
        {
            problems.push(field_error(
                format!("steps[{i}].reassign_to_membership_id"),
                "NOT_FOUND",
            ));
        }
    }
    for (i, action) in actions.iter().enumerate() {
        for (at, code) in action.to.role_codes.iter().enumerate() {
            if !crate::chain::is_role_code(code) || !role_exists(tx, code).await? {
                let field = format!("after_actions[{i}].to.role_codes[{at}]");
                problems.push(field_error(field, "NOT_FOUND"));
            }
        }
        for (at, person) in action.to.membership_ids.iter().enumerate() {
            if !org::is_active_member(tx, *person).await? {
                let field = format!("after_actions[{i}].to.membership_ids[{at}]");
                problems.push(field_error(field, "NOT_FOUND"));
            }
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

fn actions_json(actions: &[AfterAction]) -> Result<Value, AppError> {
    json_of(&crate::after_actions::tidy(actions))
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
        "enabled": value.enabled, "submit_mode": value.submit_mode, "category": value.category,
        "lifecycle": value.lifecycle, "published_form_version": value.published_form_version,
        "audience": value.audience, "submit_limit": value.submit_limit,
        "requester_can_cancel": value.requester_can_cancel, "reference_prefix": value.reference_prefix,
        "after_approval": value.after_approval,
    })
}

fn chain_snapshot(value: &Chain) -> Value {
    serde_json::json!({
        "name": value.name, "priority": value.priority, "condition": value.condition,
        "steps": value.steps, "after_actions": value.after_actions, "active": value.active, "version": value.version,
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

pub(crate) fn to_type(row: &sqlx::postgres::PgRow) -> Result<RequestType, sqlx::Error> {
    let submit_mode: String = row.try_get("submit_mode")?;
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    let updated_at: DateTime<Utc> = row.try_get("updated_at")?;
    let category: String = row.try_get("category")?;
    let lifecycle: String = row.try_get("lifecycle")?;
    let decode = |error: serde_json::Error| sqlx::Error::Decode(Box::new(error));
    let audience: Option<Value> = row.try_get("audience")?;
    let submit_limit: Value = row.try_get("submit_limit")?;
    let after_approval: Option<Value> = row.try_get("after_approval")?;
    let code: String = row.try_get("code")?;
    let module: Option<String> = row.try_get("module")?;
    // Fields stored on a built-in type are kept, but not in use (T-0236).
    let takes_fields = !crate::requests::facts_come_from_record(&code, module.as_deref());
    let fields_count: i32 = row.try_get("fields_count")?;
    Ok(RequestType {
        id: row.try_get("id")?,
        code,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        module,
        enabled: row.try_get("enabled")?,
        submit_mode: SubmitMode::from_db(&submit_mode),
        created_at: Timestamp::from(created_at),
        updated_at: Timestamp::from(updated_at),
        category: RequestCategory::from_db(&category),
        description_ar: row.try_get("description_ar")?,
        description_en: row.try_get("description_en")?,
        lifecycle: if lifecycle == "DRAFT" {
            TypeLifecycle::Draft
        } else {
            TypeLifecycle::Published
        },
        published_form_version: row.try_get("published_form_version")?,
        takes_fields,
        has_draft_form: takes_fields && row.try_get("has_draft_form")?,
        audience: audience
            .map(serde_json::from_value)
            .transpose()
            .map_err(decode)?
            .unwrap_or_default(),
        submit_limit: serde_json::from_value(submit_limit).map_err(decode)?,
        requester_can_cancel: row.try_get("requester_can_cancel")?,
        reference_prefix: row.try_get("reference_prefix")?,
        after_approval: after_approval
            .map(serde_json::from_value)
            .transpose()
            .map_err(decode)?
            .unwrap_or_default(),
        fields_count: if takes_fields { fields_count } else { 0 },
        chains_count: row.try_get("chains_count")?,
        // Filled by `designer::fill_publishable` before a type leaves the crate.
        publishable: false,
    })
}

fn to_chain(row: &sqlx::postgres::PgRow) -> Result<Chain, AppError> {
    let read = || -> Result<Chain, sqlx::Error> {
        let steps: Value = row.try_get("steps")?;
        let after_actions: Value = row.try_get("after_actions")?;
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
            after_actions: serde_json::from_value(after_actions)
                .map_err(|error| sqlx::Error::Decode(Box::new(error)))?,
            // Filled by `fill_people` before a path leaves the crate through the API.
            people: Vec::new(),
            active: row.try_get("active")?,
            version: row.try_get("version")?,
            created_at: Timestamp::from(created_at),
            updated_at: Timestamp::from(updated_at),
        })
    };
    read().map_err(query_failed("read chain"))
}
