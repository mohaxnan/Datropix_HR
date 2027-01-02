//! Family members the company keeps for a stated purpose (T-0200): no purpose, no record (PDPL
//! data minimisation). Name and identity number are field-encrypted; only with
//! `people.personal.*`; every opening is audited.

use audit::RequestMeta;
use db::TenantTx;
use kernel::{AppError, RecordedDate};
use secrets::Keyring;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{
    Check, compact_upper, conflict, date_parts, db_text, is_document_number, query_failed,
    recorded, today, write_failed,
};
use crate::crypto::SealedText;
use crate::employees::{ensure_exists, lock};
use crate::personal::{self, Section, Touch, changed};
use crate::{Ctx, PERSONAL_READ, PERSONAL_WRITE};

/// Dependants of one employee.
pub const MAX_DEPENDANTS: i64 = 30;

const fn column(column: &'static str) -> SealedText {
    SealedText {
        table: "employee_dependants",
        column,
    }
}
const NAME: SealedText = column("name_enc");
const IDENTITY_NUMBER: SealedText = column("identity_number_enc");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DependantRelationship {
    Husband,
    Wife,
    Son,
    Daughter,
    Father,
    Mother,
    Other,
}

db_text!(DependantRelationship {
    Husband => "HUSBAND",
    Wife => "WIFE",
    Son => "SON",
    Daughter => "DAUGHTER",
    Father => "FATHER",
    Mother => "MOTHER",
    Other => "OTHER",
});

/// Why the company keeps the data of a dependant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DependantPurpose {
    MedicalInsurance,
    TravelTicket,
    ResidenceFees,
}

db_text!(DependantPurpose {
    MedicalInsurance => "MEDICAL_INSURANCE",
    TravelTicket => "TRAVEL_TICKET",
    ResidenceFees => "RESIDENCE_FEES",
});

/// The writable fields of a dependant (create and full replace).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct DependantInput {
    /// 1–200 characters.
    pub name: String,
    pub relationship: DependantRelationship,
    /// National ID, iqama or passport number: 1–30 letters, digits or `-`.
    pub identity_number: Option<String>,
    /// Not in the future.
    pub birth_date: Option<RecordedDate>,
    /// Why this person's data is kept: at least one.
    pub purposes: Vec<DependantPurpose>,
}

/// A dependant (decrypted for the reader).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Dependant {
    pub id: Uuid,
    pub name: String,
    pub relationship: DependantRelationship,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub identity_number: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub birth_date: Option<RecordedDate>,
    pub purposes: Vec<DependantPurpose>,
}

/// An employee's dependants in the order they were added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DependantList {
    pub items: Vec<Dependant>,
}

/// Needs `people.personal.read`. 404 for an unknown employee. The opening is audited.
pub async fn list(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
) -> Result<DependantList, AppError> {
    let mut tx = ctx.begin(PERSONAL_READ).await?;
    ensure_exists(&mut tx, employee_id).await?;
    let items = read(&mut tx, ctx.keyring, employee_id, None).await?;
    let touch = Touch::view(Section::Dependants);
    personal::record(&mut tx, ctx, meta, employee_id, touch).await?;
    tx.commit().await?;
    Ok(DependantList { items })
}

/// How many family members the file of each of these employees keeps for this purpose (flight tickets, T-0297): only the number, nothing
/// about them. Nobody with none is in the map.
pub async fn count_for(
    tx: &mut TenantTx,
    employees: &[Uuid],
    purpose: DependantPurpose,
) -> Result<std::collections::HashMap<Uuid, i64>, AppError> {
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT employee_id, count(*) FROM employee_dependants \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND $3 = ANY(purposes) GROUP BY employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(purpose.db_value())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count family members by purpose"))?;
    Ok(rows.into_iter().collect())
}

/// Needs `people.personal.write`. 409 LIMIT_REACHED at [`MAX_DEPENDANTS`]. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &DependantInput,
) -> Result<Dependant, AppError> {
    let mut tx = ctx.begin(PERSONAL_WRITE).await?;
    let dependant = create_in(&mut tx, ctx, meta, employee_id, input).await?;
    tx.commit().await?;
    Ok(dependant)
}

