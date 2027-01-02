//! The request designer (card T-0147, spec 10 §3, §5, §8.2): form versions (one draft + immutable
//! published versions), the publish check and publish, the audience preview, the employee picker
//! ("available types") and the dry-run (who would decide). Configuration needs
//! `approvals.type.manage`; the picker and dry-run use the submit permissions + the audience.

use std::collections::HashSet;

use access::{Caller, Target};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, ErrorCode, FieldError, PageInfo, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::audience::{self, Audience};
use crate::chain::{StepActor, select_chain};
use crate::condition::{Condition, Facts, Operand, Scalar, Source};
use crate::config::{
    Chain, RequestCategory, RequestType, SubmitLimitKind, SubmitMode, TypeLifecycle, candidate,
    chains_of, find_type, to_type, type_columns,
};
use crate::engine::{self, Parties};
use crate::fact_catalog::ConditionFactCatalogue;
use crate::form::{self, FieldType, FormChange, FormField, KeyBook};
use crate::requests::facts_come_from_record;
use crate::{
    Approvals, REQUEST_SUBMIT, REQUEST_SUBMIT_ON_BEHALF, TYPE_MANAGE, field_error, query_failed,
    saudi_date,
};

pub const TYPE_PUBLISH: Action = Action::new("approvals.type.publish");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FormStatus {
    Draft,
    Published,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequestForm {
    pub request_type_id: Uuid,
    pub version: i32,
    pub status: FormStatus,
    pub fields: Vec<FormField>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub published_at: Option<Timestamp>,
    /// Null for a draft that is not stored yet.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub updated_at: Option<Timestamp>,
}

/// The draft fields (full replace), at most 30.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RequestFormInput {
    pub fields: Vec<FormField>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AudiencePreview {
    pub count: i64,
    /// Up to 20 employee ids.
    pub sample: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PublishIssue {
    pub code: String,
    /// e.g. `fields[2].options`, `chains[<id>].condition`, `audience`.
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PublishCheck {
    /// The version a publish would create; send it as `expected_draft_version`.
    pub next_version: i32,
    /// Blocking: NO_FIELDS, NO_FALLBACK, CONDITION_FIELD_MISSING, AUDIENCE_EMPTY, NOTHING_TO_PUBLISH.
    pub errors: Vec<PublishIssue>,
    /// FALLBACK_ONLY, INACTIVE_PERSON, FIELD_REMOVED.
    pub warnings: Vec<PublishIssue>,
    pub changes: Vec<FormChange>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PublishInput {
    /// `next_version` of the check the admin reviewed; another value → 409.
    pub expected_draft_version: i32,
}

/// A request type the caller (or the subject) may submit now, with its published form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AvailableType {
    pub id: Uuid,
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    /// Built-in types are submitted through their module's screen.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub module: Option<String>,
    pub category: RequestCategory,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub description_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub description_en: Option<String>,
    pub submit_mode: SubmitMode,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub form_version: Option<i32>,
    /// The published fields (none for a built-in type).
    pub fields: Vec<FormField>,
    /// The submit limit refuses a new request now.
    pub limit_reached: bool,
    /// When the limit is "once every N days": the first day a new request is allowed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next_allowed_on: Option<CivilDate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AvailableTypePage {
    pub items: Vec<AvailableType>,
    pub page: PageInfo,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct DryRunInput {
    pub request_type_id: Uuid,
    /// Omit for yourself; anyone else needs `approvals.request.submit_on_behalf` (or
    /// `approvals.type.manage`).
    #[serde(default)]
    pub subject_employee_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Object>))]
    #[serde(default)]
    pub answers: Option<Value>,
    /// Test the unpublished draft form (designer test tab; needs `approvals.type.manage`).
    #[serde(default)]
    pub use_draft: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DryRunStep {
    pub actor: StepActor,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub role_code: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub manager_level: Option<u8>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee_membership_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee_role_code: Option<String>,
    /// `no_actor` (missing manager, empty role, nobody of the head kind asked for …), `chosen_person_left`
    /// (the person named in the step is no active user any more),
    /// `no_department_head` (nobody heads the unit or a unit above it) or `self_actor`: the step goes
    /// to HR admin. `skipped`: the step is passed
    /// over. `auto_approved` / `auto_rejected`: the system decides the step (T-0236; after a
    /// rejection no further step is listed); `auto_held`: the system may not approve it (money type),
    /// so HR admin decides.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub fallback_reason: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignee: Option<EmployeeRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DryRun {
    /// The audience allows the subject.
    pub eligible: bool,
    pub limit_reached: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next_allowed_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub chain_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub chain_name: Option<String>,
    /// Who would decide each step if every step became active now.
    pub steps: Vec<DryRunStep>,
    /// What a submit with these answers would refuse (`answers.{key}`).
    pub answer_errors: Vec<FieldError>,
}

// --- form versions ----------------------------------------------------------------------------

/// One stored form version.
#[derive(Debug, Clone)]
pub(crate) struct FormRow {
    pub version: i32,
    pub fields: Vec<FormField>,
    pub published_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
}

impl FormRow {
    fn view(&self, request_type_id: Uuid) -> RequestForm {
        RequestForm {
            request_type_id,
            version: self.version,
            status: if self.published_at.is_some() {
                FormStatus::Published
            } else {
                FormStatus::Draft
            },
            fields: self.fields.clone(),
            published_at: self.published_at.map(Timestamp::from),
            updated_at: Some(Timestamp::from(self.updated_at)),
        }
    }
}

/// Every form version of a type, oldest first.
pub(crate) async fn versions(
    tx: &mut TenantTx,
    request_type_id: Uuid,
) -> Result<Vec<FormRow>, AppError> {
    let rows = sqlx::query(
        "SELECT version, fields, published_at, updated_at FROM approval_form_versions \
         WHERE tenant_id = $1 AND request_type_id = $2 ORDER BY version",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_type_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list form versions"))?;
    rows.iter()
        .map(|row| {
            let read = || -> Result<FormRow, sqlx::Error> {
                let fields: Value = row.try_get("fields")?;
                Ok(FormRow {
                    version: row.try_get("version")?,
                    fields: serde_json::from_value(fields)
                        .map_err(|e| sqlx::Error::Decode(Box::new(e)))?,
                    published_at: row.try_get("published_at")?,
                    updated_at: row.try_get("updated_at")?,
                })
            };
            read().map_err(query_failed("read form version"))
        })
        .collect()
}

/// The fields of one version (empty when it does not exist).
pub(crate) async fn fields_of(
    tx: &mut TenantTx,
    request_type_id: Uuid,
    version: i32,
) -> Result<Vec<FormField>, AppError> {
    let fields: Option<Value> = sqlx::query_scalar(
        "SELECT fields FROM approval_form_versions WHERE tenant_id = $1 AND request_type_id = $2 AND version = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_type_id)
    .bind(version)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read form fields"))?;
    fields
        .map(serde_json::from_value)
        .transpose()
        .map_err(|_| AppError::internal())
        .map(Option::unwrap_or_default)
}

/// Does this type take form fields? A built-in one does not: its module asks what it needs. What a
/// company stored on one before (T-0147) is kept and readable, and nothing uses it (T-0236).
fn takes_fields(request_type: &RequestType) -> bool {
    !facts_come_from_record(&request_type.code, request_type.module.as_deref())
}

/// Does the published form of this type, or its draft, ask for an amount?
pub(crate) async fn asks_amount(
    tx: &mut TenantTx,
    request_type: &RequestType,
) -> Result<bool, AppError> {
    if !takes_fields(request_type) {
        return Ok(false);
    }
    let rows = versions(tx, request_type.id).await?;
    Ok(rows
        .iter()
        .filter(|row| {
            row.published_at.is_none() || Some(row.version) == request_type.published_form_version
        })
        .any(|row| form::asks_amount(&row.fields)))
}

/// The latest version's fields (draft or published), for a copy.
pub(crate) async fn latest_fields(
    tx: &mut TenantTx,
    request_type_id: Uuid,
) -> Result<Vec<FormField>, AppError> {
    Ok(versions(tx, request_type_id)
        .await?
        .pop()
        .map(|row| row.fields)
        .unwrap_or_default())
}

pub(crate) async fn insert_draft(
    tx: &mut TenantTx,
    request_type_id: Uuid,
    version: i32,
    fields: &[FormField],
    membership: Uuid,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO approval_form_versions (tenant_id, request_type_id, version, fields, created_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_type_id)
    .bind(version)
    .bind(serde_json::to_value(fields).map_err(|_| AppError::internal())?)
    .bind(membership)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("insert form draft"))?;
    Ok(())
}

/// The type, locked for a configuration change; 404 when unknown.
async fn lock_type(tx: &mut TenantTx, id: Uuid) -> Result<RequestType, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        type_columns!(),
        " FROM approval_request_types WHERE tenant_id = $1 AND id = $2 FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock request type"))?;
    row.as_ref()
        .map(to_type)
        .transpose()
        .map_err(query_failed("read request type"))?
        .ok_or_else(AppError::not_found)
}

