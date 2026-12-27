//! Identity documents of an employee (number sealed + blind index) and the company-wide expiry
//! list (documents of ACTIVE employees that expire within N days or have already expired).

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, PageInfo, PageRequest, RecordedDate, Timestamp};
use secrets::Keyring;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{
    Check, compact_upper, date_parts, decode_cursor, encode_cursor, field_error,
    is_document_number, page_of, query_failed, recorded, today, write_failed,
};
use crate::crypto::{self, DOCUMENT_NUMBER};
use crate::employees::{ensure_exists, full_name};
use crate::payroll_details::mask;
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const DOCUMENT_CREATE: Action = Action::new("people.identity_document.create");
pub const DOCUMENT_UPDATE: Action = Action::new("people.identity_document.update");
pub const DOCUMENT_DELETE: Action = Action::new("people.identity_document.delete");
const ENTITY_TYPE: &str = "identity_document";
/// Default and maximum window of the expiry list.
pub const DEFAULT_EXPIRY_WINDOW_DAYS: u32 = 60;
pub const MAX_EXPIRY_WINDOW_DAYS: u32 = 365;

macro_rules! columns {
    () => {
        "id, employee_id, document_type, number_enc, issue_date, issue_date_hijri, expiry_date, \
         expiry_date_hijri, issue_place, created_at, updated_at"
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DocumentType {
    NationalId,
    Iqama,
    Passport,
    BorderNumber,
    WorkPermit,
    DrivingLicense,
    HealthCertificate,
    Other,
}

const DOCUMENT_TYPES: [DocumentType; 8] = [
    DocumentType::NationalId,
    DocumentType::Iqama,
    DocumentType::Passport,
    DocumentType::BorderNumber,
    DocumentType::WorkPermit,
    DocumentType::DrivingLicense,
    DocumentType::HealthCertificate,
    DocumentType::Other,
];

impl DocumentType {
    pub fn db_value(self) -> &'static str {
        match self {
            DocumentType::NationalId => "NATIONAL_ID",
            DocumentType::Iqama => "IQAMA",
            DocumentType::Passport => "PASSPORT",
            DocumentType::BorderNumber => "BORDER_NUMBER",
            DocumentType::WorkPermit => "WORK_PERMIT",
            DocumentType::DrivingLicense => "DRIVING_LICENSE",
            DocumentType::HealthCertificate => "HEALTH_CERTIFICATE",
            DocumentType::Other => "OTHER",
        }
    }

    pub fn from_db(value: &str) -> Result<Self, sqlx::Error> {
        DOCUMENT_TYPES
            .into_iter()
            .find(|kind| kind.db_value() == value)
            .ok_or_else(|| sqlx::Error::Decode("unknown document type".into()))
    }
}

/// The writable fields of an identity document (create and full replace).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct IdentityDocumentInput {
    pub document_type: DocumentType,
    /// 1–30 letters, digits or `-` (stored upper case, encrypted). On update, the masked number of a read sent back
    /// unchanged keeps the stored one (T-0116 q818-1).
    pub number: String,
    pub issue_date: Option<RecordedDate>,
    pub expiry_date: Option<RecordedDate>,
    /// 1–100 characters.
    pub issue_place: Option<String>,
}

/// An identity document (number masked to its last 4 for the reader, T-0116 q818-1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct IdentityDocument {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub document_type: DocumentType,
    /// Masked: `*` for every character but the last 4. The whole number:
    /// `POST /v1/people/employees/{id}/documents/{document_id}/reveal` (own right, audited).
    pub number: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub issue_date: Option<RecordedDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub expiry_date: Option<RecordedDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub issue_place: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// An employee's documents, by expiry (soonest first, no expiry last).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct IdentityDocumentList {
    pub items: Vec<IdentityDocument>,
}

/// A document in the expiry list (no number).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExpiringDocument {
    pub document_id: Uuid,
    pub employee_id: Uuid,
    pub employee_code: String,
    pub employee_full_name_ar: String,
    pub employee_full_name_en: String,
    pub document_type: DocumentType,
    pub expiry_date: RecordedDate,
    /// Days from today (Asia/Riyadh) to the expiry date; negative = already expired.
    pub days_left: i32,
}

