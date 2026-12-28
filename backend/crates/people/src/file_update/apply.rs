//! One row of a file update, saved through the writers of the single-employee endpoints (card T-0151 S1): the
//! stored part is read, the cells that ask for something are laid over it, and the endpoint's own `_in` function
//! checks and writes it. No rule of a field lives here, so a file can never save what the screen would refuse,
//! and the audit rows and notices of each employee are the ones the screen writes.

use audit::RequestMeta;
use db::TenantTx;
use kernel::{AppError, FieldError};
use uuid::Uuid;

use super::columns::{ColumnSet, FileUpdateColumn, Writer, destination_of, relationship_of};
use crate::Ctx;
use crate::common::field_error;
use crate::contact::{self, EmployeeContactInput};
use crate::emergency::{self, EmergencyContactInput};
use crate::employees::{self, EmployeeInput};
use crate::home::{self, EmployeeHomeInput, NationalAddress};
use crate::payroll_details::{self, WherePaidChange};
use crate::service_dates::ServiceDates;

/// What a cell asks for.
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) enum Want {
    /// An empty cell, or the value that is already stored.
    #[default]
    Keep,
    Clear,
    Set(String),
}

impl Want {
    /// The value after the cell: `stored` when it keeps.
    fn over(&self, stored: Option<String>) -> Option<String> {
        match self {
            Want::Keep => stored,
            Want::Clear => None,
            Want::Set(value) => Some(value.clone()),
        }
    }

    /// For a part that tells "not named" from "null".
    fn named(&self) -> Option<Option<String>> {
        match self {
            Want::Keep => None,
            Want::Clear => Some(None),
            Want::Set(value) => Some(Some(value.clone())),
        }
    }
}

/// What a row asks for, by column. No `Debug`: personal data.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Wanted(Vec<Want>);

impl Default for Wanted {
    fn default() -> Wanted {
        Wanted(vec![Want::Keep; FileUpdateColumn::ALL.len()])
    }
}

impl Wanted {
    pub(super) fn set(&mut self, column: FileUpdateColumn, want: Want) {
        self.0[column.index()] = want;
    }

    fn of(&self, column: FileUpdateColumn) -> &Want {
        &self.0[column.index()]
    }

    /// The columns that ask for a change.
    pub(super) fn columns(&self) -> ColumnSet {
        let asked: Vec<FileUpdateColumn> = FileUpdateColumn::ALL
            .iter()
            .copied()
            .filter(|column| *self.of(*column) != Want::Keep)
            .collect();
        ColumnSet::of(&asked)
    }
}

fn refused(problems: Vec<FieldError>) -> AppError {
    AppError::validation(problems)
}

/// Saves what `wanted` asks for `employee_id`, one endpoint writer after the other, in the caller's
/// transaction. The caller holds the write right of every column that asks for something, and called
/// `follows.before_change` once. An `Err` with details is the refusal of this row, by the field names of the
/// endpoints (`emergency_contact.` before those of the emergency contact); the caller rolls the row back.
pub(super) async fn apply(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    follows: &dyn ServiceDates,
    employee_id: Uuid,
    wanted: &Wanted,
) -> Result<(), AppError> {
    let asked = wanted.columns();
    for writer in Writer::ALL {
        if !asked.writes(writer) {
            continue;
        }
        match writer {
            Writer::Record => record(tx, ctx, meta, follows, employee_id, wanted).await?,
            Writer::Contact => contact_data(tx, ctx, meta, employee_id, wanted).await?,
            Writer::Home => home_data(tx, ctx, meta, employee_id, wanted).await?,
            Writer::Emergency => emergency_contact(tx, ctx, meta, employee_id, wanted)
                .await
                .map_err(|mut error| {
                    for detail in &mut error.details {
                        detail.field = format!("emergency_contact.{}", detail.field);
                    }
                    error
                })?,
            Writer::WherePaid => where_paid(tx, ctx, meta, employee_id, wanted).await?,
        }
    }
    Ok(())
}

