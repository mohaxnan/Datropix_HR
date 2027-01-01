//! Legal entities (establishments) of the company: government fields #1–7 + national address
//! (migration 0008, knowledge/gov-integrations.md §8). Create, read, list, replace. No delete:
//! an entity is deactivated (`status = INACTIVE`) because employees and payroll will reference it.
//!
//! The payroll IBAN is field-encrypted (ADR-0013): reads expose only `payroll_iban_last4`. It is
//! written by its own door [`set_payroll_iban`] (T-0116 q788-2, with the tenant keyring) and opened
//! on the server side only, for the WPS bank file header (`[BANK-ACC]`, [`payroll_iban`]).
//!
//! Validation repeats the table CHECKs so a client gets field errors, never a 500.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::{Database, DbError, TenantTx};
use kernel::{AppError, CivilDate, ErrorCode, PageInfo, PageRequest, Timestamp};
use secrets::{ColumnRef, FieldRef, Keyring};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::{COMPANY_READ, COMPANY_UPDATE, cursor, field_error, query_failed};

pub const LEGAL_ENTITY_CREATE: Action = Action::new("tenancy.legal_entity.create");
pub const LEGAL_ENTITY_UPDATE: Action = Action::new("tenancy.legal_entity.update");
pub const LEGAL_ENTITY_PAYROLL_IBAN_UPDATE: Action =
    Action::new("tenancy.legal_entity.payroll_iban.update");
const ENTITY_TYPE: &str = "legal_entity";

/// Status of a legal entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LegalEntityStatus {
    Active,
    Inactive,
}

impl LegalEntityStatus {
    fn db_value(self) -> &'static str {
        match self {
            LegalEntityStatus::Active => "active",
            LegalEntityStatus::Inactive => "inactive",
        }
    }
}

/// The writable fields of a legal entity (create and full replace). Optional identifiers may be
/// omitted or null; an empty string is invalid.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LegalEntityInput {
    /// 1–200 characters.
    pub name_ar: String,
    /// 1–200 characters.
    pub name_en: String,
    pub status: LegalEntityStatus,
    /// Unified National Number (700): 10 digits starting with 7. Unique within the company.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^7[0-9]{9}$"))]
    pub unified_number: Option<String>,
    /// Commercial registration number (legacy), 1–20 digits.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[0-9]{1,20}$"))]
    pub cr_number: Option<String>,
    /// Date of the latest annual CR confirmation.
    pub cr_confirmed_on: Option<CivilDate>,
    /// MHRSD labor office code, 1–10 digits. Given together with `mhrsd_sequence`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[0-9]{1,10}$"))]
    pub mhrsd_office_code: Option<String>,
    /// MHRSD establishment sequence, 1–20 digits. Given together with `mhrsd_office_code`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[0-9]{1,20}$"))]
    pub mhrsd_sequence: Option<String>,
    /// GOSI establishment registration number.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[0-9A-Za-z-]{1,30}$"))]
    pub gosi_registration_no: Option<String>,
    /// Muqeem / MOI establishment number.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[0-9A-Za-z-]{1,30}$"))]
    pub muqeem_establishment_no: Option<String>,
    /// SARIE id of the payroll bank.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[0-9A-Z]{1,12}$"))]
    pub payroll_bank_sarie_id: Option<String>,
    /// National address: building number, 4 digits.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[0-9]{4}$"))]
    pub address_building_no: Option<String>,
    /// 1–200 characters.
    pub address_street: Option<String>,
    /// 1–200 characters.
    pub address_district: Option<String>,
    /// 1–100 characters.
    pub address_city: Option<String>,
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[0-9]{5}$"))]
    pub address_postal_code: Option<String>,
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[0-9]{4}$"))]
    pub address_additional_no: Option<String>,
    /// Short national address, e.g. `ABCD1234`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Z]{4}[0-9]{4}$"))]
    pub address_short: Option<String>,
    /// T-0244 S8: the establishment's usual working day in hours, 1–8 (Labor Law Art. 98; part-time = fewer than
    /// half of it, Art. 2). Omitted: 8 on create, unchanged on replace.
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 8))]
    #[serde(default)]
    pub usual_daily_hours: Option<i16>,
    /// T-0244 S9: the establishment's id at its payroll bank (WPS header `[ESTB-ID]`), 1–24 letters and digits.
    /// Omitted: unchanged on replace; null clears it.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>, pattern = r"^[0-9A-Za-z]{1,24}$"))]
    #[serde(default, deserialize_with = "present")]
    pub bank_establishment_id: Option<Option<String>>,
}