/// The facts a path condition of this type may read, typed, with their operators (T-0236 slice 6,
/// A2): the module's facts of a built-in type, the form fields a condition can read (of the draft,
/// else of the published form), `request.on_behalf` and the employee facts. What it lists is what
/// saving a path accepts ([`crate::fact_catalog::problems`]). Needs `approvals.type.manage`.
pub async fn condition_facts(
    engine: &Approvals,
    caller: &Caller<'_>,
    request_type_id: Uuid,
) -> Result<ConditionFactCatalogue, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    let request_type = find_type(&mut tx, request_type_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let rows = versions(&mut tx, request_type_id).await?;
    tx.commit().await?;
    let published = request_type
        .published_form_version
        .and_then(|v| rows.iter().find(|row| row.version == v));
    let draft = rows.iter().find(|row| row.published_at.is_none());
    let fields = draft
        .or(published)
        .filter(|_| takes_fields(&request_type))
        .map_or(&[][..], |row| &row.fields);
    Ok(crate::fact_catalog::of_type(
        &request_type.code,
        request_type.module.as_deref(),
        fields,
    ))
}

/// `version`: `draft` (default: the draft, else the published version, else an empty draft),
/// `published`, or a number. Needs `approvals.type.manage`.
pub async fn get_form(
    engine: &Approvals,
    caller: &Caller<'_>,
    request_type_id: Uuid,
    version: Option<&str>,
) -> Result<RequestForm, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    let request_type = find_type(&mut tx, request_type_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let rows = versions(&mut tx, request_type_id).await?;
    tx.commit().await?;
    let published = request_type
        .published_form_version
        .and_then(|v| rows.iter().find(|row| row.version == v));
    let draft = rows.iter().find(|row| row.published_at.is_none());
    let row = match version.unwrap_or("draft") {
        "draft" => draft.or(published),
        "published" => Some(published.ok_or_else(AppError::not_found)?),
        number => {
            let number: i32 = number
                .parse()
                .map_err(|_| AppError::validation(vec![field_error("version", "INVALID_VALUE")]))?;
            Some(
                rows.iter()
                    .find(|row| row.version == number)
                    .ok_or_else(AppError::not_found)?,
            )
        }
    };
    Ok(match row {
        Some(row) => row.view(request_type_id),
        None => RequestForm {
            request_type_id,
            version: request_type.published_form_version.unwrap_or(0) + 1,
            status: FormStatus::Draft,
            fields: Vec::new(),
            published_at: None,
            updated_at: None,
        },
    })
}

