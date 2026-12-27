//! People who are not entered completely yet (T-0210, migration 0053): HR starts a person, stops, and
//! finishes another day.
//!
//! - A draft is NOT an employee: it has its own table that nothing but this module reads, so it counts
//!   nowhere (payroll, lists, reports, alerts, headcount). [`finish`] makes the employee, with his first
//!   contract when one is filled in, through the same checks as entering him at once.
//! - Whoever may enter employees (`people.employee.write`, whole company) sees and continues every
//!   draft of the company, so that a colleague can finish it. Nobody else does.
//! - The whole content is one ciphertext per row (names, identity numbers, IBAN, pay). The audit log
//!   keeps the names of the changed fields, never a value.
//! - A draft ends [`KEEP_DAYS`] days after its last save: from that moment nobody can open it, and the
//!   daily job [`CLEAN_JOB`] deletes the row.

use std::collections::{BTreeSet, HashMap};

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use jobs::{
    BoxFuture, CronSchedule, JobContext, JobFailure, JobHandler, JobKind, Retry, ScheduleName,
    ScheduleSpec,
};
use kernel::{AppError, CivilDate, EmployeeRef, FieldError, Money, RecordedDate, Timestamp};
use secrets::Keyring;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{conflict, field_error, query_failed, write_failed};
use crate::contracts::{self, ContractInput, ContractType};
use crate::crypto::SealedText;
use crate::employees::{self, Employee, EmployeeInput, Gender};
use crate::payroll_details::{mask, unmask};
use crate::{Ctx, EMPLOYEE_WRITE};

pub const DRAFT_CREATE: Action = Action::new("people.employee_draft.create");
pub const DRAFT_UPDATE: Action = Action::new("people.employee_draft.update");
pub const DRAFT_DISCARD: Action = Action::new("people.employee_draft.discard");
pub const DRAFT_FINISH: Action = Action::new("people.employee_draft.finish");
pub const DRAFT_EXPIRE: Action = Action::new("people.employee_draft.expire");
const ENTITY_TYPE: &str = "employee_draft";

/// A draft ends this many days after it was last saved (`employee_drafts.expires_at`).
pub const KEEP_DAYS: i32 = 30;
/// Open drafts of one company.
pub const MAX_OPEN: i64 = 100;
/// The content as JSON.
const MAX_BYTES: usize = 16 * 1024;

pub const CLEAN_JOB: JobKind = JobKind::from_static("people.employee_drafts.clean");
pub const SCHEDULE: ScheduleName = ScheduleName::from_static("people.employee_drafts");
/// Every night at 03:20.
pub const CRON: &str = "20 3 * * *";

const PAYLOAD: SealedText = SealedText {
    table: "employee_drafts",
    column: "payload_enc",
};

/// A draft is live while its 30 days run, or while it has a live pre-hire space (T-0264: the new
/// hire fills his file; the draft must not end under him). SQL text only, no value.
macro_rules! live {
    () => {
        "(expires_at > now() OR EXISTS (SELECT 1 FROM prehire_spaces s \
           WHERE s.tenant_id = employee_drafts.tenant_id AND s.draft_id = employee_drafts.id \
           AND s.status IN ('OPEN', 'SUBMITTED')))"
    };
}

/// The first contract of a half-entered person. Nothing is required before the person is finished.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeDraftContract {
    pub contract_type: Option<ContractType>,
    pub start_date: Option<CivilDate>,
    pub end_date: Option<CivilDate>,
    pub probation_end_date: Option<CivilDate>,
    pub weekly_hours: Option<i32>,
    pub basic_salary: Option<Money>,
    /// Left out = 0.
    pub housing_allowance: Option<Money>,
    /// Left out = 0.
    pub other_allowances: Option<Money>,
}