/// With `default`, tells a missing key (`None`) from a present one (`Some`, its value or null).
fn present<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    <Option<T> as serde::Deserialize>::deserialize(deserializer).map(Some)
}

/// A legal entity as returned by the API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LegalEntity {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    pub status: LegalEntityStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub unified_number: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub cr_number: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub cr_confirmed_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub mhrsd_office_code: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub mhrsd_sequence: Option<String>,
    /// Display form `<office>-<sequence>` (read-only).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub mhrsd_establishment_no: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gosi_registration_no: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub muqeem_establishment_no: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payroll_bank_sarie_id: Option<String>,
    /// Last 4 characters of the payroll IBAN (read-only; the IBAN itself is never returned).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payroll_iban_last4: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub address_building_no: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub address_street: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub address_district: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub address_city: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub address_postal_code: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub address_additional_no: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub address_short: Option<String>,
    /// T-0244 S8. Always sent (not required in the contract so that older clients and mocks stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub usual_daily_hours: i16,
    /// T-0244 S9: WPS `[ESTB-ID]`; null when not recorded. Always sent (see `usual_daily_hours`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub bank_establishment_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A page of legal entities (oldest first).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LegalEntityPage {
    pub items: Vec<LegalEntity>,
    pub page: PageInfo,
}

macro_rules! columns {
    () => {
        "id, name_ar, name_en, status, unified_number, cr_number, cr_confirmed_on, mhrsd_office_code, \
         mhrsd_sequence, mhrsd_establishment_no, gosi_registration_no, muqeem_establishment_no, \
         payroll_bank_sarie_id, payroll_iban_last4, address_building_no, address_street, address_district, \
         address_city, address_postal_code, address_additional_no, address_short, usual_daily_hours, \
         bank_establishment_id, created_at, updated_at"
    };
}

/// (id, Arabic name, English name) of every legal entity of the transaction's tenant, for other
/// modules that show an entity next to their own data (Today board headcount, card T-0119). No
/// permission check: the caller checks its own.
pub async fn names(tx: &mut TenantTx) -> Result<Vec<(Uuid, String, String)>, AppError> {
    sqlx::query_as(
        "SELECT id, name_ar, name_en FROM legal_entities WHERE tenant_id = $1 ORDER BY name_en, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list legal entity names"))
}

/// (Arabic name, English name, GOSI registration number) of one legal entity; `None` for an unknown one. No permission
/// check: the names are for every reader of a run, the number only for a holder of [`COMPANY_READ`], as in [`list`].
pub async fn gosi_registration(
    tx: &mut TenantTx,
    id: Uuid,
) -> Result<Option<(String, String, Option<String>)>, AppError> {
    sqlx::query_as(
        "SELECT name_ar, name_en, gosi_registration_no FROM legal_entities WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the GOSI registration of a legal entity"))
}

/// id, name_en, MHRSD establishment number, SARIE id of the payroll bank, establishment id at that bank.
type HeaderRow = (Uuid, String, Option<String>, Option<String>, Option<String>);

/// What a payroll bank file needs to know about one legal entity (card T-0121): English name, MHRSD
/// establishment number (`<office>-<sequence>`), the SARIE id of the payroll bank and the establishment's id at
/// that bank (T-0244 S9). `None` for an unknown entity. No permission check: the caller checks its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayrollHeader {
    pub id: Uuid,
    pub name_en: String,
    pub mhrsd_establishment_no: Option<String>,
    pub payroll_bank_sarie_id: Option<String>,
    pub bank_establishment_id: Option<String>,
}