/// 400 `fields` NOT_ALLOWED for a built-in type ([`takes_fields`]).
fn refuse_builtin(request_type: &RequestType) -> Result<(), AppError> {
    if takes_fields(request_type) {
        Ok(())
    } else {
        Err(AppError::validation(vec![field_error(
            "fields",
            "NOT_ALLOWED",
        )]))
    }
}

/// Saves the draft fields (creates the draft = published + 1 when there is none). Removing a field
/// that a chain condition uses → 409 naming the chains. 400 `fields` NOT_ALLOWED for a built-in type.
/// Needs `approvals.type.manage`.
pub async fn put_form(
    engine: &Approvals,
    caller: &Caller<'_>,
    request_type_id: Uuid,
    input: &RequestFormInput,
) -> Result<RequestForm, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    let request_type = lock_type(&mut tx, request_type_id).await?;
    refuse_builtin(&request_type)?;
    let rows = versions(&mut tx, request_type_id).await?;
    let book = KeyBook::from_versions(rows.iter().map(|row| row.fields.as_slice()));
    let fields = form::normalize_fields(&input.fields, &book)?;
    // Removing a field a chain condition uses is blocked until the condition changes (§3.2).
    let current = rows
        .iter()
        .find(|row| row.published_at.is_none())
        .or_else(|| {
            request_type
                .published_form_version
                .and_then(|v| rows.iter().find(|row| row.version == v))
        });
    let kept: HashSet<&str> = fields.iter().map(FormField::key).collect();
    let removed: HashSet<String> = current
        .map(|row| {
            row.fields
                .iter()
                .map(FormField::key)
                .filter(|key| !kept.contains(key))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if !removed.is_empty() {
        let mut details = Vec::new();
        for chain in chains_of(&mut tx, request_type_id).await? {
            let uses = chain
                .condition
                .as_ref()
                .and_then(|c| Condition::parse(c).ok())
                .is_some_and(|c| request_keys(&c).iter().any(|key| removed.contains(*key)));
            if uses {
                details.push(field_error(
                    format!("chains[{}]", chain.id),
                    "FIELD_USED_IN_CONDITION",
                ));
            }
        }
        if !details.is_empty() {
            return Err(AppError {
                code: ErrorCode::Conflict,
                message: "A removed field is used in the condition of these chains.".to_owned(),
                details,
            });
        }
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let value = serde_json::to_value(&fields).map_err(|_| AppError::internal())?;
    let updated = sqlx::query(
        "UPDATE approval_form_versions SET fields = $3 \
         WHERE tenant_id = $1 AND request_type_id = $2 AND published_at IS NULL",
    )
    .bind(tenant)
    .bind(request_type_id)
    .bind(&value)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update form draft"))?
    .rows_affected();
    if updated == 0 {
        let next = request_type.published_form_version.unwrap_or(0) + 1;
        insert_draft(
            &mut tx,
            request_type_id,
            next,
            &fields,
            caller.principal.membership_id,
        )
        .await?;
    }
    let saved = versions(&mut tx, request_type_id)
        .await?
        .into_iter()
        .find(|row| row.published_at.is_none())
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(saved.view(request_type_id))
}

/// Drops the unpublished draft; the published version stays. 400 `fields` NOT_ALLOWED for a built-in
/// type: what is stored there is kept. Needs `approvals.type.manage`.
pub async fn discard_draft(
    engine: &Approvals,
    caller: &Caller<'_>,
    request_type_id: Uuid,
) -> Result<(), AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    refuse_builtin(&lock_type(&mut tx, request_type_id).await?)?;
    sqlx::query(
        "DELETE FROM approval_form_versions WHERE tenant_id = $1 AND request_type_id = $2 AND published_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_type_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("discard form draft"))?;
    tx.commit().await?;
    Ok(())
}

// --- audience preview --------------------------------------------------------------------------

/// How many employees `audience` matches now (and up to 20 ids). Needs `approvals.type.manage`; 403
/// for a group the caller may not read (T-0240: a group on a PERSONAL company field).
pub async fn preview_audience(
    engine: &Approvals,
    caller: &Caller<'_>,
    request_type_id: Uuid,
    audience: &Audience,
) -> Result<AudiencePreview, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    audience.validate()?;
    find_type(&mut tx, request_type_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    engine
        .org
        .require_group_reader(&mut tx, caller, &audience.group_ids)
        .await?;
    let members = audience::members(engine, &mut tx, audience, saudi_date(engine.now())).await?;
    tx.commit().await?;
    Ok(AudiencePreview {
        count: i64::try_from(members.len()).unwrap_or(i64::MAX),
        sample: members.into_iter().take(20).collect(),
    })
}

// --- publish ---------------------------------------------------------------------------------------

/// The publish review (§3.7): blocking errors, warnings, changes. Writes nothing. Needs
/// `approvals.type.manage`.
pub async fn publish_check(
    engine: &Approvals,
    caller: &Caller<'_>,
    request_type_id: Uuid,
) -> Result<PublishCheck, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    let request_type = find_type(&mut tx, request_type_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let check = check(engine, &mut tx, &request_type).await?;
    tx.commit().await?;
    Ok(check)
}

/// Publishes the draft as a new form version (requests already submitted keep theirs). 400 with
/// the blocking errors; 409 when `expected_draft_version` is not the version a publish would
/// create. Needs `approvals.type.manage`. Audited `approvals.type.publish`.
pub async fn publish(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    request_type_id: Uuid,
    input: &PublishInput,
) -> Result<RequestType, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TYPE_MANAGE).await?;
    let before = lock_type(&mut tx, request_type_id).await?;
    let check = check(engine, &mut tx, &before).await?;
    if !check.errors.is_empty() {
        return Err(AppError::validation(
            check
                .errors
                .iter()
                .map(|issue| field_error(issue.path.clone(), &issue.code))
                .collect(),
        ));
    }
    if input.expected_draft_version != check.next_version {
        return Err(crate::conflict(
            "This type changed since the review. Check it again.",
        ));
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let me = caller.principal.membership_id;
    let has_draft = versions(&mut tx, request_type_id)
        .await?
        .iter()
        .any(|row| row.published_at.is_none());
    if !has_draft {
        insert_draft(&mut tx, request_type_id, check.next_version, &[], me).await?;
    }
    sqlx::query(
        "UPDATE approval_form_versions SET published_at = now(), published_by_membership_id = $3 \
         WHERE tenant_id = $1 AND request_type_id = $2 AND published_at IS NULL",
    )
    .bind(tenant)
    .bind(request_type_id)
    .bind(me)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("publish form version"))?;
    let row = sqlx::query(concat!(
        "UPDATE approval_request_types SET lifecycle = 'PUBLISHED', published_form_version = $3 \
         WHERE tenant_id = $1 AND id = $2 RETURNING ",
        type_columns!()
    ))
    .bind(tenant)
    .bind(request_type_id)
    .bind(check.next_version)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("publish request type"))?;
    let mut after = to_type(&row).map_err(query_failed("read request type"))?;
    fill_publishable(engine, &mut tx, std::slice::from_mut(&mut after)).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: TYPE_PUBLISH,
            entity_type: "approval_request_type",
            entity_id: Some(request_type_id),
            before: Some(json!({"published_form_version": before.published_form_version,
                "lifecycle": before.lifecycle})),
            after: Some(json!({
                "published_form_version": after.published_form_version, "lifecycle": after.lifecycle,
                "fields_count": after.fields_count, "changes": check.changes.len(),
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Sets `publishable` on each type: no blocking publish-check error (NOTHING_TO_PUBLISH aside).
pub(crate) async fn fill_publishable(
    engine: &Approvals,
    tx: &mut TenantTx,
    types: &mut [RequestType],
) -> Result<(), AppError> {
    for request_type in types {
        let check = check(engine, tx, request_type).await?;
        request_type.publishable = check
            .errors
            .iter()
            .all(|issue| issue.code == "NOTHING_TO_PUBLISH");
    }
    Ok(())
}

/// One request type with its designer state (`approvals.type.read`, like the list).
pub async fn get_type(
    engine: &Approvals,
    caller: &Caller<'_>,
    request_type_id: Uuid,
) -> Result<RequestType, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, crate::TYPE_READ).await?;
    let mut request_type = find_type(&mut tx, request_type_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    fill_publishable(engine, &mut tx, std::slice::from_mut(&mut request_type)).await?;
    tx.commit().await?;
    Ok(request_type)
}

async fn check(
    engine: &Approvals,
    tx: &mut TenantTx,
    request_type: &RequestType,
) -> Result<PublishCheck, AppError> {
    // Fields stored on a built-in type are not in use: it has nothing to publish.
    let mut rows = versions(tx, request_type.id).await?;
    if !takes_fields(request_type) {
        rows.clear();
    }
    let published: Vec<FormField> = request_type
        .published_form_version
        .and_then(|v| rows.iter().find(|row| row.version == v))
        .map(|row| row.fields.clone())
        .unwrap_or_default();
    let draft_row = rows.iter().find(|row| row.published_at.is_none());
    let draft: Vec<FormField> = draft_row.map(|row| row.fields.clone()).unwrap_or_default();
    let next_version = draft_row
        .map(|row| row.version)
        .unwrap_or(request_type.published_form_version.unwrap_or(0) + 1);
    let issue = |code: &str, path: String| PublishIssue {
        code: code.to_owned(),
        path,
    };
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    if request_type.lifecycle == TypeLifecycle::Published && draft_row.is_none() {
        errors.push(issue("NOTHING_TO_PUBLISH", "form".to_owned()));
    }
    let custom = request_type.module.is_none();
    if custom
        && draft.is_empty()
        && request_type.description_ar.is_none()
        && request_type.description_en.is_none()
    {
        errors.push(issue("NO_FIELDS", "fields".to_owned()));
    }
    let chains: Vec<Chain> = chains_of(tx, request_type.id)
        .await?
        .into_iter()
        .filter(|chain| chain.active)
        .collect();
    if !chains.iter().any(|chain| chain.condition.is_none()) {
        errors.push(issue("NO_FALLBACK", "chains".to_owned()));
    } else if chains.iter().all(|chain| chain.condition.is_none()) {
        warnings.push(issue("FALLBACK_ONLY", "chains".to_owned()));
    }
    // The form this check is about: the draft, or the published one when nothing is drafted.
    let amount = form::asks_amount(if draft_row.is_some() {
        &draft
    } else {
        &published
    });
    for chain in &chains {
        if let Some(condition) = chain
            .condition
            .as_ref()
            .and_then(|c| Condition::parse(c).ok())
            && !condition_fits(&condition, &draft, custom)
        {
            errors.push(issue(
                "CONDITION_FIELD_MISSING",
                format!("chains[{}].condition", chain.id),
            ));
        }
        // A path stored before the rule (T-0160, s879-1, T-0236), or a form that asks for an amount now:
        // silence may not decide, so the type is not published until the path is changed.
        let module = request_type.module.as_deref();
        for problem in crate::money::problems_of(&request_type.code, module, amount, &chain.steps) {
            errors.push(issue(
                &problem.code,
                format!("chains[{}].{}", chain.id, problem.field),
            ));
        }
        for (i, step) in chain.steps.iter().enumerate() {
            if let (StepActor::Person, Some(member)) = (step.actor, step.membership_id)
                && !crate::org::is_active_member(tx, member).await?
            {
                warnings.push(issue(
                    "INACTIVE_PERSON",
                    format!("chains[{}].steps[{i}]", chain.id),
                ));
            }
            // REASSIGN to someone who left since: the timeout escalates instead (T-0236).
            if let Some(member) = step.reassign_to_membership_id
                && !crate::org::is_active_member(tx, member).await?
            {
                warnings.push(issue(
                    "INACTIVE_PERSON",
                    format!("chains[{}].steps[{i}].reassign_to_membership_id", chain.id),
                ));
            }
        }
    }
    let members =
        audience::members(engine, tx, &request_type.audience, saudi_date(engine.now())).await?;
    if members.is_empty() {
        errors.push(issue("AUDIENCE_EMPTY", "audience".to_owned()));
    }
    let changes = form::changes(&published, &draft);
    for change in &changes {
        if change.kind == form::FormChangeKind::Removed {
            warnings.push(issue(
                "FIELD_REMOVED",
                format!("fields.{}", change.field_key),
            ));
        }
    }
    Ok(PublishCheck {
        next_version,
        errors,
        warnings,
        changes,
    })
}

/// The `request.*` keys a condition reads.
fn request_keys(condition: &Condition) -> Vec<&str> {
    match condition {
        Condition::All(items) | Condition::Any(items) => {
            items.iter().flat_map(request_keys).collect()
        }
        Condition::Leaf(leaf) if leaf.source == Source::Request => vec![leaf.key.as_str()],
        Condition::Leaf(_) => Vec::new(),
    }
}

/// Every `result.*` leaf of a task-line condition names a condition-usable field the task before
/// asks for, with an existing option (T-0199).
pub fn result_condition_fits(condition: &Condition, fields: &[FormField]) -> bool {
    source_fits(condition, Source::Result, fields, true)
}

/// Every `request.*` leaf names a condition-usable field of `fields` (and, for a choice, one of its
/// option codes; for yes/no a boolean). On a built-in type, keys that are not form keys are the
/// module's own facts and are left alone.
fn condition_fits(condition: &Condition, fields: &[FormField], custom: bool) -> bool {
    source_fits(condition, Source::Request, fields, custom)
}

pub(crate) fn source_fits(
    condition: &Condition,
    source: Source,
    fields: &[FormField],
    custom: bool,
) -> bool {
    match condition {
        Condition::All(items) | Condition::Any(items) => items
            .iter()
            .all(|item| source_fits(item, source, fields, custom)),
        Condition::Leaf(leaf) if leaf.source == source => {
            // Facts the engine sets on every request (T-0236 G12), on every type.
            if source == Source::Request
                && crate::condition::SYSTEM_REQUEST_FACTS.contains(&leaf.key.as_str())
            {
                return crate::condition::system_fact_fits(leaf);
            }
            if !form::is_field_key(&leaf.key) {
                return !custom;
            }
            // A form answer is one value: the list operators never hold on it.
            if matches!(
                leaf.op,
                crate::condition::Op::HasAny | crate::condition::Op::HasNone
            ) {
                return false;
            }
            let Some(field) = fields.iter().find(|field| field.key() == leaf.key) else {
                return false;
            };
            if !field.field_type.in_conditions() {
                return false;
            }
            let scalars: Vec<&Scalar> = match &leaf.value {
                Operand::None => Vec::new(),
                Operand::One(value) => vec![value],
                Operand::List(values) => values.iter().collect(),
            };
            scalars
                .into_iter()
                .all(|value| match (field.field_type, value) {
                    (FieldType::SingleChoice, Scalar::Text(code)) => field
                        .options
                        .iter()
                        .any(|option| option.code.as_deref() == Some(code.as_str())),
                    (FieldType::SingleChoice, _) => false,
                    (FieldType::YesNo, Scalar::Bool(_)) => true,
                    (FieldType::YesNo, _) => false,
                    (_, Scalar::Int(_)) => true,
                    _ => false,
                })
        }
        Condition::Leaf(_) => true,
    }
}

// --- picker, limits, dry-run -------------------------------------------------------------------------

/// Is the submit limit of `request_type` reached for `subject_ref` now? `(reached, next allowed
/// day)`; ONE_OPEN has no date (it frees when the open request ends).
pub(crate) async fn limit_state(
    tx: &mut TenantTx,
    request_type: &RequestType,
    subject_ref: Uuid,
    now: DateTime<Utc>,
) -> Result<(bool, Option<NaiveDate>), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    match (
        request_type.submit_limit.kind,
        request_type.submit_limit.days,
    ) {
        (SubmitLimitKind::OneOpen, _) => {
            // A RETURNED request that is never resubmitted (T-0185) does not block the new one.
            let returned_is_open = !crate::requests::return_is_final(&request_type.code);
            let open: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM approval_requests WHERE tenant_id = $1 AND request_type_id = $2 \
                   AND subject_ref = $3 AND (status = 'IN_APPROVAL' OR (status = 'RETURNED' AND $4)))",
            )
            .bind(tenant)
            .bind(request_type.id)
            .bind(subject_ref)
            .bind(returned_is_open)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("check open requests"))?;
            Ok((open, None))
        }
        (SubmitLimitKind::EveryNDays, Some(days)) => {
            let last: Option<DateTime<Utc>> = sqlx::query_scalar(
                "SELECT max(created_at) FROM approval_requests WHERE tenant_id = $1 AND request_type_id = $2 \
                   AND subject_ref = $3 AND status <> 'CANCELLED'",
            )
            .bind(tenant)
            .bind(request_type.id)
            .bind(subject_ref)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("check last request"))?;
            let next = last.map(|last| saudi_date(last) + TimeDelta::days(i64::from(days)));
            Ok(match next {
                Some(next) if saudi_date(now) < next => (true, Some(next)),
                _ => (false, None),
            })
        }
        _ => Ok((false, None)),
    }
}

