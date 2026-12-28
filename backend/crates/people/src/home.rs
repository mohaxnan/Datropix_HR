//! Home data of an employee (T-0200): personal e-mail, national address, address in the home
//! country. Field-encrypted; only with `people.personal.*`; every opening is audited.

use audit::RequestMeta;
use db::TenantTx;
use kernel::AppError;
use secrets::Keyring;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{
    Check, compact_upper, email_form, is_country, is_digits, is_email, is_short_address,
    query_failed, trimmed, write_failed,
};
use crate::crypto::SealedText;
use crate::employees::{ensure_exists, lock};
use crate::personal::{self, Section, Touch, changed};
use crate::{Ctx, PERSONAL_READ, PERSONAL_WRITE};

const fn column(column: &'static str) -> SealedText {
    SealedText {
        table: "employee_private_details",
        column,
    }
}
/// Also read by the employee list's PERSONAL_EMAIL column (T-0239).
pub(crate) const PERSONAL_EMAIL: SealedText = column("personal_email_enc");
const NATIONAL_ADDRESS: SealedText = column("national_address_enc");
const HOME_COUNTRY_ADDRESS: SealedText = column("home_country_address_enc");

/// A Saudi national address. Every field is optional, at least one is needed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct NationalAddress {
    /// 4 digits.
    pub building_no: Option<String>,
    /// 1–200 characters.
    pub street: Option<String>,
    /// 1–100 characters.
    pub district: Option<String>,
    /// 1–100 characters.
    pub city: Option<String>,
    /// 5 digits.
    pub postal_code: Option<String>,
    /// 4 digits.
    pub additional_no: Option<String>,
    /// 4 letters and 4 digits.
    pub short_address: Option<String>,
}

/// An address outside Saudi Arabia.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct HomeCountryAddress {
    /// ISO 3166-1 alpha-3.
    pub country: String,
    /// 1–100 characters.
    pub city: Option<String>,
    /// The address as it is written there, 1–500 characters.
    pub address: String,
}

/// Home data of an employee; every part may be unknown (null).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeHome {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub personal_email: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub national_address: Option<NationalAddress>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub home_country_address: Option<HomeCountryAddress>,
}

/// Full replace of the home data; a missing part is cleared.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeHomeInput {
    pub personal_email: Option<String>,
    pub national_address: Option<NationalAddress>,
    pub home_country_address: Option<HomeCountryAddress>,
}

/// Needs `people.personal.read`. 404 for an unknown employee. The opening is audited.
pub async fn get(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
) -> Result<EmployeeHome, AppError> {
    let mut tx = ctx.begin(PERSONAL_READ).await?;
    ensure_exists(&mut tx, employee_id).await?;
    let home = find(&mut tx, ctx.keyring, employee_id)
        .await?
        .map(|(_, home)| home)
        .unwrap_or_default();
    personal::record(&mut tx, ctx, meta, employee_id, Touch::view(Section::Home)).await?;
    tx.commit().await?;
    Ok(home)
}

/// Needs `people.personal.write`. Audited when something changes.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &EmployeeHomeInput,
) -> Result<EmployeeHome, AppError> {
    let mut tx = ctx.begin(PERSONAL_WRITE).await?;
    let after = update_in(&mut tx, ctx, meta, employee_id, input).await?;
    tx.commit().await?;
    Ok(after)
}