pub async fn payroll_header(
    tx: &mut TenantTx,
    id: Uuid,
) -> Result<Option<PayrollHeader>, AppError> {
    let row: Option<HeaderRow> = sqlx::query_as(
        "SELECT id, name_en, mhrsd_establishment_no, payroll_bank_sarie_id, bank_establishment_id \
         FROM legal_entities WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read legal entity payroll header"))?;
    Ok(row.map(
        |(id, name_en, mhrsd_establishment_no, payroll_bank_sarie_id, bank_establishment_id)| {
            PayrollHeader {
                id,
                name_en,
                mhrsd_establishment_no,
                payroll_bank_sarie_id,
                bank_establishment_id,
            }
        },
    ))
}

/// Needs `platform.company.read`.
pub async fn list(
    database: &Database,
    caller: &Caller<'_>,
    page: &PageRequest,
) -> Result<LegalEntityPage, AppError> {
    let after = page.cursor.as_deref().map(cursor::decode).transpose()?;
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, COMPANY_READ).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        " FROM legal_entities WHERE tenant_id = $1 \
           AND ($2::timestamptz IS NULL OR (created_at, id) > ($2, $3)) \
         ORDER BY created_at, id LIMIT $4"
    ))
    .bind(caller.principal.tenant.tenant_id.as_uuid())
    .bind(after.map(|(at, _)| at))
    .bind(after.map(|(_, id)| id))
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list legal entities"))?;
    tx.commit().await?;

    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let has_more = rows.len() > limit;
    let items = rows
        .iter()
        .take(limit)
        .map(to_entity)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read legal entity"))?;
    let page = match items.last() {
        Some(last) if has_more => {
            PageInfo::more(cursor::encode(last.created_at.as_datetime(), last.id)).map_err(
                |_| {
                    tracing::error!("legal entity cursor is not URL-safe");
                    AppError::internal()
                },
            )?
        }
        _ => PageInfo::last(),
    };
    Ok(LegalEntityPage { items, page })
}

/// Needs `platform.company.read`. 404 when the id is not one of the tenant's entities.
pub async fn get(
    database: &Database,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<LegalEntity, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, COMPANY_READ).await?;
    let entity = find(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::not_found)?;
    tx.commit().await?;
    Ok(entity)
}

/// Needs `platform.company.update`. Audited (`tenancy.legal_entity.create`).
pub async fn create(
    database: &Database,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &LegalEntityInput,
) -> Result<LegalEntity, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, COMPANY_UPDATE).await?;
    let input = validate(input)?;
    let row = bind_input(
        sqlx::query(concat!(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en, status, unified_number, cr_number, \
             cr_confirmed_on, mhrsd_office_code, mhrsd_sequence, gosi_registration_no, muqeem_establishment_no, \
             payroll_bank_sarie_id, address_building_no, address_street, address_district, address_city, \
             address_postal_code, address_additional_no, address_short, usual_daily_hours, bank_establishment_id) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, \
                     COALESCE($20, 8), CASE WHEN $21 THEN $22 END) \
             RETURNING ",
            columns!()
        ))
        .bind(tx.tenant().tenant_id.as_uuid()),
        &input,
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed)?;
    let entity = to_entity(&row).map_err(query_failed("read legal entity"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LEGAL_ENTITY_CREATE,
            entity_type: ENTITY_TYPE,
            entity_id: Some(entity.id),
            before: None,
            after: Some(snapshot(&entity)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(entity)
}

/// Replaces every writable field. Needs `platform.company.update`. Audited with the changed fields
/// (`tenancy.legal_entity.update`). 404 when the id is not one of the tenant's entities.
pub async fn update(
    database: &Database,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &LegalEntityInput,
) -> Result<LegalEntity, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, COMPANY_UPDATE).await?;
    let input = validate(input)?;
    let before = find(&mut tx, id, true)
        .await?
        .ok_or_else(AppError::not_found)?;
    let row = bind_input(
        sqlx::query(concat!(
            "UPDATE legal_entities SET name_ar = $3, name_en = $4, status = $5, unified_number = $6, \
             cr_number = $7, cr_confirmed_on = $8, mhrsd_office_code = $9, mhrsd_sequence = $10, \
             gosi_registration_no = $11, muqeem_establishment_no = $12, payroll_bank_sarie_id = $13, \
             address_building_no = $14, address_street = $15, address_district = $16, address_city = $17, \
             address_postal_code = $18, address_additional_no = $19, address_short = $20, \
             usual_daily_hours = COALESCE($21, usual_daily_hours), \
             bank_establishment_id = CASE WHEN $22 THEN $23 ELSE bank_establishment_id END \
             WHERE tenant_id = $1 AND id = $2 RETURNING ",
            columns!()
        ))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id),
        &input,
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed)?;
    let after = to_entity(&row).map_err(query_failed("read legal entity"))?;
    if snapshot(&before) != snapshot(&after) {
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: LEGAL_ENTITY_UPDATE,
                entity_type: ENTITY_TYPE,
                entity_id: Some(id),
                before: Some(snapshot(&before)),
                after: Some(snapshot(&after)),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(after)
}