/// Serializes submits of one type for one subject while the limit is checked (two tabs at once).
pub(crate) async fn lock_limit(
    tx: &mut TenantTx,
    request_type_id: Uuid,
    subject_ref: Uuid,
) -> Result<(), AppError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("approvals.limit:{request_type_id}:{subject_ref}"))
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock submit limit"))?;
    Ok(())
}

/// The subject of a submit / picker / dry-run: yourself, or (on behalf) an employee covered by
/// `approvals.request.submit_on_behalf`. `(subject_ref, on_behalf)`.
pub(crate) async fn resolve_subject(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    requested: Option<Uuid>,
) -> Result<(Uuid, bool), AppError> {
    let own = engine
        .org
        .subject_of_membership(tx, caller.principal.membership_id)
        .await?;
    match requested {
        Some(subject_ref) if Some(subject_ref) != own => {
            // The right first, then the lookup; an unknown person answers like one out of reach
            // (403), so the answer never tells whether an id exists (s383-4).
            caller.grants(tx, REQUEST_SUBMIT_ON_BEHALF).await?;
            let subject = engine
                .org
                .subject(tx, subject_ref)
                .await?
                .ok_or(access::AccessDenied)?;
            caller
                .require_for(tx, REQUEST_SUBMIT_ON_BEHALF, &Target::Subject(subject))
                .await?;
            Ok((subject_ref, true))
        }
        _ => {
            caller.grants(tx, REQUEST_SUBMIT).await?;
            let own = own.ok_or_else(|| {
                AppError::validation(vec![field_error("subject_ref", "NOT_FOUND")])
            })?;
            Ok((own, false))
        }
    }
}