/// Mobile and IBAN: the employee record, replaced with itself but for the two (`employees::update`). The
/// identity numbers go in masked as every read shows them, which keeps them; the placement is left out,
/// which keeps it.
async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    follows: &dyn ServiceDates,
    employee_id: Uuid,
    wanted: &Wanted,
) -> Result<(), AppError> {
    let now = employees::find(tx, ctx.keyring, employee_id, false)
        .await?
        .ok_or_else(AppError::not_found)?;
    let input = EmployeeInput {
        employee_code: now.employee_code,
        first_name_ar: now.first_name_ar,
        second_name_ar: now.second_name_ar,
        third_name_ar: now.third_name_ar,
        family_name_ar: now.family_name_ar,
        first_name_en: now.first_name_en,
        second_name_en: now.second_name_en,
        third_name_en: now.third_name_en,
        family_name_en: now.family_name_en,
        national_id: now.national_id,
        iqama_number: now.iqama_number,
        passport_number: now.passport_number,
        iban: wanted.of(FileUpdateColumn::Iban).over(now.iban),
        nationality: now.nationality,
        gender: now.gender,
        birth_date: now.birth_date,
        mobile: wanted.of(FileUpdateColumn::Mobile).over(now.mobile),
        hire_date: now.hire_date,
        legal_entity_id: now.legal_entity_id,
        org_unit_id: None,
        position_id: None,
        manager_id: None,
        work_location_id: None,
        business_unit_id: None,
        grade_id: None,
    };
    employees::update_in(tx, ctx, meta, employee_id, &input, follows).await?;
    Ok(())
}

async fn contact_data(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    wanted: &Wanted,
) -> Result<(), AppError> {
    use FileUpdateColumn as C;
    let now = contact::find(tx, employee_id).await?;
    let input = EmployeeContactInput {
        work_email: wanted.of(C::WorkEmail).over(now.work_email),
        work_phone: wanted.of(C::WorkPhone).over(now.work_phone),
        work_phone_extension: wanted
            .of(C::WorkPhoneExtension)
            .over(now.work_phone_extension),
    };
    contact::update_in(tx, ctx, meta, employee_id, &input).await?;
    Ok(())
}

/// Personal e-mail and national address; the address in the home country stays as it is. An address whose
/// every part was cleared is no address.
async fn home_data(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    wanted: &Wanted,
) -> Result<(), AppError> {
    use FileUpdateColumn as C;
    let now = home::find(tx, ctx.keyring, employee_id)
        .await?
        .map(|(_, home)| home)
        .unwrap_or_default();
    let stored = now.national_address.unwrap_or_default();
    let address = NationalAddress {
        building_no: wanted.of(C::AddressBuildingNo).over(stored.building_no),
        street: wanted.of(C::AddressStreet).over(stored.street),
        district: wanted.of(C::AddressDistrict).over(stored.district),
        city: wanted.of(C::AddressCity).over(stored.city),
        postal_code: wanted.of(C::AddressPostalCode).over(stored.postal_code),
        additional_no: wanted.of(C::AddressAdditionalNo).over(stored.additional_no),
        short_address: wanted.of(C::AddressShort).over(stored.short_address),
    };
    let input = EmployeeHomeInput {
        personal_email: wanted.of(C::PersonalEmail).over(now.personal_email),
        national_address: (address != NationalAddress::default()).then_some(address),
        home_country_address: now.home_country_address,
    };
    home::update_in(tx, ctx, meta, employee_id, &input).await?;
    Ok(())
}