/// A page of the expiry list, soonest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExpiringDocumentPage {
    pub items: Vec<ExpiringDocument>,
    pub page: PageInfo,
}

/// Needs `people.employee.read`. 404 when the employee is not one of the company's.
pub async fn list(ctx: &Ctx<'_>, employee_id: Uuid) -> Result<IdentityDocumentList, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_READ).await?;
    ensure_exists(&mut tx, employee_id).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        " FROM identity_documents WHERE tenant_id = $1 AND employee_id = $2 \
         ORDER BY expiry_date NULLS LAST, id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list identity documents"))?;
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        items.push(to_document(&mut tx, ctx.keyring, row).await?.masked());
    }
    tx.commit().await?;
    Ok(IdentityDocumentList { items })
}

/// Needs `people.employee.write`. Audited (type and dates only, never the number).
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &IdentityDocumentInput,
) -> Result<IdentityDocument, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    let input = validate(input)?;
    ensure_exists(&mut tx, employee_id).await?;
    let document = insert(&mut tx, ctx.keyring, employee_id, &input).await?;
    record(
        &mut tx,
        ctx,
        meta,
        DOCUMENT_CREATE,
        &document,
        None,
        Some(snapshot(&document)),
    )
    .await?;
    tx.commit().await?;
    Ok(document.masked())
}

pub(crate) async fn insert(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    employee_id: Uuid,
    input: &Validated,
) -> Result<IdentityDocument, AppError> {
    let keyring = crypto::keyring(keyring)?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO identity_documents (tenant_id, employee_id, document_type, issue_date, issue_date_hijri, \
           expiry_date, expiry_date_hijri, issue_place) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(input.document_type.db_value())
    .bind(input.issue_date.0)
    .bind(&input.issue_date.1)
    .bind(input.expiry_date.0)
    .bind(&input.expiry_date.1)
    .bind(&input.issue_place)
    .fetch_one(&mut **tx)
    .await
    .map_err(write_failed("create identity document", &[]))?;
    write_number(tx, keyring, id, &input.number).await?;
    find(tx, Some(keyring), employee_id, id)
        .await?
        .ok_or_else(AppError::internal)
}