/// What is entered so far: the fields of a new employee and his first contract, all optional. They
/// are stored as typed and checked when the person is finished.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeDraftData {
    /// Where the form was left; the server only keeps it.
    pub step: Option<String>,
    pub employee_code: Option<String>,
    pub first_name_ar: Option<String>,
    pub second_name_ar: Option<String>,
    pub third_name_ar: Option<String>,
    pub family_name_ar: Option<String>,
    pub first_name_en: Option<String>,
    pub second_name_en: Option<String>,
    pub third_name_en: Option<String>,
    pub family_name_en: Option<String>,
    pub national_id: Option<String>,
    pub iqama_number: Option<String>,
    pub passport_number: Option<String>,
    pub iban: Option<String>,
    pub nationality: Option<String>,
    pub gender: Option<Gender>,
    pub birth_date: Option<RecordedDate>,
    pub mobile: Option<String>,
    pub hire_date: Option<CivilDate>,
    pub legal_entity_id: Option<Uuid>,
    pub org_unit_id: Option<Uuid>,
    pub position_id: Option<Uuid>,
    pub manager_id: Option<Uuid>,
    /// T-0249.
    pub business_unit_id: Option<Uuid>,
    /// T-0249.
    pub grade_id: Option<Uuid>,
    /// Left out = the person is finished without a contract.
    pub contract: Option<EmployeeDraftContract>,
}

/// Full replace of a draft's content.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeDraftUpdate {
    /// The version the change is based on; 409 `version` DRAFT_CHANGED when somebody saved meanwhile.
    pub version: i32,
    pub data: EmployeeDraftData,
}

/// Makes the employee from the draft.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeDraftFinish {
    /// The version that was read; 409 `version` DRAFT_CHANGED when somebody saved meanwhile.
    pub version: i32,
}

/// A draft with its content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeDraft {
    pub id: Uuid,
    pub version: i32,
    /// Who started it; null when that user has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub created_by: Option<EmployeeRef>,
    pub created_at: Timestamp,
    /// When it was last saved.
    pub updated_at: Timestamp,
    /// When it ends unless somebody saves it again (30 days after the last save).
    pub expires_at: Timestamp,
    pub data: EmployeeDraftData,
}

/// A draft in the list: enough to recognise the person, no identity number and no pay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeDraftItem {
    pub id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_code: Option<String>,
    /// First and family name as far as entered.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub created_by: Option<EmployeeRef>,
    pub updated_at: Timestamp,
    pub expires_at: Timestamp,
}

/// The open drafts of the company, last saved first (at most 100).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeDraftList {
    pub items: Vec<EmployeeDraftItem>,
}

/// Needs `people.employee.write`.
pub async fn list(ctx: &Ctx<'_>) -> Result<EmployeeDraftList, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let rows = sqlx::query(
        concat!(
            "SELECT id, version, created_by_membership_id, payload_enc, created_at, updated_at, expires_at \
             FROM employee_drafts WHERE tenant_id = $1 AND ",
            live!(),
            " ORDER BY updated_at DESC, id DESC LIMIT $2"
        ),
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(MAX_OPEN)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list employee drafts"))?;
    let mut drafts = Vec::with_capacity(rows.len());
    for row in &rows {
        drafts.push(open(&mut tx, ctx.keyring, row).await?);
    }
    let people = creators(&mut tx, &drafts).await?;
    tx.commit().await?;
    let items = drafts
        .into_iter()
        .map(|draft| {
            let created_by = people.get(&draft.created_by).cloned();
            let data = draft.data;
            EmployeeDraftItem {
                id: draft.id,
                employee_code: filled(&data.employee_code),
                name_ar: short_name(&data.first_name_ar, &data.family_name_ar),
                name_en: short_name(&data.first_name_en, &data.family_name_en),
                created_by,
                updated_at: draft.updated_at,
                expires_at: draft.expires_at,
            }
        })
        .collect();
    Ok(EmployeeDraftList { items })
}