/// The payroll IBAN of a legal entity (T-0116 q788-2): the establishment's account the Saudi WPS bank file debits
/// (`[BANK-ACC]`). Field-encrypted (ADR-0013); reads show only `payroll_iban_last4`.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollIbanInput {
    /// A Saudi IBAN: `SA` then 22 digits, spaces allowed on input, with valid check digits (400 INVALID_FORMAT).
    /// null clears it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    #[serde(deserialize_with = "required_nullable")]
    pub payroll_iban: Option<String>,
}

impl std::fmt::Debug for PayrollIbanInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PayrollIbanInput").finish_non_exhaustive()
    }
}

/// With `deserialize_with` a missing key is an error; its value may still be `null`.
fn required_nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    serde::Deserialize::deserialize(deserializer)
}

const PAYROLL_IBAN: SealedColumn = SealedColumn {
    table: "legal_entities",
    enc: "payroll_iban_enc",
    bidx: "payroll_iban_bidx",
};

/// The sealed column pair of the payroll IBAN.
struct SealedColumn {
    table: &'static str,
    enc: &'static str,
    bidx: &'static str,
}

impl SealedColumn {
    fn field<'a>(&self, row: &'a Uuid) -> FieldRef<'a> {
        FieldRef {
            table: self.table,
            column: self.enc,
            row: row.as_bytes(),
        }
    }
}

/// The IBAN without spaces, upper case, if it is a Saudi IBAN with valid check digits.
fn saudi_iban(value: &str) -> Option<String> {
    let compact: String = value
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase();
    kernel::iban::is_saudi_with_checksum(&compact).then_some(compact)
}

fn keyring_of(keyring: Option<&Keyring>) -> Result<&Keyring, AppError> {
    keyring.ok_or_else(|| {
        tracing::error!("field encryption is not configured (SECRETS_KEK)");
        AppError::internal()
    })
}