/// The contact to call first: changed when there is one, else created as the first, which needs its name, its
/// relationship and its phone. A file does not delete a contact (CANNOT_CLEAR). The field names are the
/// endpoint's own: `name`, `relationship`, `phone`.
async fn emergency_contact(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    wanted: &Wanted,
) -> Result<(), AppError> {
    use FileUpdateColumn as C;
    let cells = [
        ("name", wanted.of(C::EmergencyName)),
        ("relationship", wanted.of(C::EmergencyRelationship)),
        ("phone", wanted.of(C::EmergencyPhone)),
    ];
    let cleared: Vec<FieldError> = cells
        .iter()
        .filter(|(_, want)| **want == Want::Clear)
        .map(|(field, _)| field_error(*field, "CANNOT_CLEAR"))
        .collect();
    if !cleared.is_empty() {
        return Err(refused(cleared));
    }
    let relationship = match wanted.of(C::EmergencyRelationship) {
        Want::Set(code) => Some(
            relationship_of(code)
                .ok_or_else(|| refused(vec![field_error("relationship", "INVALID_VALUE")]))?,
        ),
        Want::Keep | Want::Clear => None,
    };
    let given = |column: C| match wanted.of(column) {
        Want::Set(value) => Some(value.clone()),
        Want::Keep | Want::Clear => None,
    };
    let (name, phone) = (given(C::EmergencyName), given(C::EmergencyPhone));
    match emergency::first(tx, ctx.keyring, employee_id).await? {
        Some(now) => {
            let input = EmergencyContactInput {
                name: name.unwrap_or(now.name),
                relationship: relationship.unwrap_or(now.relationship),
                phone: phone.unwrap_or(now.phone),
                second_phone: now.second_phone,
                call_order: now.call_order,
            };
            emergency::update_in(tx, ctx, meta, employee_id, now.id, &input).await?;
        }
        None => {
            let (Some(name), Some(relationship), Some(phone)) = (name, relationship, phone) else {
                let missing = cells
                    .iter()
                    .filter(|(_, want)| **want == Want::Keep)
                    .map(|(field, _)| field_error(*field, "REQUIRED"))
                    .collect();
                return Err(refused(missing));
            };
            let input = EmergencyContactInput {
                name,
                relationship,
                phone,
                second_phone: None,
                call_order: 1,
            };
            emergency::create_in(tx, ctx, meta, employee_id, &input).await?;
        }
    }
    Ok(())
}

/// Where the salary goes (`payroll_details::update`); the GOSI facts stay. The way of paying cannot be
/// cleared: every employee has one.
async fn where_paid(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    wanted: &Wanted,
) -> Result<(), AppError> {
    use FileUpdateColumn as C;
    let destination = match wanted.of(C::SalaryDestination) {
        Want::Keep => None,
        Want::Clear => {
            return Err(refused(vec![field_error(
                C::SalaryDestination.field(),
                "CANNOT_CLEAR",
            )]));
        }
        Want::Set(code) => Some(destination_of(code).ok_or_else(|| {
            refused(vec![field_error(
                C::SalaryDestination.field(),
                "INVALID_VALUE",
            )])
        })?),
    };
    let change = WherePaidChange {
        destination,
        card: wanted.of(C::PayrollCardNumber).named(),
        foreign_account: wanted.of(C::ForeignAccount).named(),
        bic: wanted.of(C::ForeignBankBic).named(),
        bank_name: wanted.of(C::ForeignBankName).named(),
    };
    payroll_details::change_in(tx, ctx, meta, employee_id, &change).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_cell_keeps_and_the_mark_clears() {
        let stored = Some("old".to_owned());
        assert_eq!(Want::Keep.over(stored.clone()), stored);
        assert_eq!(Want::Clear.over(stored.clone()), None);
        assert_eq!(
            Want::Set("new".to_owned()).over(stored),
            Some("new".to_owned())
        );
        assert_eq!(Want::Keep.named(), None);
        assert_eq!(Want::Clear.named(), Some(None));
    }

    #[test]
    fn only_the_cells_that_ask_name_their_writers() {
        let mut wanted = Wanted::default();
        assert_eq!(wanted.columns(), ColumnSet::default());
        wanted.set(FileUpdateColumn::Iban, Want::Clear);
        wanted.set(
            FileUpdateColumn::AddressCity,
            Want::Set("الرياض".to_owned()),
        );
        let asked = wanted.columns();
        assert!(asked.writes(Writer::Record) && asked.writes(Writer::Home));
        assert!(!asked.writes(Writer::Contact) && !asked.writes(Writer::WherePaid));
    }
}