/// T-0264 S4 (invitation tracker): every live draft with its content, last saved first (at most
/// [`MAX_OPEN`]), in the caller's transaction; he checked `people.employee.write`.
pub(crate) async fn live_people(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
) -> Result<Vec<(Uuid, EmployeeDraftData)>, AppError> {
    let rows = sqlx::query(
        concat!(
            "SELECT id, version, created_by_membership_id, payload_enc, created_at, updated_at, expires_at \
             FROM employee_drafts WHERE tenant_id = $1 AND ",
            live!(),
            " ORDER BY updated_at DESC, id DESC LIMIT $2"
        ),
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(MAX_OPEN)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list live employee drafts"))?;
    let mut people = Vec::with_capacity(rows.len());
    for row in &rows {
        let draft = open(tx, keyring, row).await?;
        people.push((draft.id, draft.data));
    }
    Ok(people)
}

/// Needs `people.employee.write`. 404 for an unknown or ended draft.
pub async fn get(ctx: &Ctx<'_>, id: Uuid) -> Result<EmployeeDraft, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let draft = find(&mut tx, ctx.keyring, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let view = present(&mut tx, draft).await?;
    tx.commit().await?;
    Ok(view)
}

/// Needs `people.employee.write`. 409 LIMIT_REACHED at [`MAX_OPEN`] open drafts. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    data: &EmployeeDraftData,
) -> Result<EmployeeDraft, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let payload = encode(data)?;
    let open_now: i64 = sqlx::query_scalar(concat!(
        "SELECT count(*) FROM employee_drafts WHERE tenant_id = $1 AND ",
        live!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("count employee drafts"))?;
    if open_now >= MAX_OPEN {
        return Err(conflict(
            "drafts",
            "LIMIT_REACHED",
            "The company already has the maximum number of unfinished people.",
        ));
    }
    let (id, now): (Uuid, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO employee_drafts (tenant_id, created_by_membership_id) VALUES ($1, $2) \
         RETURNING id, created_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ctx.caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("create employee draft", &[]))?;
    let sealed = PAYLOAD
        .seal_opt(ctx.keyring, &mut tx, id, Some(&payload))
        .await?;
    sqlx::query("UPDATE employee_drafts SET payload_enc = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(sealed)
        .execute(&mut *tx)
        .await
        .map_err(write_failed("write employee draft", &[]))?;
    ensure_schedule(&mut tx, now).await?;
    let fields = changed_fields(&EmployeeDraftData::default(), data)?;
    let after = json!({ "fields": fields });
    record(&mut tx, ctx, meta, DRAFT_CREATE, id, after).await?;
    let draft = find(&mut tx, ctx.keyring, id)
        .await?
        .ok_or_else(AppError::internal)?;
    let view = present(&mut tx, draft).await?;
    tx.commit().await?;
    Ok(view)
}

/// Replaces the content and starts the 30 days again. Needs `people.employee.write`. Audited when
/// something changes.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &EmployeeDraftUpdate,
) -> Result<EmployeeDraft, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let before = lock(&mut tx, ctx.keyring, id, input.version).await?;
    // Reads show the identity numbers and the IBAN masked (s818-1, q818-1): a mask sent back unchanged keeps the
    // stored value.
    let given = &input.data;
    let data = EmployeeDraftData {
        national_id: unmask(&given.national_id, before.data.national_id.as_deref()),
        iqama_number: unmask(&given.iqama_number, before.data.iqama_number.as_deref()),
        passport_number: unmask(
            &given.passport_number,
            before.data.passport_number.as_deref(),
        ),
        iban: unmask(&given.iban, before.data.iban.as_deref()),
        ..given.clone()
    };
    let payload = encode(&data)?;
    let sealed = PAYLOAD
        .seal_opt(ctx.keyring, &mut tx, id, Some(&payload))
        .await?;
    sqlx::query(
        "UPDATE employee_drafts SET payload_enc = $3, version = version + 1, \
           expires_at = now() + make_interval(days => $4) WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(sealed)
    .bind(KEEP_DAYS)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("write employee draft", &[]))?;
    let fields = changed_fields(&before.data, &data)?;
    if !fields.is_empty() {
        let after = json!({ "fields": fields });
        record(&mut tx, ctx, meta, DRAFT_UPDATE, id, after).await?;
    }
    let after = find(&mut tx, ctx.keyring, id)
        .await?
        .ok_or_else(AppError::internal)?;
    let view = present(&mut tx, after).await?;
    tx.commit().await?;
    Ok(view)
}