/// Records (or clears, with null) the payroll IBAN of a legal entity. Needs `platform.company.update`. 404 unknown
/// entity; 400 `payroll_iban` INVALID_FORMAT. Audited as `tenancy.legal_entity.payroll_iban.update` with whether an
/// IBAN was recorded before and after, never the number.
pub async fn set_payroll_iban(
    database: &Database,
    caller: &Caller<'_>,
    keyring: Option<&Keyring>,
    meta: &RequestMeta,
    id: Uuid,
    input: &PayrollIbanInput,
) -> Result<LegalEntity, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, COMPANY_UPDATE).await?;
    let iban = match input.payroll_iban.as_deref() {
        None => None,
        Some(value) => Some(saudi_iban(value).ok_or_else(|| {
            AppError::validation(vec![field_error("payroll_iban", "INVALID_FORMAT")])
        })?),
    };
    let before = find(&mut tx, id, true)
        .await?
        .ok_or_else(AppError::not_found)?;
    let sealed = match iban.as_deref() {
        None => None,
        Some(iban) => {
            let keyring = keyring_of(keyring)?;
            let ciphertext = keyring
                .seal_field(&mut tx, PAYROLL_IBAN.field(&id), iban.as_bytes())
                .await?;
            let index = keyring
                .blind_index(
                    &mut tx,
                    ColumnRef {
                        table: PAYROLL_IBAN.table,
                        column: PAYROLL_IBAN.bidx,
                    },
                    iban.as_bytes(),
                )
                .await?;
            let version = secrets::cipher::key_version(&ciphertext)
                .ok()
                .and_then(|version| i32::try_from(version).ok())
                .ok_or_else(AppError::internal)?;
            Some((
                ciphertext,
                index.mac.to_vec(),
                iban[20..].to_owned(),
                version,
            ))
        }
    };
    let (ciphertext, index, last4, version) = match sealed {
        Some((ciphertext, index, last4, version)) => {
            (Some(ciphertext), Some(index), Some(last4), Some(version))
        }
        None => (None, None, None, None),
    };
    let row = sqlx::query(concat!(
        "UPDATE legal_entities SET payroll_iban_enc = $3, payroll_iban_bidx = $4, payroll_iban_last4 = $5, \
         payroll_iban_key_version = $6 WHERE tenant_id = $1 AND id = $2 RETURNING ",
        columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(ciphertext)
    .bind(index)
    .bind(last4)
    .bind(version)
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed)?;
    let after = to_entity(&row).map_err(query_failed("read legal entity"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LEGAL_ENTITY_PAYROLL_IBAN_UPDATE,
            entity_type: ENTITY_TYPE,
            entity_id: Some(id),
            before: Some(json!({ "account_recorded": before.payroll_iban_last4.is_some() })),
            after: Some(json!({ "account_recorded": iban.is_some() })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// The payroll IBAN of legal entity `id`, opened for the bank file (`None` when none is recorded or the entity is
/// unknown). No permission check: the caller checks its own (the WPS export, `payroll.run.export`). Never log it.
pub async fn payroll_iban(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    id: Uuid,
) -> Result<Option<String>, AppError> {
    let sealed: Option<Option<Vec<u8>>> = sqlx::query_scalar(
        "SELECT payroll_iban_enc FROM legal_entities WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read legal entity payroll iban"))?;
    let Some(ciphertext) = sealed.flatten() else {
        return Ok(None);
    };
    let plaintext = keyring_of(keyring)?
        .open_field(tx, PAYROLL_IBAN.field(&id), &ciphertext)
        .await?;
    String::from_utf8(plaintext.to_vec())
        .map(Some)
        .map_err(|_| {
            tracing::error!("decrypted payroll iban is not UTF-8");
            AppError::internal()
        })
}

async fn find(
    tx: &mut TenantTx,
    id: Uuid,
    for_update: bool,
) -> Result<Option<LegalEntity>, AppError> {
    let query = if for_update {
        sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM legal_entities WHERE tenant_id = $1 AND id = $2 FOR UPDATE"
        ))
    } else {
        sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM legal_entities WHERE tenant_id = $1 AND id = $2"
        ))
    };
    let row = query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find legal entity"))?;
    row.as_ref()
        .map(to_entity)
        .transpose()
        .map_err(query_failed("read legal entity"))
}

/// The audited values: every field except the row id and the DB-set timestamps.
fn snapshot(entity: &LegalEntity) -> serde_json::Value {
    let mut value = serde_json::to_value(entity).unwrap_or_default();
    if let Some(object) = value.as_object_mut() {
        for key in ["id", "created_at", "updated_at"] {
            object.remove(key);
        }
    }
    value
}

/// A unique-key clash (same UNN twice in one company) is a 409 on `unified_number`; any other
/// failure is logged by SQLSTATE and is a server error.
fn write_failed(error: sqlx::Error) -> AppError {
    let error = DbError::from(error);
    if error.sqlstate().as_deref() == Some("23505") {
        return AppError {
            code: ErrorCode::Conflict,
            message: "A legal entity with this unified number already exists.".to_owned(),
            details: vec![field_error("unified_number", "DUPLICATE")],
        };
    }
    tracing::error!(
        sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
        "legal entity write failed"
    );
    AppError::from(error)
}

type PgQuery<'q> = sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>;