/// Replaces every writable field. Needs `people.employee.write`. Audited when something changes.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    id: Uuid,
    input: &IdentityDocumentInput,
) -> Result<IdentityDocument, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    let keyring = crypto::keyring(ctx.keyring)?;
    let before = find(&mut tx, Some(keyring), employee_id, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    // Reads show the number masked (q818-1): the mask sent back unchanged keeps the stored number, before any check
    // of its format.
    let input = validate(&IdentityDocumentInput {
        number: if input.number.trim() == mask(&before.number) {
            before.number.clone()
        } else {
            input.number.clone()
        },
        ..input.clone()
    })?;
    sqlx::query(
        "UPDATE identity_documents SET document_type = $3, issue_date = $4, issue_date_hijri = $5, \
           expiry_date = $6, expiry_date_hijri = $7, issue_place = $8 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.document_type.db_value())
    .bind(input.issue_date.0)
    .bind(&input.issue_date.1)
    .bind(input.expiry_date.0)
    .bind(&input.expiry_date.1)
    .bind(&input.issue_place)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("update identity document", &[]))?;
    write_number(&mut tx, keyring, id, &input.number).await?;
    let after = find(&mut tx, Some(keyring), employee_id, id)
        .await?
        .ok_or_else(AppError::internal)?;
    let mut after_value = snapshot(&after);
    if before.number != after.number
        && let Some(object) = after_value.as_object_mut()
    {
        object.insert("number_changed".to_owned(), serde_json::Value::Bool(true));
    }
    let before_value = snapshot(&before);
    if before_value != after_value {
        record(
            &mut tx,
            ctx,
            meta,
            DOCUMENT_UPDATE,
            &after,
            Some(before_value),
            Some(after_value),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(after.masked())
}

/// The whole number of document `id` of `employee_id` (server side only: every read masks it); `None` when it is
/// not one of his.
pub(crate) async fn stored_number(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    employee_id: Uuid,
    id: Uuid,
) -> Result<Option<(DocumentType, String)>, AppError> {
    Ok(find(tx, keyring, employee_id, id)
        .await?
        .map(|document| (document.document_type, document.number)))
}

/// Needs `people.employee.write`. Audited.
pub async fn delete(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    id: Uuid,
) -> Result<(), AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    let before = find(&mut tx, ctx.keyring, employee_id, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    sqlx::query("DELETE FROM identity_documents WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(write_failed("delete identity document", &[]))?;
    record(
        &mut tx,
        ctx,
        meta,
        DOCUMENT_DELETE,
        &before,
        Some(snapshot(&before)),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Documents of ACTIVE employees whose expiry date is before today + `within_days` (1–365,
/// default 60), including already expired ones, soonest first. Needs `people.employee.read`.
pub async fn expiring(
    ctx: &Ctx<'_>,
    within_days: Option<u32>,
    page: &PageRequest,
) -> Result<ExpiringDocumentPage, AppError> {
    let within_days = within_days.unwrap_or(DEFAULT_EXPIRY_WINDOW_DAYS);
    if !(1..=MAX_EXPIRY_WINDOW_DAYS).contains(&within_days) {
        return Err(AppError::validation(vec![field_error(
            "within_days",
            "OUT_OF_RANGE",
        )]));
    }
    let after = page
        .cursor
        .as_deref()
        .map(decode_cursor)
        .transpose()?
        .map(|(key, id)| {
            NaiveDate::parse_from_str(&key, "%Y%m%d")
                .map(|date| (date, id))
                .map_err(|_| AppError::validation(vec![field_error("cursor", "INVALID_VALUE")]))
        })
        .transpose()?;
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_READ).await?;
    let today = today(&mut tx).await?;
    let rows = sqlx::query(
        "SELECT d.id, d.employee_id, d.document_type, d.expiry_date, d.expiry_date_hijri, \
           e.employee_code, e.first_name_ar, e.second_name_ar, e.third_name_ar, e.family_name_ar, \
           e.first_name_en, e.second_name_en, e.third_name_en, e.family_name_en \
         FROM identity_documents d \
         JOIN employees e ON e.tenant_id = d.tenant_id AND e.id = d.employee_id \
         WHERE d.tenant_id = $1 AND e.status = 'ACTIVE' AND d.expiry_date IS NOT NULL \
           AND d.expiry_date <= $2::date + $3::integer \
           AND ($4::date IS NULL OR (d.expiry_date, d.id) > ($4, $5)) \
         ORDER BY d.expiry_date, d.id LIMIT $6",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(today)
    .bind(i32::try_from(within_days).unwrap_or(60))
    .bind(after.map(|(date, _)| date))
    .bind(after.map(|(_, id)| id))
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list expiring documents"))?;
    tx.commit().await?;
    let items = rows
        .iter()
        .map(|row| to_expiring(row, today))
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read expiring document"))?;
    let (items, page) = page_of(items, page.limit, |last| {
        encode_cursor(
            &last
                .expiry_date
                .civil_date()
                .as_naive()
                .format("%Y%m%d")
                .to_string(),
            last.document_id,
        )
    })?;
    Ok(ExpiringDocumentPage { items, page })
}

pub(crate) struct Validated {
    pub document_type: DocumentType,
    pub number: String,
    pub issue_date: (Option<NaiveDate>, Option<String>),
    pub expiry_date: (Option<NaiveDate>, Option<String>),
    pub issue_place: Option<String>,
}

pub(crate) fn validate(input: &IdentityDocumentInput) -> Result<Validated, AppError> {
    let mut check = Check::default();
    let issue_date = date_parts(input.issue_date.as_ref());
    let expiry_date = date_parts(input.expiry_date.as_ref());
    if let (Some(issue), Some(expiry)) = (issue_date.0, expiry_date.0)
        && expiry < issue
    {
        check.fail("expiry_date", "BEFORE_ISSUE_DATE");
    }
    let validated = Validated {
        document_type: input.document_type,
        number: check.format("number", &input.number, compact_upper, is_document_number),
        issue_date,
        expiry_date,
        issue_place: check.opt_text("issue_place", &input.issue_place, 100),
    };
    check.finish()?;
    Ok(validated)
}

async fn write_number(
    tx: &mut TenantTx,
    keyring: &Keyring,
    id: Uuid,
    number: &str,
) -> Result<(), AppError> {
    let (ciphertext, index) = DOCUMENT_NUMBER.seal(keyring, tx, id, number).await?;
    sqlx::query("UPDATE identity_documents SET number_enc = $3, number_bidx = $4 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(ciphertext)
        .bind(index)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("write document number"))?;
    Ok(())
}

async fn find(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    employee_id: Uuid,
    id: Uuid,
) -> Result<Option<IdentityDocument>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        " FROM identity_documents WHERE tenant_id = $1 AND employee_id = $2 AND id = $3"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find identity document"))?;
    match row {
        Some(row) => Ok(Some(to_document(tx, keyring, &row).await?)),
        None => Ok(None),
    }
}

impl IdentityDocument {
    /// The document as a reader gets it: the number masked to its last 4 (T-0116 q818-1).
    fn masked(self) -> Self {
        Self {
            number: mask(&self.number),
            ..self
        }
    }
}

async fn to_document(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    row: &sqlx::postgres::PgRow,
) -> Result<IdentityDocument, AppError> {
    let read = || -> Result<(IdentityDocument, Option<Vec<u8>>), sqlx::Error> {
        let document_type: String = row.try_get("document_type")?;
        let created_at: DateTime<Utc> = row.try_get("created_at")?;
        let updated_at: DateTime<Utc> = row.try_get("updated_at")?;
        Ok((
            IdentityDocument {
                id: row.try_get("id")?,
                employee_id: row.try_get("employee_id")?,
                document_type: DocumentType::from_db(&document_type)?,
                number: String::new(),
                issue_date: recorded(row.try_get("issue_date")?, row.try_get("issue_date_hijri")?)?,
                expiry_date: recorded(
                    row.try_get("expiry_date")?,
                    row.try_get("expiry_date_hijri")?,
                )?,
                issue_place: row.try_get("issue_place")?,
                created_at: Timestamp::from(created_at),
                updated_at: Timestamp::from(updated_at),
            },
            row.try_get("number_enc")?,
        ))
    };
    let (mut document, number_enc) = read().map_err(query_failed("read identity document"))?;
    document.number = DOCUMENT_NUMBER
        .open_opt(keyring, tx, document.id, number_enc.as_deref())
        .await?
        .unwrap_or_default();
    Ok(document)
}

pub(crate) fn to_expiring(
    row: &sqlx::postgres::PgRow,
    today: NaiveDate,
) -> Result<ExpiringDocument, sqlx::Error> {
    let document_type: String = row.try_get("document_type")?;
    let expiry_date = recorded(
        row.try_get("expiry_date")?,
        row.try_get("expiry_date_hijri")?,
    )?
    .ok_or_else(|| sqlx::Error::Decode("expiry date missing".into()))?;
    let names = |columns: [&str; 4]| -> Result<String, sqlx::Error> {
        let mut parts: Vec<Option<String>> = Vec::with_capacity(4);
        for column in columns {
            parts.push(row.try_get(column)?);
        }
        Ok(full_name([
            parts[0].as_deref(),
            parts[1].as_deref(),
            parts[2].as_deref(),
            parts[3].as_deref(),
        ]))
    };
    let days_left = (expiry_date.civil_date().as_naive() - today).num_days();
    Ok(ExpiringDocument {
        document_id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        employee_code: row.try_get("employee_code")?,
        employee_full_name_ar: names([
            "first_name_ar",
            "second_name_ar",
            "third_name_ar",
            "family_name_ar",
        ])?,
        employee_full_name_en: names([
            "first_name_en",
            "second_name_en",
            "third_name_en",
            "family_name_en",
        ])?,
        document_type: DocumentType::from_db(&document_type)?,
        expiry_date,
        days_left: i32::try_from(days_left).unwrap_or(i32::MAX),
    })
}

/// Audited values: type, dates, place — never the number.
fn snapshot(document: &IdentityDocument) -> serde_json::Value {
    serde_json::json!({
        "employee_id": document.employee_id,
        "document_type": document.document_type,
        "issue_date": document.issue_date,
        "expiry_date": document.expiry_date,
        "issue_place": document.issue_place,
    })
}

async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    document: &IdentityDocument,
    before: Option<serde_json::Value>,
    after: Option<serde_json::Value>,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: ENTITY_TYPE,
            entity_id: Some(document.id),
            before,
            after,
        },
    )
    .await?;
    Ok(())
}