/// Deletes the draft for good. Needs `people.employee.write`. Audited.
pub async fn discard(ctx: &Ctx<'_>, meta: &RequestMeta, id: Uuid) -> Result<(), AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    lock_live(&mut tx, id).await?;
    crate::prehire::discard_in(&mut tx, ctx, meta, id).await?;
    if !delete(&mut tx, id).await? {
        return Err(AppError::not_found());
    }
    record(&mut tx, ctx, meta, DRAFT_DISCARD, id, json!({})).await?;
    tx.commit().await?;
    Ok(())
}

/// Makes the employee, and his first contract when one is filled in, and deletes the draft, all or
/// nothing. Needs `people.employee.write`. 400 names every field that is missing (REQUIRED) or wrong;
/// those of the contract begin with `contract.`. The other refusals are those of creating an employee.
/// 409 `space` JOINED while a new hire has joined the draft's pre-hire space: his file is published
/// (`prehire::review::publish`, which asks HR about his sign-in) or his invitation cancelled first.
pub async fn finish(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &EmployeeDraftFinish,
) -> Result<Employee, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let draft = lock(&mut tx, ctx.keyring, id, input.version).await?;
    crate::prehire::refuse_joined(&mut tx, id).await?;
    let employee = employee_from(&mut tx, ctx, meta, &draft.data).await?;
    crate::prehire::hire_in(&mut tx, ctx, meta, id, employee.id).await?;
    end_finished(&mut tx, ctx, meta, id, employee.id).await?;
    tx.commit().await?;
    Ok(employee)
}

/// T-0264 S2: the content of draft `id` under its row lock, for a publish that finishes it; 404 when
/// it is gone or ended, 409 `version` DRAFT_CHANGED for another version.
pub(crate) async fn lock_data(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    id: Uuid,
    version: i32,
) -> Result<EmployeeDraftData, AppError> {
    Ok(lock(tx, keyring, id, version).await?.data)
}

/// T-0264 S2: the content and version of live draft `id` (HR's review shows it beside the
/// submission). 404 when it is gone or ended.
pub(crate) async fn data_of(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    id: Uuid,
) -> Result<(i32, EmployeeDraftData), AppError> {
    let draft = find(tx, keyring, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    Ok((draft.version, draft.data))
}

/// The employee, and his first contract when one is filled in, from `data`: the checks of
/// [`finish`] (400 names every missing or wrong field).
pub(crate) async fn employee_from(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    data: &EmployeeDraftData,
) -> Result<Employee, AppError> {
    let (employee, contract) = complete(data)?;
    let employee = employees::create_in(tx, ctx, meta, &employee).await?;
    if let Some(contract) = &contract {
        contracts::create_in(tx, ctx, meta, employee.id, contract).await?;
    }
    Ok(employee)
}

/// The draft became `employee_id`: deleted and recorded. Its pre-hire space was hired just before.
pub(crate) async fn end_finished(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    employee_id: Uuid,
) -> Result<(), AppError> {
    delete(tx, id).await?;
    let after = json!({ "employee_id": employee_id });
    record(tx, ctx, meta, DRAFT_FINISH, id, after).await
}

// --- the job ----------------------------------------------------------------------------------------

/// Deletes the ended drafts of the transaction's company; how many. A second run finds none.
pub async fn clean(tx: &mut TenantTx) -> Result<usize, AppError> {
    let ended: Vec<Uuid> = sqlx::query_scalar(concat!(
        "DELETE FROM employee_drafts WHERE tenant_id = $1 AND NOT ",
        live!(),
        " RETURNING id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("delete ended employee drafts"))?;
    for id in &ended {
        let event = AuditEvent {
            action: DRAFT_EXPIRE,
            entity_type: ENTITY_TYPE,
            entity_id: Some(*id),
            before: None,
            after: None,
        };
        audit::record(tx, &Actor::System, &RequestMeta::default(), event).await?;
    }
    Ok(ended.len())
}

/// Registers the company's schedule if it does not exist yet (in the caller's transaction).
async fn ensure_schedule(tx: &mut TenantTx, now: DateTime<Utc>) -> Result<(), AppError> {
    if jobs::schedule_exists(tx, &SCHEDULE).await? {
        return Ok(());
    }
    let spec = ScheduleSpec {
        name: SCHEDULE,
        kind: CLEAN_JOB,
        payload: json!({}),
        cron: CronSchedule::saudi(CRON)?,
        retry: Retry::UpTo(3),
    };
    jobs::upsert_schedule(tx, &spec, now).await?;
    Ok(())
}

/// The [`CLEAN_JOB`] handler.
#[derive(Debug, Clone, Copy, Default)]
pub struct CleanHandler;

impl JobHandler for CleanHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            let mut tx = job.begin().await?;
            let deleted = clean(&mut tx).await.map_err(|error| {
                tracing::error!(code = ?error.code, "employee drafts job failed");
                JobFailure::retry("employee drafts job failed")
            })?;
            tx.commit().await?;
            tracing::info!(deleted, "employee drafts job done");
            Ok(())
        })
    }
}

