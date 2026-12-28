//! Whom to call when something happens to an employee (T-0200). Another person's data: name and
//! phones are field-encrypted; only with `people.personal.*`; every opening is audited.

use audit::RequestMeta;
use db::TenantTx;
use kernel::AppError;
use secrets::Keyring;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{
    Check, compact_upper, conflict, db_text, is_mobile, query_failed, write_failed,
};
use crate::crypto::SealedText;
use crate::employees::{ensure_exists, lock};
use crate::personal::{self, Section, Touch, changed};
use crate::{Ctx, PERSONAL_READ, PERSONAL_WRITE};

/// Emergency contacts of one employee.
pub const MAX_CONTACTS: i64 = 5;

const fn column(column: &'static str) -> SealedText {
    SealedText {
        table: "employee_emergency_contacts",
        column,
    }
}
const NAME: SealedText = column("name_enc");
const PHONE: SealedText = column("phone_enc");
const SECOND_PHONE: SealedText = column("second_phone_enc");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EmergencyRelationship {
    Spouse,
    Parent,
    Sibling,
    Child,
    Relative,
    Friend,
    Other,
}

db_text!(EmergencyRelationship {
    Spouse => "SPOUSE",
    Parent => "PARENT",
    Sibling => "SIBLING",
    Child => "CHILD",
    Relative => "RELATIVE",
    Friend => "FRIEND",
    Other => "OTHER",
});

/// The writable fields of an emergency contact (create and full replace).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmergencyContactInput {
    /// 1–200 characters.
    pub name: String,
    pub relationship: EmergencyRelationship,
    /// 8–15 digits, optionally starting with `+`.
    pub phone: String,
    pub second_phone: Option<String>,
    /// 1 = call first, 5 = last.
    pub call_order: i32,
}

/// An emergency contact (decrypted for the reader).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmergencyContact {
    pub id: Uuid,
    pub name: String,
    pub relationship: EmergencyRelationship,
    pub phone: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub second_phone: Option<String>,
    pub call_order: i32,
}

/// An employee's emergency contacts in the order to call them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmergencyContactList {
    pub items: Vec<EmergencyContact>,
}

/// Needs `people.personal.read`. 404 for an unknown employee. The opening is audited.
pub async fn list(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
) -> Result<EmergencyContactList, AppError> {
    let mut tx = ctx.begin(PERSONAL_READ).await?;
    ensure_exists(&mut tx, employee_id).await?;
    let items = read(&mut tx, ctx.keyring, employee_id, None).await?;
    let touch = Touch::view(Section::Emergency);
    personal::record(&mut tx, ctx, meta, employee_id, touch).await?;
    tx.commit().await?;
    Ok(EmergencyContactList { items })
}

/// Needs `people.personal.write`. 409 LIMIT_REACHED at [`MAX_CONTACTS`]. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &EmergencyContactInput,
) -> Result<EmergencyContact, AppError> {
    let mut tx = ctx.begin(PERSONAL_WRITE).await?;
    let contact = create_in(&mut tx, ctx, meta, employee_id, input).await?;
    tx.commit().await?;
    Ok(contact)
}

/// [`create`] in the caller's transaction, after his check of `people.personal.write` (T-0264 S2: publishing a new hire's file).
pub(crate) async fn create_in(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &EmergencyContactInput,
) -> Result<EmergencyContact, AppError> {
    let input = validate(input)?;
    lock(tx, employee_id).await?;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM employee_emergency_contacts WHERE tenant_id = $1 AND employee_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count emergency contacts"))?;
    if count >= MAX_CONTACTS {
        return Err(conflict(
            "emergency_contacts",
            "LIMIT_REACHED",
            "The employee already has the maximum number of emergency contacts.",
        ));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employee_emergency_contacts (tenant_id, employee_id, call_order, relationship) \
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(input.call_order)
    .bind(input.relationship.db_value())
    .fetch_one(&mut **tx)
    .await
    .map_err(write_failed("create emergency contact", &[]))?;
    let contact = write(tx, ctx.keyring, id, input).await?;
    let touch = Touch {
        action: personal::CREATE,
        section: Section::Emergency,
        row: Some(id),
        changed: &[],
    };
    personal::record(tx, ctx, meta, employee_id, touch).await?;
    Ok(contact)
}

/// Replaces every field. Needs `people.personal.write`. Audited when something changes.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    id: Uuid,
    input: &EmergencyContactInput,
) -> Result<EmergencyContact, AppError> {
    let mut tx = ctx.begin(PERSONAL_WRITE).await?;
    let after = update_in(&mut tx, ctx, meta, employee_id, id, input).await?;
    tx.commit().await?;
    Ok(after)
}