fn bind_input<'q>(query: PgQuery<'q>, input: &'q Validated) -> PgQuery<'q> {
    query
        .bind(&input.name_ar)
        .bind(&input.name_en)
        .bind(input.status.db_value())
        .bind(&input.unified_number)
        .bind(&input.cr_number)
        .bind(input.cr_confirmed_on)
        .bind(&input.mhrsd_office_code)
        .bind(&input.mhrsd_sequence)
        .bind(&input.gosi_registration_no)
        .bind(&input.muqeem_establishment_no)
        .bind(&input.payroll_bank_sarie_id)
        .bind(&input.address_building_no)
        .bind(&input.address_street)
        .bind(&input.address_district)
        .bind(&input.address_city)
        .bind(&input.address_postal_code)
        .bind(&input.address_additional_no)
        .bind(&input.address_short)
        .bind(input.usual_daily_hours)
        .bind(input.bank_establishment_id.is_some())
        .bind(input.bank_establishment_id.clone().flatten())
}

fn to_entity(row: &sqlx::postgres::PgRow) -> Result<LegalEntity, sqlx::Error> {
    let status: String = row.try_get("status")?;
    let cr_confirmed_on: Option<NaiveDate> = row.try_get("cr_confirmed_on")?;
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    let updated_at: DateTime<Utc> = row.try_get("updated_at")?;
    Ok(LegalEntity {
        id: row.try_get("id")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        status: if status == "inactive" {
            LegalEntityStatus::Inactive
        } else {
            LegalEntityStatus::Active
        },
        unified_number: row.try_get("unified_number")?,
        cr_number: row.try_get("cr_number")?,
        cr_confirmed_on: cr_confirmed_on.map(CivilDate::from_naive),
        mhrsd_office_code: row.try_get("mhrsd_office_code")?,
        mhrsd_sequence: row.try_get("mhrsd_sequence")?,
        mhrsd_establishment_no: row.try_get("mhrsd_establishment_no")?,
        gosi_registration_no: row.try_get("gosi_registration_no")?,
        muqeem_establishment_no: row.try_get("muqeem_establishment_no")?,
        payroll_bank_sarie_id: row.try_get("payroll_bank_sarie_id")?,
        payroll_iban_last4: row.try_get("payroll_iban_last4")?,
        address_building_no: row.try_get("address_building_no")?,
        address_street: row.try_get("address_street")?,
        address_district: row.try_get("address_district")?,
        address_city: row.try_get("address_city")?,
        address_postal_code: row.try_get("address_postal_code")?,
        address_additional_no: row.try_get("address_additional_no")?,
        address_short: row.try_get("address_short")?,
        usual_daily_hours: row.try_get("usual_daily_hours")?,
        bank_establishment_id: row.try_get("bank_establishment_id")?,
        created_at: Timestamp::from(created_at),
        updated_at: Timestamp::from(updated_at),
    })
}

// --- validation -------------------------------------------------------------------------------------

/// Input after validation: names trimmed, the date as a DB date.
#[derive(Debug)]
struct Validated {
    name_ar: String,
    name_en: String,
    status: LegalEntityStatus,
    unified_number: Option<String>,
    cr_number: Option<String>,
    cr_confirmed_on: Option<NaiveDate>,
    mhrsd_office_code: Option<String>,
    mhrsd_sequence: Option<String>,
    gosi_registration_no: Option<String>,
    muqeem_establishment_no: Option<String>,
    payroll_bank_sarie_id: Option<String>,
    address_building_no: Option<String>,
    address_street: Option<String>,
    address_district: Option<String>,
    address_city: Option<String>,
    address_postal_code: Option<String>,
    address_additional_no: Option<String>,
    address_short: Option<String>,
    usual_daily_hours: Option<i16>,
    /// `None` = keep (replace) / none (create); `Some(None)` = clear.
    bank_establishment_id: Option<Option<String>>,
}

#[derive(Clone, Copy)]
enum Rule {
    /// `chars` from/to, not blank, no control characters.
    Text(usize, usize),
    /// Only digits, length from/to.
    Digits(usize, usize),
    /// `[0-9A-Za-z-]`, length 1–30.
    Registration,
    /// `[0-9A-Z]`, length 1–12.
    Sarie,
    /// `7` + 9 digits.
    Unified,
    /// 4 upper-case letters + 4 digits.
    ShortAddress,
    /// `[0-9A-Za-z]`, length 1–24.
    BankEstablishment,
}