// --- content ----------------------------------------------------------------------------------------

fn encode(data: &EmployeeDraftData) -> Result<String, AppError> {
    let payload = serde_json::to_string(data).map_err(|_| AppError::internal())?;
    if payload.len() > MAX_BYTES {
        return Err(AppError::validation(vec![field_error("data", "TOO_LONG")]));
    }
    Ok(payload)
}

/// The names of the fields that differ (the contract counts as one, the step of the form not at all).
fn changed_fields(
    before: &EmployeeDraftData,
    after: &EmployeeDraftData,
) -> Result<BTreeSet<String>, AppError> {
    let object = |data: &EmployeeDraftData| match serde_json::to_value(data) {
        Ok(Value::Object(object)) => Ok(object),
        _ => Err(AppError::internal()),
    };
    let (before, after) = (object(before)?, object(after)?);
    Ok(after
        .into_iter()
        .filter(|(field, value)| field != "step" && before.get(field) != Some(value))
        .map(|(field, _)| field)
        .collect())
}

/// The complete inputs, or every field that is missing or wrong at once.
fn complete(data: &EmployeeDraftData) -> Result<(EmployeeInput, Option<ContractInput>), AppError> {
    let mut problems: Vec<FieldError> = Vec::new();
    let employee = match employee_input(data) {
        Ok(input) => {
            problems.extend(refusals(employees::validate(&input).map(|_| ()))?);
            Some(input)
        }
        Err(missing) => {
            problems.extend(missing);
            None
        }
    };
    let mut contract = None;
    if let Some(entered) = &data.contract {
        let found = match contract_input(entered) {
            Ok(input) => {
                let found = refusals(contracts::validate(&input))?;
                contract = Some(input);
                found
            }
            Err(missing) => missing,
        };
        problems.extend(found.into_iter().map(|problem| FieldError {
            field: format!("contract.{}", problem.field),
            code: problem.code,
        }));
    }
    match employee {
        Some(employee) if problems.is_empty() => Ok((employee, contract)),
        _ => Err(AppError::validation(problems)),
    }
}

/// The field errors of a refused validation; another error stays one.
fn refusals(result: Result<(), AppError>) -> Result<Vec<FieldError>, AppError> {
    match result {
        Ok(()) => Ok(Vec::new()),
        Err(error) if error.code == kernel::ErrorCode::ValidationFailed => Ok(error.details),
        Err(error) => Err(error),
    }
}

/// Collects REQUIRED for every empty field.
#[derive(Default)]
struct Required(Vec<FieldError>);

impl Required {
    fn of<T: Clone>(&mut self, field: &str, value: &Option<T>) -> Option<T> {
        if value.is_none() {
            self.0.push(field_error(field, "REQUIRED"));
        }
        value.clone()
    }

    /// An empty text is a missing one.
    fn text(&mut self, field: &str, value: &Option<String>) -> Option<String> {
        self.of(field, &filled(value))
    }
}

pub(crate) fn filled(value: &Option<String>) -> Option<String> {
    value.clone().filter(|text| !text.trim().is_empty())
}