/// [`create`] in the caller's transaction, after his check of `people.personal.write` (T-0264 S2: publishing a new hire's file).
pub(crate) async fn create_in(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &DependantInput,
) -> Result<Dependant, AppError> {
    let input = validate(tx, input).await?;
    lock(tx, employee_id).await?;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM employee_dependants WHERE tenant_id = $1 AND employee_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count dependants"))?;
    if count >= MAX_DEPENDANTS {
        return Err(conflict(
            "dependants",
            "LIMIT_REACHED",
            "The employee already has the maximum number of dependants.",
        ));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employee_dependants (tenant_id, employee_id, relationship, purposes) \
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(input.relationship.db_value())
    .bind(purpose_texts(&input.purposes))
    .fetch_one(&mut **tx)
    .await
    .map_err(write_failed("create dependant", &[]))?;
    let dependant = write(tx, ctx.keyring, id, input).await?;
    let touch = Touch {
        action: personal::CREATE,
        section: Section::Dependants,
        row: Some(id),
        changed: &[],
    };
    personal::record(tx, ctx, meta, employee_id, touch).await?;
    Ok(dependant)
}

/// Replaces every field. Needs `people.personal.write`. Audited when something changes.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    id: Uuid,
    input: &DependantInput,
) -> Result<Dependant, AppError> {
    let mut tx = ctx.begin(PERSONAL_WRITE).await?;
    let input = validate(&mut tx, input).await?;
    lock(&mut tx, employee_id).await?;
    let before = read(&mut tx, ctx.keyring, employee_id, Some(id))
        .await?
        .pop()
        .ok_or_else(AppError::not_found)?;
    let after = write(&mut tx, ctx.keyring, id, input).await?;
    let fields = changed(&[
        ("name", before.name != after.name),
        ("relationship", before.relationship != after.relationship),
        (
            "identity_number",
            before.identity_number != after.identity_number,
        ),
        ("birth_date", before.birth_date != after.birth_date),
        ("purposes", before.purposes != after.purposes),
    ]);
    if !fields.is_empty() {
        let touch = Touch {
            action: personal::UPDATE,
            section: Section::Dependants,
            row: Some(id),
            changed: &fields,
        };
        personal::record(&mut tx, ctx, meta, employee_id, touch).await?;
    }
    tx.commit().await?;
    Ok(after)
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
        "DELETE FROM employee_dependants WHERE tenant_id = $1 AND employee_id = $2 AND id = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("delete dependant", &[]))?;
    if deleted.rows_affected() == 0 {
        return Err(AppError::not_found());
    }
    let touch = Touch {
        action: personal::DELETE,
        section: Section::Dependants,
        row: Some(id),
        changed: &[],
    };
    personal::record(&mut tx, ctx, meta, employee_id, touch).await?;
    tx.commit().await?;
    Ok(())
}

fn purpose_texts(purposes: &[DependantPurpose]) -> Vec<&'static str> {
    purposes.iter().map(|purpose| purpose.db_value()).collect()
}

pub(crate) async fn validate(
    tx: &mut TenantTx,
    input: &DependantInput,
) -> Result<DependantInput, AppError> {
    let today = today(tx).await?;
    let mut check = Check::default();
    let mut purposes = input.purposes.clone();
    purposes.sort_unstable();
    purposes.dedup();
    if purposes.is_empty() {
        check.fail("purposes", "REQUIRED");
    }
    if input
        .birth_date
        .is_some_and(|date| date.civil_date().as_naive() > today)
    {
        check.fail("birth_date", "IN_FUTURE");
    }
    let validated = DependantInput {
        name: check.text("name", &input.name, 200),
        relationship: input.relationship,
        identity_number: check.opt_format(
            "identity_number",
            &input.identity_number,
            compact_upper,
            is_document_number,
        ),
        birth_date: input.birth_date,
        purposes,
    };
    check.finish()?;
    Ok(validated)
}

/// Writes every field of row `id` (its ciphertext is bound to the id).
async fn write(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    id: Uuid,
    input: DependantInput,
) -> Result<Dependant, AppError> {
    let name = NAME.seal_opt(keyring, tx, id, Some(&input.name)).await?;
    let number = IDENTITY_NUMBER
        .seal_opt(keyring, tx, id, input.identity_number.as_deref())
        .await?;
    let (birth_date, birth_date_hijri) = date_parts(input.birth_date.as_ref());
    sqlx::query(
        "UPDATE employee_dependants SET relationship = $3, name_enc = $4, identity_number_enc = $5, \
           birth_date = $6, birth_date_hijri = $7, purposes = $8 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.relationship.db_value())
    .bind(name)
    .bind(number)
    .bind(birth_date)
    .bind(birth_date_hijri)
    .bind(purpose_texts(&input.purposes))
    .execute(&mut **tx)
    .await
    .map_err(write_failed("write dependant", &[]))?;
    Ok(Dependant {
        id,
        name: input.name,
        relationship: input.relationship,
        identity_number: input.identity_number,
        birth_date: input.birth_date,
        purposes: input.purposes,
    })
}

type Sealed = Option<Vec<u8>>;

/// The dependants of an employee, or only the one with `id`.
async fn read(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    employee_id: Uuid,
    id: Option<Uuid>,
) -> Result<Vec<Dependant>, AppError> {
    let rows = sqlx::query(
        "SELECT id, relationship, name_enc, identity_number_enc, birth_date, birth_date_hijri, purposes \
         FROM employee_dependants \
         WHERE tenant_id = $1 AND employee_id = $2 AND ($3::uuid IS NULL OR id = $3) \
         ORDER BY created_at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read dependants"))?;
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let (mut dependant, [name, number]) =
            decode(row).map_err(query_failed("read dependant"))?;
        dependant.name = NAME
            .open_opt(keyring, tx, dependant.id, name.as_deref())
            .await?
            .unwrap_or_default();
        dependant.identity_number = IDENTITY_NUMBER
            .open_opt(keyring, tx, dependant.id, number.as_deref())
            .await?;
        items.push(dependant);
    }
    Ok(items)
}

/// The row without its encrypted values, and their ciphertexts.
fn decode(row: &sqlx::postgres::PgRow) -> Result<(Dependant, [Sealed; 2]), sqlx::Error> {
    let relationship: String = row.try_get("relationship")?;
    let purposes: Vec<String> = row.try_get("purposes")?;
    let dependant = Dependant {
        id: row.try_get("id")?,
        name: String::new(),
        relationship: DependantRelationship::from_db(&relationship)?,
        identity_number: None,
        birth_date: recorded(row.try_get("birth_date")?, row.try_get("birth_date_hijri")?)?,
        purposes: purposes
            .iter()
            .map(|purpose| DependantPurpose::from_db(purpose))
            .collect::<Result<_, _>>()?,
    };
    Ok((
        dependant,
        [
            row.try_get("name_enc")?,
            row.try_get("identity_number_enc")?,
        ],
    ))
}
