//! What the files hold now, by column, and the stamp of a row (card T-0151 S1). Read only: the values go into the
//! export, are compared with the cells of an upload, and are compared again after the single-employee writers
//! ran, which gives the preview its old and new values.
//!
//! The stamp of a row is a keyed MAC (the tenant's blind-index key, its own domain) over the employee and the
//! whole values of the columns the export showed. It says only "these values are still the ones exported": it
//! cannot be opened, and without the key it cannot be made or tested against a guess.

use std::collections::HashMap;

use db::TenantTx;
use kernel::AppError;
use secrets::{ColumnRef, Keyring};
use sqlx::Row;
use uuid::Uuid;

use super::columns::{ColumnSet, FileUpdateColumn, Writer};
use crate::common::query_failed;
use crate::crypto::{self, IBAN};
use crate::payroll_details::{FOREIGN_ACCOUNT, PAYROLL_CARD_NUMBER};
use crate::{emergency, home};

/// The values of one employee by column, whole (never masked). No `Debug`: personal data.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Values {
    by_column: Vec<Option<String>>,
    /// The columns that were read; the others are empty whatever is stored.
    pub read: ColumnSet,
}

impl Values {
    fn empty(read: ColumnSet) -> Values {
        Values {
            by_column: vec![None; FileUpdateColumn::ALL.len()],
            read,
        }
    }

    pub(super) fn get(&self, column: FileUpdateColumn) -> Option<&str> {
        self.by_column[column.index()].as_deref()
    }

    fn set(&mut self, column: FileUpdateColumn, value: Option<String>) {
        self.by_column[column.index()] = value;
    }
}

/// The columns [`load`] reads when `wanted` are asked for: a whole part at a time. The plain columns of the
/// employee row always come along (one query for everybody).
pub(super) fn read_with(wanted: ColumnSet) -> ColumnSet {
    let all = FileUpdateColumn::ALL.iter().copied();
    let numbers = wanted.columns().any(FileUpdateColumn::masked);
    ColumnSet::of(
        &all.filter(|column| match column.writer() {
            Writer::Home | Writer::Emergency => wanted.writes(column.writer()),
            Writer::Contact | Writer::Record | Writer::WherePaid => !column.masked() || numbers,
        })
        .collect::<Vec<_>>(),
    )
}

/// The values of `ids` for the parts `wanted` touches. An id that is no employee of the company is absent.
pub(super) async fn load(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    ids: &[Uuid],
    wanted: ColumnSet,
) -> Result<HashMap<Uuid, Values>, AppError> {
    use FileUpdateColumn as C;
    let read = read_with(wanted);
    let rows = sqlx::query(
        "SELECT id, work_email, work_phone, work_phone_extension, mobile, salary_destination, foreign_bank_bic, \
           foreign_bank_name, iban_enc, payroll_card_number_enc, foreign_account_enc \
         FROM employees WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read employees for a file update"))?;
    let mut out = HashMap::with_capacity(rows.len());
    for row in &rows {
        let decode = || query_failed("decode employee for a file update");
        let id: Uuid = row.try_get("id").map_err(decode())?;
        let mut values = Values::empty(read);
        for (column, name) in [
            (C::WorkEmail, "work_email"),
            (C::WorkPhone, "work_phone"),
            (C::WorkPhoneExtension, "work_phone_extension"),
            (C::Mobile, "mobile"),
            (C::SalaryDestination, "salary_destination"),
            (C::ForeignBankBic, "foreign_bank_bic"),
            (C::ForeignBankName, "foreign_bank_name"),
        ] {
            values.set(column, row.try_get(name).map_err(decode())?);
        }
        if read.has(C::Iban) {
            let sealed = |name: &str| -> Result<Option<Vec<u8>>, AppError> {
                row.try_get(name).map_err(decode())
            };
            let (iban, card, foreign) = (
                sealed("iban_enc")?,
                sealed("payroll_card_number_enc")?,
                sealed("foreign_account_enc")?,
            );
            let iban = IBAN.open_opt(keyring, tx, id, iban.as_deref()).await?;
            values.set(C::Iban, iban);
            let card = PAYROLL_CARD_NUMBER
                .open_opt(keyring, tx, id, card.as_deref())
                .await?;
            values.set(C::PayrollCardNumber, card);
            let foreign = FOREIGN_ACCOUNT
                .open_opt(keyring, tx, id, foreign.as_deref())
                .await?;
            values.set(C::ForeignAccount, foreign);
        }
        out.insert(id, values);
    }
    if read.has(C::PersonalEmail) {
        for (id, values) in &mut out {
            let stored = home::find(tx, keyring, *id).await?.map(|(_, home)| home);
            let Some(stored) = stored else { continue };
            values.set(C::PersonalEmail, stored.personal_email);
            let address = stored.national_address.unwrap_or_default();
            values.set(C::AddressBuildingNo, address.building_no);
            values.set(C::AddressStreet, address.street);
            values.set(C::AddressDistrict, address.district);
            values.set(C::AddressCity, address.city);
            values.set(C::AddressPostalCode, address.postal_code);
            values.set(C::AddressAdditionalNo, address.additional_no);
            values.set(C::AddressShort, address.short_address);
        }
    }
    if read.has(C::EmergencyName) {
        for (id, values) in &mut out {
            let Some(contact) = emergency::first(tx, keyring, *id).await? else {
                continue;
            };
            values.set(C::EmergencyName, Some(contact.name));
            values.set(
                C::EmergencyRelationship,
                Some(contact.relationship.db_value().to_owned()),
            );
            values.set(C::EmergencyPhone, Some(contact.phone));
        }
    }
    Ok(out)
}