/// [`update`] in the caller's transaction, after his check of `people.personal.write` (T-0151: many files from one
/// Excel file).
pub(crate) async fn update_in(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    id: Uuid,
    input: &EmergencyContactInput,
) -> Result<EmergencyContact, AppError> {
    let input = validate(input)?;
    lock(tx, employee_id).await?;
    let before = read(tx, ctx.keyring, employee_id, Some(id))
        .await?
        .pop()
        .ok_or_else(AppError::not_found)?;
    let after = write(tx, ctx.keyring, id, input).await?;
    let fields = changed(&[
        ("name", before.name != after.name),
        ("relationship", before.relationship != after.relationship),
        ("phone", before.phone != after.phone),
        ("second_phone", before.second_phone != after.second_phone),
        ("call_order", before.call_order != after.call_order),
    ]);
    if !fields.is_empty() {
        let touch = Touch {
            action: personal::UPDATE,
            section: Section::Emergency,
            row: Some(id),
            changed: &fields,
        };
        personal::record(tx, ctx, meta, employee_id, touch).await?;
    }
    Ok(after)
}

/// The contact to call first, if the employee has any (T-0151: the one a file of many employees shows and changes).
pub(crate) async fn first(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    employee_id: Uuid,
) -> Result<Option<EmergencyContact>, AppError> {
    Ok(read(tx, keyring, employee_id, None)
        .await?
        .into_iter()
        .next())
}

/// Needs `people.personal.write`. Audited.
pub async fn delete(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    id: Uuid,
) -> Result<(), AppError> {
    let mut tx = ctx.begin(PERSONAL_WRITE).await?;
    let deleted = sqlx::query(
        "DELETE FROM employee_emergency_contacts WHERE tenant_id = $1 AND employee_id = $2 AND id = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("delete emergency contact", &[]))?;
    if deleted.rows_affected() == 0 {
        return Err(AppError::not_found());
    }
    let touch = Touch {
        action: personal::DELETE,
        section: Section::Emergency,
        row: Some(id),
        changed: &[],
    };
    personal::record(&mut tx, ctx, meta, employee_id, touch).await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) fn validate(input: &EmergencyContactInput) -> Result<EmergencyContactInput, AppError> {
    let mut check = Check::default();
    if !(1..=5).contains(&input.call_order) {
        check.fail("call_order", "OUT_OF_RANGE");
    }
    let validated = EmergencyContactInput {
        name: check.text("name", &input.name, 200),
        relationship: input.relationship,
        phone: check.format("phone", &input.phone, compact_upper, is_mobile),
        second_phone: check.opt_format(
            "second_phone",
            &input.second_phone,
            compact_upper,
            is_mobile,
        ),
        call_order: input.call_order,
    };
    check.finish()?;
    Ok(validated)
}

/// Writes every field of row `id` (its ciphertext is bound to the id).
async fn write(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    id: Uuid,
    input: EmergencyContactInput,
) -> Result<EmergencyContact, AppError> {
    let name = NAME.seal_opt(keyring, tx, id, Some(&input.name)).await?;
    let phone = PHONE.seal_opt(keyring, tx, id, Some(&input.phone)).await?;
    let second = SECOND_PHONE
        .seal_opt(keyring, tx, id, input.second_phone.as_deref())
        .await?;
    sqlx::query(
        "UPDATE employee_emergency_contacts SET call_order = $3, relationship = $4, name_enc = $5, \
           phone_enc = $6, second_phone_enc = $7 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.call_order)
    .bind(input.relationship.db_value())
    .bind(name)
    .bind(phone)
    .bind(second)
    .execute(&mut **tx)
    .await
    .map_err(write_failed("write emergency contact", &[]))?;
    Ok(EmergencyContact {
        id,
        name: input.name,
        relationship: input.relationship,
        phone: input.phone,
        second_phone: input.second_phone,
        call_order: input.call_order,
    })
}

type Sealed = Option<Vec<u8>>;

/// The contacts of an employee, or only the one with `id`.
async fn read(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    employee_id: Uuid,
    id: Option<Uuid>,
) -> Result<Vec<EmergencyContact>, AppError> {
    let rows = sqlx::query(
        "SELECT id, call_order, relationship, name_enc, phone_enc, second_phone_enc \
         FROM employee_emergency_contacts \
         WHERE tenant_id = $1 AND employee_id = $2 AND ($3::uuid IS NULL OR id = $3) \
         ORDER BY call_order, created_at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read emergency contacts"))?;
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let (mut contact, [name, phone, second]) =
            decode(row).map_err(query_failed("read emergency contact"))?;
        contact.name = NAME
            .open_opt(keyring, tx, contact.id, name.as_deref())
            .await?
            .unwrap_or_default();
        contact.phone = PHONE
            .open_opt(keyring, tx, contact.id, phone.as_deref())
            .await?
            .unwrap_or_default();
        contact.second_phone = SECOND_PHONE
            .open_opt(keyring, tx, contact.id, second.as_deref())
            .await?;
        items.push(contact);
    }
    Ok(items)
}

/// The row without its encrypted values, and their ciphertexts.
fn decode(row: &sqlx::postgres::PgRow) -> Result<(EmergencyContact, [Sealed; 3]), sqlx::Error> {
    let relationship: String = row.try_get("relationship")?;
    let contact = EmergencyContact {
        id: row.try_get("id")?,
        name: String::new(),
        relationship: EmergencyRelationship::from_db(&relationship)?,
        phone: String::new(),
        second_phone: None,
        call_order: row.try_get("call_order")?,
    };
    Ok((
        contact,
        [
            row.try_get("name_enc")?,
            row.try_get("phone_enc")?,
            row.try_get("second_phone_enc")?,
        ],
    ))
}