pub(crate) fn short_name(first: &Option<String>, family: &Option<String>) -> Option<String> {
    let parts: Vec<String> = [filled(first), filled(family)]
        .into_iter()
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn employee_input(data: &EmployeeDraftData) -> Result<EmployeeInput, Vec<FieldError>> {
    let mut required = Required::default();
    let code = required.text("employee_code", &data.employee_code);
    let first_ar = required.text("first_name_ar", &data.first_name_ar);
    let family_ar = required.text("family_name_ar", &data.family_name_ar);
    let first_en = required.text("first_name_en", &data.first_name_en);
    let family_en = required.text("family_name_en", &data.family_name_en);
    let nationality = required.text("nationality", &data.nationality);
    let gender = required.of("gender", &data.gender);
    let hire_date = required.of("hire_date", &data.hire_date);
    let legal_entity_id = required.of("legal_entity_id", &data.legal_entity_id);
    let (
        Some(employee_code),
        Some(first_name_ar),
        Some(family_name_ar),
        Some(first_name_en),
        Some(family_name_en),
        Some(nationality),
        Some(gender),
        Some(hire_date),
        Some(legal_entity_id),
    ) = (
        code,
        first_ar,
        family_ar,
        first_en,
        family_en,
        nationality,
        gender,
        hire_date,
        legal_entity_id,
    )
    else {
        return Err(required.0);
    };
    Ok(EmployeeInput {
        employee_code,
        first_name_ar,
        second_name_ar: filled(&data.second_name_ar),
        third_name_ar: filled(&data.third_name_ar),
        family_name_ar,
        first_name_en,
        second_name_en: filled(&data.second_name_en),
        third_name_en: filled(&data.third_name_en),
        family_name_en,
        national_id: filled(&data.national_id),
        iqama_number: filled(&data.iqama_number),
        passport_number: filled(&data.passport_number),
        iban: filled(&data.iban),
        nationality,
        gender,
        birth_date: data.birth_date,
        mobile: filled(&data.mobile),
        hire_date,
        legal_entity_id,
        org_unit_id: Some(data.org_unit_id),
        position_id: Some(data.position_id),
        manager_id: Some(data.manager_id),
        work_location_id: None,
        business_unit_id: Some(data.business_unit_id),
        grade_id: Some(data.grade_id),
    })
}

fn contract_input(data: &EmployeeDraftContract) -> Result<ContractInput, Vec<FieldError>> {
    let mut required = Required::default();
    let contract_type = required.of("contract_type", &data.contract_type);
    let start_date = required.of("start_date", &data.start_date);
    let weekly_hours = required.of("weekly_hours", &data.weekly_hours);
    let basic_salary = required.of("basic_salary", &data.basic_salary);
    let (Some(contract_type), Some(start_date), Some(weekly_hours), Some(basic_salary)) =
        (contract_type, start_date, weekly_hours, basic_salary)
    else {
        return Err(required.0);
    };
    Ok(ContractInput {
        contract_type,
        start_date,
        end_date: data.end_date,
        probation_end_date: data.probation_end_date,
        weekly_hours,
        basic_salary,
        housing_allowance: data.housing_allowance.unwrap_or(Money::ZERO),
        other_allowances: data.other_allowances.unwrap_or(Money::ZERO),
        employment_kind: None,
        work_days_per_week: None,
        eos_applies: None,
    })
}

// --- rows -------------------------------------------------------------------------------------------

struct Draft {
    id: Uuid,
    version: i32,
    created_by: Uuid,
    created_at: Timestamp,
    updated_at: Timestamp,
    expires_at: Timestamp,
    data: EmployeeDraftData,
}

async fn find(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    id: Uuid,
) -> Result<Option<Draft>, AppError> {
    let row = sqlx::query(
        concat!(
            "SELECT id, version, created_by_membership_id, payload_enc, created_at, updated_at, expires_at \
             FROM employee_drafts WHERE tenant_id = $1 AND id = $2 AND ",
            live!()
        ),
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find employee draft"))?;
    match row {
        Some(row) => Ok(Some(open(tx, keyring, &row).await?)),
        None => Ok(None),
    }
}

/// The draft under its row lock; 404 when it is gone or ended, 409 DRAFT_CHANGED for another version.
async fn lock(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    id: Uuid,
    version: i32,
) -> Result<Draft, AppError> {
    sqlx::query("SELECT id FROM employee_drafts WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("lock employee draft"))?
        .ok_or_else(AppError::not_found)?;
    let draft = find(tx, keyring, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if draft.version != version {
        return Err(conflict(
            "version",
            "DRAFT_CHANGED",
            "Somebody saved this person meanwhile; load it again.",
        ));
    }
    Ok(draft)
}

/// 404 unless draft `id` is live (T-0264: the pre-hire space hangs on it).
pub(crate) async fn ensure_live(tx: &mut TenantTx, id: Uuid) -> Result<(), AppError> {
    live_id(tx, id, false).await
}

/// [`ensure_live`] under the draft's row lock.
pub(crate) async fn lock_live(tx: &mut TenantTx, id: Uuid) -> Result<(), AppError> {
    live_id(tx, id, true).await
}

async fn live_id(tx: &mut TenantTx, id: Uuid, lock: bool) -> Result<(), AppError> {
    const LIVE: &str = concat!(
        "SELECT id FROM employee_drafts WHERE tenant_id = $1 AND id = $2 AND ",
        live!()
    );
    const LIVE_LOCKED: &str = concat!(
        "SELECT id FROM employee_drafts WHERE tenant_id = $1 AND id = $2 AND ",
        live!(),
        " FOR UPDATE OF employee_drafts"
    );
    let query = if lock {
        sqlx::query_scalar::<_, Uuid>(LIVE_LOCKED)
    } else {
        sqlx::query_scalar::<_, Uuid>(LIVE)
    };
    query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find live employee draft"))?
        .ok_or_else(AppError::not_found)?;
    Ok(())
}

/// Both callers locked the draft as live in this transaction first; the pre-hire space is closed or hired
/// just before, so the live condition is not asked again here (it would no longer hold for a draft past its
/// 30 days that only its space kept).
async fn delete(tx: &mut TenantTx, id: Uuid) -> Result<bool, AppError> {
    let deleted = sqlx::query("DELETE FROM employee_drafts WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(write_failed("delete employee draft", &[]))?;
    Ok(deleted.rows_affected() > 0)
}

/// The row without its content, and the ciphertext of it.
fn decode(row: &sqlx::postgres::PgRow) -> Result<(Draft, Option<Vec<u8>>), sqlx::Error> {
    let at = |column: &str| -> Result<Timestamp, sqlx::Error> {
        let instant: DateTime<Utc> = row.try_get(column)?;
        Ok(Timestamp::from(instant))
    };
    let draft = Draft {
        id: row.try_get("id")?,
        version: row.try_get("version")?,
        created_by: row.try_get("created_by_membership_id")?,
        created_at: at("created_at")?,
        updated_at: at("updated_at")?,
        expires_at: at("expires_at")?,
        data: EmployeeDraftData::default(),
    };
    Ok((draft, row.try_get("payload_enc")?))
}

async fn open(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    row: &sqlx::postgres::PgRow,
) -> Result<Draft, AppError> {
    let (mut draft, sealed) = decode(row).map_err(query_failed("decode employee draft"))?;
    let payload = PAYLOAD
        .open_opt(keyring, tx, draft.id, sealed.as_deref())
        .await?
        .ok_or_else(AppError::internal)?;
    draft.data = serde_json::from_str(&payload).map_err(|_| {
        // The parser's message may quote the content.
        tracing::error!("a stored employee draft does not parse");
        AppError::internal()
    })?;
    Ok(draft)
}

async fn creators(
    tx: &mut TenantTx,
    drafts: &[Draft],
) -> Result<HashMap<Uuid, EmployeeRef>, AppError> {
    let ids: Vec<Uuid> = drafts.iter().map(|draft| draft.created_by).collect();
    crate::insights::refs_by_employee_or_membership(tx, &ids).await
}

async fn present(tx: &mut TenantTx, draft: Draft) -> Result<EmployeeDraft, AppError> {
    let people = creators(tx, std::slice::from_ref(&draft)).await?;
    Ok(EmployeeDraft {
        id: draft.id,
        version: draft.version,
        created_by: people.get(&draft.created_by).cloned(),
        created_at: draft.created_at,
        updated_at: draft.updated_at,
        expires_at: draft.expires_at,
        // Masked to their last 4 on every read (T-0116 s818-1, q818-1).
        data: EmployeeDraftData {
            national_id: draft.data.national_id.as_deref().map(mask),
            iqama_number: draft.data.iqama_number.as_deref().map(mask),
            passport_number: draft.data.passport_number.as_deref().map(mask),
            iban: draft.data.iban.as_deref().map(mask),
            ..draft.data
        },
    })
}

async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    after: Value,
) -> Result<(), AppError> {
    let event = AuditEvent {
        action,
        entity_type: ENTITY_TYPE,
        entity_id: Some(id),
        before: None,
        after: Some(after),
    };
    let actor = Actor::from_principal(&ctx.caller.principal);
    audit::record(tx, &actor, meta, event).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> EmployeeDraftData {
        EmployeeDraftData {
            employee_code: Some("E-1".into()),
            first_name_ar: Some("موظف".into()),
            family_name_ar: Some("تجريبي".into()),
            first_name_en: Some("Synthetic".into()),
            family_name_en: Some("Employee".into()),
            nationality: Some("SAU".into()),
            gender: Some(Gender::Male),
            hire_date: CivilDate::from_ymd(2026, 12, 1),
            legal_entity_id: Some(Uuid::from_u128(1)),
            ..EmployeeDraftData::default()
        }
    }

    fn codes(error: AppError) -> Vec<(String, String)> {
        error
            .details
            .into_iter()
            .map(|detail| (detail.field, detail.code))
            .collect()
    }

    fn problem(field: &str, code: &str) -> (String, String) {
        (field.to_owned(), code.to_owned())
    }

    #[test]
    fn every_missing_field_is_named_at_once() {
        let data = EmployeeDraftData {
            employee_code: Some("  ".into()),
            gender: None,
            contract: Some(EmployeeDraftContract::default()),
            ..full()
        };
        assert_eq!(
            codes(complete(&data).unwrap_err()),
            [
                problem("employee_code", "REQUIRED"),
                problem("gender", "REQUIRED"),
                problem("contract.contract_type", "REQUIRED"),
                problem("contract.start_date", "REQUIRED"),
                problem("contract.weekly_hours", "REQUIRED"),
                problem("contract.basic_salary", "REQUIRED"),
            ]
        );
    }

    #[test]
    fn wrong_values_of_both_parts_are_named_at_once() {
        let data = EmployeeDraftData {
            national_id: Some("12".into()),
            contract: Some(EmployeeDraftContract {
                contract_type: Some(ContractType::Fixed),
                start_date: CivilDate::from_ymd(2026, 12, 1),
                weekly_hours: Some(48),
                basic_salary: Some(Money::from_halalas(500_000)),
                ..EmployeeDraftContract::default()
            }),
            ..full()
        };
        assert_eq!(
            codes(complete(&data).unwrap_err()),
            [
                problem("national_id", "INVALID_FORMAT"),
                problem("contract.end_date", "REQUIRED"),
            ]
        );
    }

    #[test]
    fn a_person_without_a_contract_can_be_finished() {
        let (employee, contract) = complete(&full()).unwrap();
        assert_eq!(employee.employee_code, "E-1");
        assert_eq!(contract, None);
    }

    #[test]
    fn the_audit_names_fields_only() {
        let mut after = full();
        after.iban = Some("SA0380000000608010167519".into());
        after.step = Some("bank".into());
        let fields = changed_fields(&full(), &after).unwrap();
        assert_eq!(fields.into_iter().collect::<Vec<_>>(), ["iban"]);
    }

    #[test]
    fn a_huge_content_is_refused() {
        let data = EmployeeDraftData {
            first_name_en: Some("x".repeat(MAX_BYTES)),
            ..full()
        };
        assert_eq!(
            codes(encode(&data).unwrap_err()),
            [problem("data", "TOO_LONG")]
        );
    }
}