/// [`update`] in the caller's transaction, after his check of `people.personal.write` (T-0264 S2: publishing a new hire's file).
pub(crate) async fn update_in(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &EmployeeHomeInput,
) -> Result<EmployeeHome, AppError> {
    let after = validate(input)?;
    lock(tx, employee_id).await?;
    let stored = find(tx, ctx.keyring, employee_id).await?;
    let (row, before) = match stored {
        Some((row, home)) => (Some(row), home),
        None => (None, EmployeeHome::default()),
    };
    let fields = changed(&[
        (
            "personal_email",
            before.personal_email != after.personal_email,
        ),
        (
            "national_address",
            before.national_address != after.national_address,
        ),
        (
            "home_country_address",
            before.home_country_address != after.home_country_address,
        ),
    ]);
    if !fields.is_empty() {
        let row = match row {
            Some(row) => row,
            None => insert(tx, employee_id).await?,
        };
        let email = PERSONAL_EMAIL
            .seal_opt(ctx.keyring, tx, row, after.personal_email.as_deref())
            .await?;
        let national = to_json(after.national_address.as_ref())?;
        let national = NATIONAL_ADDRESS
            .seal_opt(ctx.keyring, tx, row, national.as_deref())
            .await?;
        let abroad = to_json(after.home_country_address.as_ref())?;
        let abroad = HOME_COUNTRY_ADDRESS
            .seal_opt(ctx.keyring, tx, row, abroad.as_deref())
            .await?;
        sqlx::query(
            "UPDATE employee_private_details SET personal_email_enc = $3, national_address_enc = $4, \
               home_country_address_enc = $5 WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(row)
        .bind(email)
        .bind(national)
        .bind(abroad)
        .execute(&mut **tx)
        .await
        .map_err(write_failed("write home data", &[]))?;
        personal::record(
            tx,
            ctx,
            meta,
            employee_id,
            Touch {
                action: personal::UPDATE,
                section: Section::Home,
                row: None,
                changed: &fields,
            },
        )
        .await?;
    }
    Ok(after)
}

async fn insert(tx: &mut TenantTx, employee_id: Uuid) -> Result<Uuid, AppError> {
    sqlx::query_scalar(
        "INSERT INTO employee_private_details (tenant_id, employee_id) VALUES ($1, $2) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(write_failed("create home data", &[]))
}

pub(crate) fn validate(input: &EmployeeHomeInput) -> Result<EmployeeHome, AppError> {
    let mut check = Check::default();
    let personal_email = check.opt_format(
        "personal_email",
        &input.personal_email,
        email_form,
        is_email,
    );
    let national_address = input.national_address.as_ref().map(|given| {
        let address = NationalAddress {
            building_no: check.opt_format(
                "national_address.building_no",
                &given.building_no,
                trimmed,
                is_digits::<4>,
            ),
            street: check.opt_text("national_address.street", &given.street, 200),
            district: check.opt_text("national_address.district", &given.district, 100),
            city: check.opt_text("national_address.city", &given.city, 100),
            postal_code: check.opt_format(
                "national_address.postal_code",
                &given.postal_code,
                trimmed,
                is_digits::<5>,
            ),
            additional_no: check.opt_format(
                "national_address.additional_no",
                &given.additional_no,
                trimmed,
                is_digits::<4>,
            ),
            short_address: check.opt_format(
                "national_address.short_address",
                &given.short_address,
                compact_upper,
                is_short_address,
            ),
        };
        if address == NationalAddress::default() {
            check.fail("national_address", "EMPTY");
        }
        address
    });
    let home_country_address =
        input
            .home_country_address
            .as_ref()
            .map(|given| HomeCountryAddress {
                country: check.format(
                    "home_country_address.country",
                    &given.country,
                    trimmed,
                    is_country,
                ),
                city: check.opt_text("home_country_address.city", &given.city, 100),
                address: check.text("home_country_address.address", &given.address, 500),
            });
    check.finish()?;
    Ok(EmployeeHome {
        personal_email,
        national_address,
        home_country_address,
    })
}

/// The stored home data and its row; `None` when nothing was ever saved for the employee.
pub(crate) async fn find(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    employee_id: Uuid,
) -> Result<Option<(Uuid, EmployeeHome)>, AppError> {
    let Some(row) = sqlx::query(
        "SELECT id, personal_email_enc, national_address_enc, home_country_address_enc \
         FROM employee_private_details WHERE tenant_id = $1 AND employee_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find home data"))?
    else {
        return Ok(None);
    };
    let id: Uuid = row.try_get("id").map_err(query_failed("read home data"))?;
    let sealed = |column: &str| -> Result<Option<Vec<u8>>, AppError> {
        row.try_get(column).map_err(query_failed("read home data"))
    };
    let email = sealed("personal_email_enc")?;
    let national = sealed("national_address_enc")?;
    let abroad = sealed("home_country_address_enc")?;
    let home = EmployeeHome {
        personal_email: PERSONAL_EMAIL
            .open_opt(keyring, tx, id, email.as_deref())
            .await?,
        national_address: from_json(
            NATIONAL_ADDRESS
                .open_opt(keyring, tx, id, national.as_deref())
                .await?,
        )?,
        home_country_address: from_json(
            HOME_COUNTRY_ADDRESS
                .open_opt(keyring, tx, id, abroad.as_deref())
                .await?,
        )?,
    };
    Ok(Some((id, home)))
}

fn to_json<T: Serialize>(value: Option<&T>) -> Result<Option<String>, AppError> {
    value
        .map(serde_json::to_string)
        .transpose()
        .map_err(|_| AppError::internal())
}

/// The error is not logged: it could quote the address.
fn from_json<T: DeserializeOwned>(text: Option<String>) -> Result<Option<T>, AppError> {
    text.map(|text| serde_json::from_str(&text))
        .transpose()
        .map_err(|_| {
            tracing::error!("a stored address does not parse");
            AppError::internal()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_needs_at_least_one_value_and_valid_formats() {
        let home = |address: NationalAddress| EmployeeHomeInput {
            national_address: Some(address),
            ..EmployeeHomeInput::default()
        };
        assert!(validate(&EmployeeHomeInput::default()).is_ok());
        assert!(validate(&home(NationalAddress::default())).is_err());
        let ok = validate(&home(NationalAddress {
            short_address: Some("abcd 1234".to_owned()),
            postal_code: Some("12345".to_owned()),
            ..NationalAddress::default()
        }))
        .unwrap();
        assert_eq!(
            ok.national_address.unwrap().short_address.as_deref(),
            Some("ABCD1234")
        );
        assert!(
            validate(&home(NationalAddress {
                building_no: Some("12".to_owned()),
                ..NationalAddress::default()
            }))
            .is_err()
        );
    }
}