fn rule_ok(rule: Rule, value: &str) -> bool {
    let len = value.chars().count();
    let all = |f: fn(u8) -> bool| value.bytes().all(f);
    match rule {
        Rule::Text(min, max) => {
            (min..=max).contains(&len)
                && !value.trim().is_empty()
                && !value.chars().any(char::is_control)
        }
        Rule::Digits(min, max) => (min..=max).contains(&len) && all(|b| b.is_ascii_digit()),
        Rule::Registration => {
            (1..=30).contains(&len) && all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }
        Rule::Sarie => {
            (1..=12).contains(&len) && all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
        }
        Rule::Unified => len == 10 && value.starts_with('7') && all(|b| b.is_ascii_digit()),
        Rule::BankEstablishment => (1..=24).contains(&len) && all(|b| b.is_ascii_alphanumeric()),
        Rule::ShortAddress => {
            let bytes = value.as_bytes();
            bytes.len() == 8
                && bytes[..4].iter().all(u8::is_ascii_uppercase)
                && bytes[4..].iter().all(u8::is_ascii_digit)
        }
    }
}

fn validate(input: &LegalEntityInput) -> Result<Validated, AppError> {
    let mut problems = Vec::new();
    let mut required = |field: &str, value: &str| {
        let value = value.trim();
        if !rule_ok(Rule::Text(1, 200), value) {
            problems.push(field_error(field, "INVALID_VALUE"));
        }
        value.to_owned()
    };
    let name_ar = required("name_ar", &input.name_ar);
    let name_en = required("name_en", &input.name_en);
    let mut optional = |field: &str, value: &Option<String>, rule: Rule| {
        if let Some(value) = value
            && !rule_ok(rule, value)
        {
            problems.push(field_error(field, "INVALID_VALUE"));
        }
        value.clone()
    };
    let validated = Validated {
        name_ar,
        name_en,
        status: input.status,
        unified_number: optional("unified_number", &input.unified_number, Rule::Unified),
        cr_number: optional("cr_number", &input.cr_number, Rule::Digits(1, 20)),
        cr_confirmed_on: input.cr_confirmed_on.map(|date| date.as_naive()),
        mhrsd_office_code: optional(
            "mhrsd_office_code",
            &input.mhrsd_office_code,
            Rule::Digits(1, 10),
        ),
        mhrsd_sequence: optional("mhrsd_sequence", &input.mhrsd_sequence, Rule::Digits(1, 20)),
        gosi_registration_no: optional(
            "gosi_registration_no",
            &input.gosi_registration_no,
            Rule::Registration,
        ),
        muqeem_establishment_no: optional(
            "muqeem_establishment_no",
            &input.muqeem_establishment_no,
            Rule::Registration,
        ),
        payroll_bank_sarie_id: optional(
            "payroll_bank_sarie_id",
            &input.payroll_bank_sarie_id,
            Rule::Sarie,
        ),
        address_building_no: optional(
            "address_building_no",
            &input.address_building_no,
            Rule::Digits(4, 4),
        ),
        address_street: optional("address_street", &input.address_street, Rule::Text(1, 200)),
        address_district: optional(
            "address_district",
            &input.address_district,
            Rule::Text(1, 200),
        ),
        address_city: optional("address_city", &input.address_city, Rule::Text(1, 100)),
        address_postal_code: optional(
            "address_postal_code",
            &input.address_postal_code,
            Rule::Digits(5, 5),
        ),
        address_additional_no: optional(
            "address_additional_no",
            &input.address_additional_no,
            Rule::Digits(4, 4),
        ),
        address_short: optional("address_short", &input.address_short, Rule::ShortAddress),
        usual_daily_hours: input.usual_daily_hours,
        bank_establishment_id: input
            .bank_establishment_id
            .as_ref()
            .map(|value| optional("bank_establishment_id", value, Rule::BankEstablishment)),
    };
    if validated
        .usual_daily_hours
        .is_some_and(|hours| !(1..=8).contains(&hours))
    {
        problems.push(field_error("usual_daily_hours", "INVALID_VALUE"));
    }
    if validated.mhrsd_office_code.is_some() != validated.mhrsd_sequence.is_some() {
        problems.push(field_error("mhrsd_sequence", "BOTH_OR_NONE"));
    }
    if problems.is_empty() {
        Ok(validated)
    } else {
        Err(AppError::validation(problems))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_payroll_iban_is_saudi_with_check_digits() {
        // Synthetic number with valid check digits (ISO 13616 example layout).
        assert_eq!(
            saudi_iban("sa03 8000 0000 6080 1016 7519").as_deref(),
            Some("SA0380000000608010167519")
        );
        assert_eq!(saudi_iban("SA0380000000608010167518"), None);
        assert_eq!(saudi_iban("GB82WEST12345698765432"), None);
        assert_eq!(saudi_iban("SA03800000006080101675"), None);
    }

    pub(crate) fn input() -> LegalEntityInput {
        LegalEntityInput {
            name_ar: "شركة تجريبية".into(),
            name_en: "Synthetic Trading Co.".into(),
            status: LegalEntityStatus::Active,
            unified_number: Some("7000000001".into()),
            cr_number: Some("1010000001".into()),
            cr_confirmed_on: CivilDate::from_ymd(2026, 3, 1),
            mhrsd_office_code: Some("10".into()),
            mhrsd_sequence: Some("123456".into()),
            gosi_registration_no: Some("500000001".into()),
            muqeem_establishment_no: None,
            payroll_bank_sarie_id: Some("RJHI".into()),
            address_building_no: Some("1234".into()),
            address_street: Some("Synthetic Street".into()),
            address_district: Some("Synthetic District".into()),
            address_city: Some("Riyadh".into()),
            address_postal_code: Some("12345".into()),
            address_additional_no: Some("5678".into()),
            address_short: Some("ABCD1234".into()),
            usual_daily_hours: None,
            bank_establishment_id: None,
        }
    }

    #[test]
    fn a_complete_entity_is_valid() {
        let valid = validate(&input()).unwrap();
        assert_eq!(valid.name_en, "Synthetic Trading Co.");
    }

    #[test]
    fn every_bad_field_is_named_and_no_value_is_echoed() {
        let bad = LegalEntityInput {
            name_ar: "  ".into(),
            name_en: "x".repeat(201),
            unified_number: Some("6000000001".into()),
            cr_number: Some("".into()),
            mhrsd_office_code: Some("10".into()),
            mhrsd_sequence: None,
            gosi_registration_no: Some("has space".into()),
            payroll_bank_sarie_id: Some("rjhi".into()),
            address_building_no: Some("123".into()),
            address_city: Some("a\u{0007}".into()),
            address_postal_code: Some("1234a".into()),
            address_short: Some("abcd1234".into()),
            ..input()
        };
        let error = validate(&bad).unwrap_err();
        let fields: Vec<&str> = error.details.iter().map(|d| d.field.as_str()).collect();
        assert_eq!(
            fields,
            [
                "name_ar",
                "name_en",
                "unified_number",
                "cr_number",
                "gosi_registration_no",
                "payroll_bank_sarie_id",
                "address_building_no",
                "address_city",
                "address_postal_code",
                "address_short",
                "mhrsd_sequence",
            ]
        );
        assert!(!format!("{error:?}").contains("6000000001"));
    }

    #[test]
    fn the_usual_day_and_the_bank_id_are_checked() {
        let bad = LegalEntityInput {
            usual_daily_hours: Some(9),
            bank_establishment_id: Some(Some("has space".into())),
            ..input()
        };
        let error = validate(&bad).unwrap_err();
        let fields: Vec<&str> = error.details.iter().map(|d| d.field.as_str()).collect();
        assert_eq!(fields, ["bank_establishment_id", "usual_daily_hours"]);
        let good = LegalEntityInput {
            usual_daily_hours: Some(6),
            bank_establishment_id: Some(Some("EST0001".into())),
            ..input()
        };
        let valid = validate(&good).unwrap();
        assert_eq!(valid.usual_daily_hours, Some(6));
        assert_eq!(valid.bank_establishment_id, Some(Some("EST0001".into())));
        assert_eq!(validate(&input()).unwrap().bank_establishment_id, None);
    }

    #[test]
    fn names_are_trimmed() {
        let spaced = LegalEntityInput {
            name_ar: "  اسم  ".into(),
            ..input()
        };
        assert_eq!(validate(&spaced).unwrap().name_ar, "اسم");
    }
}