/// The version of the stamp format.
const STAMP_VERSION: &str = "1";
/// Bytes of the MAC a stamp carries.
const STAMP_BYTES: usize = 16;
/// The domain of the MAC: no stored column has this name, so a stamp is never a search index of anything.
const STAMP_DOMAIN: ColumnRef<'static> = ColumnRef {
    table: "employees",
    column: "file_update_stamp",
};

/// What the MAC is taken over: the employee, the columns and their whole values.
fn stamp_message(employee_id: Uuid, covered: ColumnSet, values: &Values) -> Vec<u8> {
    let mut message = Vec::with_capacity(256);
    message.extend_from_slice(employee_id.as_bytes());
    message.extend_from_slice(&covered.0.to_be_bytes());
    for column in covered.columns() {
        message.push(0x1f);
        match values.get(column) {
            None => message.push(0),
            Some(value) => {
                message.push(1);
                message.extend_from_slice(value.as_bytes());
            }
        }
    }
    message
}

fn stamp_text(covered: ColumnSet, mac: &[u8]) -> String {
    let hex: String = mac[..STAMP_BYTES]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{STAMP_VERSION}-{:x}-{hex}", covered.0)
}

/// The columns a stamp says it covers; `None` for a text that is no stamp.
pub(super) fn stamp_columns(stamp: &str) -> Option<ColumnSet> {
    let mut parts = stamp.split('-');
    let (Some(version), Some(columns), Some(mac), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let hex = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_hexdigit());
    if version != STAMP_VERSION || !hex(columns) || columns.len() > 8 {
        return None;
    }
    if mac.len() != STAMP_BYTES * 2 || !hex(mac) {
        return None;
    }
    ColumnSet::from_bits(u32::from_str_radix(columns, 16).ok()?)
}

/// The stamp of a row of the export: `values` must hold every column of `covered`.
pub(super) async fn stamp(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    employee_id: Uuid,
    covered: ColumnSet,
    values: &Values,
) -> Result<String, AppError> {
    let message = stamp_message(employee_id, covered, values);
    let index = crypto::keyring(keyring)?
        .blind_index(tx, STAMP_DOMAIN, &message)
        .await?;
    Ok(stamp_text(covered, &index.mac))
}

/// True when `stamp` (a text [`stamp_columns`] accepts) is the stamp of `values` as they are now, under the
/// active key or one that still reads (a file exported before a key rotation stays good).
pub(super) async fn stamp_is_current(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    employee_id: Uuid,
    stamp: &str,
    values: &Values,
) -> Result<bool, AppError> {
    let Some(covered) = stamp_columns(stamp) else {
        return Ok(false);
    };
    let message = stamp_message(employee_id, covered, values);
    let candidates = crypto::keyring(keyring)?
        .blind_index_candidates(tx, STAMP_DOMAIN, &message)
        .await?;
    let given = stamp.to_ascii_lowercase();
    Ok(candidates
        .iter()
        .any(|index| stamp_text(covered, &index.mac) == given))
}

#[cfg(test)]
mod tests {
    use super::*;
    use FileUpdateColumn as C;

    #[test]
    fn a_stamp_names_its_columns_and_nothing_else_is_a_stamp() {
        let covered = ColumnSet::of(&[C::WorkEmail, C::Iban]);
        let text = stamp_text(covered, &[0xab; 32]);
        assert_eq!(text, format!("1-{:x}-{}", covered.0, "ab".repeat(16)));
        assert_eq!(stamp_columns(&text), Some(covered));
        for bad in [
            "",
            "1-1",
            "2-1-abababababababababababababababab",
            "1-0-abababababababababababababababab",
            "1-zz-abababababababababababababababab",
            "1-1-abab",
            "1-ffffffff-abababababababababababababababab",
            "1-1-abababababababababababababababab-1",
            "1-+1-abababababababababababababababab",
        ] {
            assert_eq!(stamp_columns(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_message_tells_a_missing_value_from_an_empty_one_and_one_column_from_the_next() {
        let id = Uuid::from_u128(7);
        let covered = ColumnSet::of(&[C::WorkEmail, C::WorkPhone]);
        let with = |email: Option<&str>, phone: Option<&str>| {
            let mut values = Values::empty(covered);
            values.set(C::WorkEmail, email.map(str::to_owned));
            values.set(C::WorkPhone, phone.map(str::to_owned));
            stamp_message(id, covered, &values)
        };
        let base = with(Some("a"), Some("b"));
        assert_ne!(base, with(Some("ab"), None));
        assert_ne!(base, with(Some("a"), None));
        assert_ne!(with(None, Some("a")), with(Some("a"), None));
        assert_ne!(
            base,
            stamp_message(Uuid::from_u128(8), covered, &{
                let mut values = Values::empty(covered);
                values.set(C::WorkEmail, Some("a".to_owned()));
                values.set(C::WorkPhone, Some("b".to_owned()));
                values
            })
        );
        // A column that is not covered does not count.
        let mut other = Values::empty(covered);
        other.set(C::WorkEmail, Some("a".to_owned()));
        other.set(C::WorkPhone, Some("b".to_owned()));
        other.set(C::Mobile, Some("0500000000".to_owned()));
        assert_eq!(base, stamp_message(id, covered, &other));
    }

    #[test]
    fn a_part_is_read_whole() {
        let read = read_with(ColumnSet::of(&[C::AddressCity]));
        assert!(read.has(C::PersonalEmail) && read.has(C::AddressShort));
        assert!(read.has(C::WorkEmail) && read.has(C::SalaryDestination));
        assert!(!read.has(C::EmergencyName) && !read.has(C::Iban));
        let numbers = read_with(ColumnSet::of(&[C::PayrollCardNumber]));
        assert!(numbers.has(C::Iban) && numbers.has(C::ForeignAccount));
        assert!(!numbers.has(C::PersonalEmail));
    }
}