/// The types the caller (or, on behalf, the subject) may submit now: published, enabled, submit mode
/// fits, audience admits the subject; with the published form and the limit state.
pub async fn available(
    engine: &Approvals,
    caller: &Caller<'_>,
    subject_employee_id: Option<Uuid>,
) -> Result<AvailableTypePage, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    let (subject_ref, on_behalf) =
        resolve_subject(engine, &mut tx, caller, subject_employee_id).await?;
    let now = engine.now();
    let today = saudi_date(now);
    let rows = sqlx::query(concat!(
        "SELECT ",
        type_columns!(),
        " FROM approval_request_types WHERE tenant_id = $1 AND enabled AND lifecycle = 'PUBLISHED' ORDER BY code"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list available types"))?;
    let types = rows
        .iter()
        .map(to_type)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read request type"))?;
    let candidates = engine
        .org
        .audience_candidates(&mut tx, Some(subject_ref))
        .await?;
    let candidate = candidates.iter().find(|c| c.subject_ref == subject_ref);
    let roles = match candidate.and_then(|c| c.membership_id) {
        Some(membership) => audience::roles_of(&mut tx, &[membership])
            .await?
            .remove(&membership)
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let audiences = types.iter().map(|request_type| &request_type.audience);
    let groups =
        audience::group_members(engine, &mut tx, audiences, Some(subject_ref), today).await?;
    let mut items = Vec::new();
    for request_type in types {
        let mode_ok = if on_behalf {
            request_type.submit_mode.allows_on_behalf()
        } else {
            request_type.submit_mode.allows_self()
        };
        if !mode_ok
            || !request_type
                .audience
                .admits(subject_ref, candidate, &roles, &groups, today)
        {
            continue;
        }
        let (limit_reached, next) = limit_state(&mut tx, &request_type, subject_ref, now).await?;
        let fields = match request_type.published_form_version {
            Some(version) if takes_fields(&request_type) => {
                fields_of(&mut tx, request_type.id, version).await?
            }
            _ => Vec::new(),
        };
        items.push(AvailableType {
            id: request_type.id,
            code: request_type.code,
            name_ar: request_type.name_ar,
            name_en: request_type.name_en,
            module: request_type.module,
            category: request_type.category,
            description_ar: request_type.description_ar,
            description_en: request_type.description_en,
            submit_mode: request_type.submit_mode,
            form_version: request_type.published_form_version,
            fields,
            limit_reached,
            next_allowed_on: next.map(CivilDate::from_naive),
        });
    }
    tx.commit().await?;
    Ok(AvailableTypePage {
        items,
        page: PageInfo::last(),
    })
}

/// Eligibility, limit, answer errors and the path a request would take now (D7). Writes nothing
/// (the transaction is rolled back).
pub async fn dry_run(
    engine: &Approvals,
    caller: &Caller<'_>,
    input: &DryRunInput,
) -> Result<DryRun, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    let me = caller.principal.membership_id;
    let (subject_ref, requester, on_behalf) = if input.use_draft {
        caller.require(&mut tx, TYPE_MANAGE).await?;
        let own = engine.org.subject_of_membership(&mut tx, me).await?;
        let subject_ref = input.subject_employee_id.or(own).ok_or_else(|| {
            AppError::validation(vec![field_error("subject_employee_id", "NOT_FOUND")])
        })?;
        // The test tab plays the employee submitting for himself.
        let membership = engine
            .org
            .subject(&mut tx, subject_ref)
            .await?
            .ok_or_else(|| {
                AppError::validation(vec![field_error("subject_employee_id", "NOT_FOUND")])
            })?
            .membership_id;
        (subject_ref, membership.unwrap_or(me), false)
    } else {
        let (subject_ref, on_behalf) =
            resolve_subject(engine, &mut tx, caller, input.subject_employee_id).await?;
        (subject_ref, me, on_behalf)
    };
    let request_type = find_type(&mut tx, input.request_type_id)
        .await?
        .filter(|t| input.use_draft || (t.enabled && t.lifecycle == TypeLifecycle::Published))
        .ok_or_else(AppError::not_found)?;
    let now = engine.now();
    let today = saudi_date(now);
    let eligible =
        audience::subject_admitted(engine, &mut tx, &request_type.audience, subject_ref, today)
            .await?;
    if !eligible && !input.use_draft {
        // Not allowed to submit this type: only that, never its path or approvers (s383-3). The
        // designer's test tab (`use_draft`, `approvals.type.manage`) still sees the path.
        tx.rollback().await?;
        return Ok(DryRun {
            eligible,
            limit_reached: false,
            next_allowed_on: None,
            chain_id: None,
            chain_name: None,
            steps: Vec::new(),
            answer_errors: Vec::new(),
        });
    }
    let (limit_reached, next) = limit_state(&mut tx, &request_type, subject_ref, now).await?;
    let fields = if !takes_fields(&request_type) {
        Vec::new()
    } else if input.use_draft {
        let rows = versions(&mut tx, request_type.id).await?;
        rows.iter()
            .find(|row| row.published_at.is_none())
            .or_else(|| {
                request_type
                    .published_form_version
                    .and_then(|v| rows.iter().find(|row| row.version == v))
            })
            .map(|row| row.fields.clone())
            .unwrap_or_default()
    } else {
        match request_type.published_form_version {
            Some(version) => fields_of(&mut tx, request_type.id, version).await?,
            None => Vec::new(),
        }
    };
    let (facts, answer_errors) =
        match form::validate_answers(&fields, input.answers.as_ref(), today) {
            Ok(answers) => (answers.facts, Vec::new()),
            Err(errors) => (Facts::new(), errors),
        };
    let chains = chains_of(&mut tx, request_type.id).await?;
    let candidates: Vec<_> = chains.iter().map(candidate).collect();
    let employee = crate::fact_catalog::employee_facts(
        engine,
        &mut tx,
        subject_ref,
        today,
        candidates.iter().filter_map(|one| one.condition.as_ref()),
    )
    .await?;
    let facts = crate::condition::selection_facts(&facts, on_behalf);
    let chosen = select_chain(&candidates, &facts, &employee)
        .and_then(|chosen| chains.iter().find(|chain| chain.id == chosen.id));
    let mut steps = Vec::new();
    if let Some(chain) = chosen {
        let subject_membership = engine
            .org
            .subject(&mut tx, subject_ref)
            .await?
            .and_then(|subject| subject.membership_id);
        let parties: Parties =
            engine::parties(engine, &mut tx, requester, subject_ref, subject_membership).await?;
        let money = crate::money::needs_person(&request_type.code, request_type.module.as_deref());
        for (index, step) in chain.steps.iter().enumerate() {
            // T-0236: the system decides; a money type never lets it approve (then `auto_held`).
            // The owning module's rules are not asked here: at run time one may still hold a step.
            let by_system = match step.actor {
                StepActor::AutoApprove if !money => Some(engine::AUTO_APPROVED),
                StepActor::AutoReject if !crate::money::person_rejects(&request_type.code) => {
                    Some(engine::AUTO_REJECTED)
                }
                _ => None,
            };
            if let Some(reason) = by_system {
                steps.push(DryRunStep {
                    actor: step.actor,
                    role_code: None,
                    manager_level: None,
                    assignee_membership_id: None,
                    assignee_role_code: None,
                    fallback_reason: Some(reason.to_owned()),
                    assignee: None,
                });
                if step.actor == StepActor::AutoReject {
                    break;
                }
                continue;
            }
            let resolution = engine::resolve(engine, &mut tx, &parties, step).await?;
            let last = index + 1 == chain.steps.len();
            if engine::skip_reason(step, &resolution, last).is_some() {
                steps.push(DryRunStep {
                    actor: step.actor,
                    role_code: step.role_code.clone(),
                    manager_level: step.manager_level,
                    assignee_membership_id: None,
                    assignee_role_code: None,
                    fallback_reason: Some("skipped".to_owned()),
                    assignee: None,
                });
                continue;
            }
            let (member, role) = engine::split(&resolution.assignee);
            steps.push(DryRunStep {
                actor: step.actor,
                role_code: step.role_code.clone(),
                manager_level: step.manager_level,
                assignee_membership_id: member,
                assignee_role_code: role,
                fallback_reason: resolution.reason.map(str::to_owned),
                assignee: None,
            });
        }
        let members: Vec<Uuid> = steps
            .iter()
            .filter_map(|s| s.assignee_membership_id)
            .collect();
        if !members.is_empty() {
            let names = engine.org.names(&mut tx, &members).await?;
            for step in &mut steps {
                step.assignee = step
                    .assignee_membership_id
                    .and_then(|m| names.get(&m).cloned());
            }
        }
    }
    // Nothing is written; end the read-only transaction without committing.
    tx.rollback().await?;
    Ok(DryRun {
        eligible,
        limit_reached,
        next_allowed_on: next.map(CivilDate::from_naive),
        chain_id: chosen.map(|chain| chain.id),
        chain_name: chosen.map(|chain| chain.name.clone()),
        steps,
        answer_errors,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::form::normalize_fields;

    #[test]
    fn conditions_must_name_existing_condition_fields_and_options() {
        let fields = normalize_fields(
            &[
                serde_json::from_value(json!({"field_type": "SINGLE_CHOICE", "label_ar": "ن", "label_en": "K",
                    "options": [{"label_ar": "أ", "label_en": "A"}, {"label_ar": "ب", "label_en": "B"}]}))
                .unwrap(),
                serde_json::from_value(json!({"field_type": "AMOUNT", "label_ar": "م", "label_en": "M"})).unwrap(),
                serde_json::from_value(json!({"field_type": "LONG_TEXT", "label_ar": "ت", "label_en": "T"})).unwrap(),
            ],
            &KeyBook::default(),
        )
        .unwrap();
        let fits = |condition: Value, custom: bool| {
            condition_fits(&Condition::parse(&condition).unwrap(), &fields, custom)
        };
        assert!(fits(
            json!({"field": "request.f2", "op": "gt", "value": 100_000}),
            true
        ));
        assert!(fits(
            json!({"field": "request.f1", "op": "in", "value": ["o1", "o2"]}),
            true
        ));
        assert!(!fits(
            json!({"field": "request.f1", "op": "eq", "value": "o9"}),
            true
        ));
        assert!(!fits(json!({"field": "request.f3", "op": "is_set"}), true));
        assert!(!fits(
            json!({"field": "request.f7", "op": "gt", "value": 1}),
            true
        ));
        // A module fact on a built-in type is not a form field.
        assert!(fits(
            json!({"field": "request.days", "op": "gt", "value": 5}),
            false
        ));
        assert!(!fits(
            json!({"field": "request.days", "op": "gt", "value": 5}),
            true
        ));
        assert!(fits(
            json!({"field": "employee.org_unit_id", "op": "eq", "value": "x"}),
            true
        ));
        // T-0236 G12: "filed on behalf" is the engine's fact on every type, a yes/no.
        for custom in [true, false] {
            assert!(fits(
                json!({"field": "request.on_behalf", "op": "eq", "value": true}),
                custom
            ));
            assert!(!fits(
                json!({"field": "request.on_behalf", "op": "eq", "value": "yes"}),
                custom
            ));
        }
        let nested = Condition::parse(&json!({"all": [{"field": "request.f1", "op": "is_set"},
            {"any": [{"field": "request.f2", "op": "gt", "value": 1}]}]}))
        .unwrap();
        assert_eq!(request_keys(&nested), ["f1", "f2"]);
    }
}
