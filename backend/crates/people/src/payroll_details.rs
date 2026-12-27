//! Where an employee's salary is paid and his GOSI facts (card T-0244 S8, knowledge/payroll-exports-and-part-time.md
//! D8, D13): read and replaced as one part of the employee file.
//!
//! - `salary_destination`: BANK_ACCOUNT_KSA (the IBAN of the employee record), PAYROLL_CARD (the 20-digit prepaid
//!   record number of a payroll card), FOREIGN_BANK_ACCOUNT (an account at a bank outside the Kingdom: an IBAN of up
//!   to 34 characters or a plain account number, with the bank's SWIFT BIC or its name) or CASH, only while the
//!   company recorded the exemption from paying through a bank (Labor Law Art. 90; the same rule as for payments,
//!   T-0229). An account may be missing (a file can be incomplete): the payroll then reads MISSING_ACCOUNT.
//! - `gosi_prior_periods`: the person had GOSI contribution periods before 2024-07-03 anywhere (old law), or none (new
//!   law); unknown = the regime is derived from the hire date (Social Insurance Law decree M/273 clause Second (1)).
//! - `gosi_registered_wage` (+ the day it was confirmed): the contributory wage registered at GOSI, read by the Mudad
//!   pre-check.
//!
//! Rights as the IBAN of the employee record: read with `people.employee.read`, replaced with `people.employee.write`.
//! The card number and the foreign account are sealed per row (ADR-0013) and never logged or audited: the audit row
//! names only which fields changed. A change of where the money goes tells the employee and HR as an IBAN change does
//! (BANK_ACCOUNT_CHANGED, T-0130 D6).

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, Money};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::common::{Check, compact_upper, db_text, query_failed, write_failed};
use crate::crypto::SealedText;
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const PAYROLL_DETAILS_UPDATE: Action = Action::new("people.employee.payroll_details.update");

pub(crate) const PAYROLL_CARD_NUMBER: SealedText = SealedText {
    table: "employees",
    column: "payroll_card_number_enc",
};
pub(crate) const FOREIGN_ACCOUNT: SealedText = SealedText {
    table: "employees",
    column: "foreign_account_enc",
};

/// Where the salary of an employee is paid (D8).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryDestination {
    /// The Saudi IBAN of the employee record.
    #[default]
    BankAccountKsa,
    /// A payroll card (prepaid account) at the establishment's payroll bank.
    PayrollCard,
    /// An account at a bank outside the Kingdom.
    ForeignBankAccount,
    /// Cash, only with the company's recorded exemption from paying through a bank (Art. 90).
    Cash,
}

db_text!(SalaryDestination {
    BankAccountKsa => "BANK_ACCOUNT_KSA",
    PayrollCard => "PAYROLL_CARD",
    ForeignBankAccount => "FOREIGN_BANK_ACCOUNT",
    Cash => "CASH",
});

impl SalaryDestination {
    /// The stored text, read leniently (the table CHECK allows nothing else).
    pub fn parse(value: &str) -> Self {
        Self::from_db(value).unwrap_or_default()
    }
}

/// Where the salary goes and the GOSI facts of one employee (numbers decrypted for the reader).
#[derive(Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollDetails {
    pub employee_id: Uuid,
    pub salary_destination: SalaryDestination,
    /// An IBAN is on the employee record (BANK_ACCOUNT_KSA pays into it). Never the number here.
    pub has_iban: bool,
    /// The destination has what the bank file needs (IBAN, card number, foreign account and bank); always false
    /// for CASH.
    pub account_complete: bool,
    /// 20 digits; only with PAYROLL_CARD.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payroll_card_number: Option<String>,
    /// Up to 34 letters and digits; only with FOREIGN_BANK_ACCOUNT.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub foreign_account: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub foreign_bank_bic: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub foreign_bank_name: Option<String>,
    /// True = GOSI contribution periods before 2024-07-03 (old law); false = none (new law); null = unknown (the
    /// regime is derived from the hire date).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gosi_prior_periods: Option<bool>,
    /// The contributory wage registered at GOSI, halalas.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gosi_registered_wage: Option<Money>,
    /// When HR last confirmed `gosi_registered_wage`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gosi_registered_wage_on: Option<CivilDate>,
}

impl std::fmt::Debug for PayrollDetails {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PayrollDetails")
            .field("employee_id", &self.employee_id)
            .field("salary_destination", &self.salary_destination)
            .field("account_complete", &self.account_complete)
            .finish_non_exhaustive()
    }
}

/// The new payroll details of an employee (full replace). Optional fields may be omitted or null.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollDetailsInput {
    /// CASH: 409 `salary_destination` CASH_NOT_EXEMPT while the company has not recorded its exemption
    /// (`payroll.cash_exemption_reference` and `payroll.cash_exemption_date`).
    pub salary_destination: SalaryDestination,
    /// PAYROLL_CARD only (else 400 NOT_FOR_DESTINATION): 20 digits, spaces allowed on input (INVALID_FORMAT).
    #[serde(default)]
    pub payroll_card_number: Option<String>,
    /// FOREIGN_BANK_ACCOUNT only (else NOT_FOR_DESTINATION): 1–34 letters and digits, spaces allowed on input; an IBAN
    /// (two letters, two digits, …) must pass its check digits (INVALID_FORMAT). A Saudi IBAN is BANK_ACCOUNT_KSA
    /// (SAUDI_IBAN).
    #[serde(default)]
    pub foreign_account: Option<String>,
    /// FOREIGN_BANK_ACCOUNT only: SWIFT BIC, 8 or 11 characters (INVALID_FORMAT).
    #[serde(default)]
    pub foreign_bank_bic: Option<String>,
    /// FOREIGN_BANK_ACCOUNT only: the bank and branch, 1–140 characters (INVALID_VALUE). Stored and shown in clear:
    /// never put an account, card or identity number here (they go in `foreign_account`, which is sealed).
    #[serde(default)]
    pub foreign_bank_name: Option<String>,
    #[serde(default)]
    pub gosi_prior_periods: Option<bool>,
    /// Halalas ≥ 0 (NEGATIVE); together with `gosi_registered_wage_on` (BOTH_OR_NONE).
    #[serde(default)]
    pub gosi_registered_wage: Option<Money>,
    #[serde(default)]
    pub gosi_registered_wage_on: Option<CivilDate>,
}

impl std::fmt::Debug for PayrollDetailsInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PayrollDetailsInput")
            .field("salary_destination", &self.salary_destination)
            .finish_non_exhaustive()
    }
}

/// The input after its checks: numbers without spaces, upper case.
#[derive(Clone, PartialEq, Eq)]
struct Valid {
    destination: SalaryDestination,
    card: Option<String>,
    foreign_account: Option<String>,
    bic: Option<String>,
    bank_name: Option<String>,
    prior: Option<bool>,
    wage: Option<i64>,
    wage_on: Option<NaiveDate>,
}

/// The check digits of an IBAN (ISO 13616, mod 97 = 1). `value` is compact upper case.
pub(crate) fn iban_checksum_ok(value: &str) -> bool {
    if value.len() < 5 || !value.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    let (head, tail) = value.split_at(4);
    let mut remainder: u32 = 0;
    for byte in tail.bytes().chain(head.bytes()) {
        let digits = if byte.is_ascii_digit() {
            u32::from(byte - b'0')
        } else {
            u32::from(byte - b'A') + 10
        };
        remainder = if digits >= 10 {
            (remainder * 100 + digits) % 97
        } else {
            (remainder * 10 + digits) % 97
        };
    }
    remainder == 1
}

/// Two letters then two digits: the shape of an IBAN.
fn looks_like_iban(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 15
        && bytes[..2].iter().all(u8::is_ascii_uppercase)
        && bytes[2..4].iter().all(u8::is_ascii_digit)
}

fn is_card_number(value: &str) -> bool {
    value.len() == 20 && value.bytes().all(|b| b.is_ascii_digit())
}

fn is_foreign_account(value: &str) -> bool {
    (1..=34).contains(&value.len())
        && value.bytes().all(|b| b.is_ascii_alphanumeric())
        && (!looks_like_iban(value) || iban_checksum_ok(value))
}

pub(crate) fn is_bic(value: &str) -> bool {
    let bytes = value.as_bytes();
    (bytes.len() == 8 || bytes.len() == 11)
        && bytes[..6].iter().all(u8::is_ascii_uppercase)
        && bytes[6..]
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

fn validate(input: &PayrollDetailsInput) -> Result<Valid, AppError> {
    let mut check = Check::default();
    let destination = input.salary_destination;
    let only = |check: &mut Check, field: &str, wanted: SalaryDestination, given: bool| {
        if given && destination != wanted {
            check.fail(field, "NOT_FOR_DESTINATION");
        }
    };
    use SalaryDestination::{ForeignBankAccount, PayrollCard};
    only(
        &mut check,
        "payroll_card_number",
        PayrollCard,
        input.payroll_card_number.is_some(),
    );
    for (field, given) in [
        ("foreign_account", input.foreign_account.is_some()),
        ("foreign_bank_bic", input.foreign_bank_bic.is_some()),
        ("foreign_bank_name", input.foreign_bank_name.is_some()),
    ] {
        only(&mut check, field, ForeignBankAccount, given);
    }
    let card = check.opt_format(
        "payroll_card_number",
        &input.payroll_card_number,
        compact_upper,
        is_card_number,
    );
    let foreign_account = check.opt_format(
        "foreign_account",
        &input.foreign_account,
        compact_upper,
        is_foreign_account,
    );
    if foreign_account
        .as_deref()
        .is_some_and(|account| account.starts_with("SA") && looks_like_iban(account))
    {
        check.fail("foreign_account", "SAUDI_IBAN");
    }
    let bic = check.opt_format(
        "foreign_bank_bic",
        &input.foreign_bank_bic,
        compact_upper,
        is_bic,
    );
    let bank_name = check.opt_text("foreign_bank_name", &input.foreign_bank_name, 140);
    let wage = input.gosi_registered_wage.map(Money::halalas);
    if wage.is_some_and(|wage| wage < 0) {
        check.fail("gosi_registered_wage", "NEGATIVE");
    }
    if wage.is_some() != input.gosi_registered_wage_on.is_some() {
        check.fail("gosi_registered_wage_on", "BOTH_OR_NONE");
    }
    check.finish()?;
    Ok(Valid {
        destination,
        card,
        foreign_account,
        bic,
        bank_name,
        prior: input.gosi_prior_periods,
        wage,
        wage_on: input.gosi_registered_wage_on.map(|date| date.as_naive()),
    })
}

/// Needs `people.employee.read`. 404 unknown employee.
pub async fn get(ctx: &Ctx<'_>, employee_id: Uuid) -> Result<PayrollDetails, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    let details = read(&mut tx, ctx, employee_id, false).await?;
    tx.commit().await?;
    Ok(details)
}

/// Replaces the payroll details. Needs `people.employee.write`. 404 unknown employee; 409 CASH_NOT_EXEMPT (see
/// [`PayrollDetailsInput::salary_destination`]). Audited with the names of the changed fields only.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &PayrollDetailsInput,
) -> Result<PayrollDetails, AppError> {
    let valid = validate(input)?;
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let before = read(&mut tx, ctx, employee_id, true).await?;
    if valid.destination == SalaryDestination::Cash
        && before.salary_destination != SalaryDestination::Cash
        && !tenancy::settings::pays_wages_in_cash(&mut tx).await?
    {
        return Err(crate::common::conflict(
            "salary_destination",
            "CASH_NOT_EXEMPT",
            "Salaries are paid in cash only with the company's recorded exemption from paying through a bank.",
        ));
    }
    let card = PAYROLL_CARD_NUMBER
        .seal_opt(ctx.keyring, &mut tx, employee_id, valid.card.as_deref())
        .await?;
    let foreign = FOREIGN_ACCOUNT
        .seal_opt(
            ctx.keyring,
            &mut tx,
            employee_id,
            valid.foreign_account.as_deref(),
        )
        .await?;
    sqlx::query(
        "UPDATE employees SET salary_destination = $3, payroll_card_number_enc = $4, foreign_account_enc = $5, \
           foreign_bank_bic = $6, foreign_bank_name = $7, gosi_prior_periods = $8, gosi_registered_wage = $9, \
           gosi_registered_wage_on = $10 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(valid.destination.db_value())
    .bind(card)
    .bind(foreign)
    .bind(&valid.bic)
    .bind(&valid.bank_name)
    .bind(valid.prior)
    .bind(valid.wage)
    .bind(valid.wage_on)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("update payroll details", &[]))?;
    let after = read(&mut tx, ctx, employee_id, false).await?;
    let changed = changed_fields(&before, &after);
    if !changed.is_empty() {
        let money_moves = changed.iter().any(|field| {
            matches!(
                *field,
                "salary_destination"
                    | "payroll_card_number"
                    | "foreign_account"
                    | "foreign_bank_bic"
                    | "foreign_bank_name"
            )
        });
        if money_moves {
            crate::directory::notify_bank_change(
                &mut tx,
                employee_id,
                ctx.caller.principal.membership_id,
            )
            .await?;
        }
        audit::record(
            &mut tx,
            &Actor::from_principal(&ctx.caller.principal),
            meta,
            AuditEvent {
                action: PAYROLL_DETAILS_UPDATE,
                entity_type: "employee",
                entity_id: Some(employee_id),
                before: Some(json!({ "salary_destination": before.salary_destination })),
                after: Some(json!({
                    "salary_destination": after.salary_destination,
                    "changed_fields": changed,
                })),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(after)
}

/// The names of the fields that differ (never a value: card number and account are personal data).
fn changed_fields(before: &PayrollDetails, after: &PayrollDetails) -> Vec<&'static str> {
    [
        (
            "salary_destination",
            before.salary_destination != after.salary_destination,
        ),
        (
            "payroll_card_number",
            before.payroll_card_number != after.payroll_card_number,
        ),
        (
            "foreign_account",
            before.foreign_account != after.foreign_account,
        ),
        (
            "foreign_bank_bic",
            before.foreign_bank_bic != after.foreign_bank_bic,
        ),
        (
            "foreign_bank_name",
            before.foreign_bank_name != after.foreign_bank_name,
        ),
        (
            "gosi_prior_periods",
            before.gosi_prior_periods != after.gosi_prior_periods,
        ),
        (
            "gosi_registered_wage",
            before.gosi_registered_wage != after.gosi_registered_wage
                || before.gosi_registered_wage_on != after.gosi_registered_wage_on,
        ),
    ]
    .into_iter()
    .filter_map(|(field, differs)| differs.then_some(field))
    .collect()
}

/// SQL text (a literal, for `concat!`): the destination has what the bank file needs (columns of `employees` as `e`).
/// [`account_complete`] says the same in Rust.
macro_rules! account_complete_sql {
    () => {
        "(CASE e.salary_destination \
           WHEN 'BANK_ACCOUNT_KSA' THEN e.iban_enc IS NOT NULL \
           WHEN 'PAYROLL_CARD' THEN e.payroll_card_number_enc IS NOT NULL \
           WHEN 'FOREIGN_BANK_ACCOUNT' THEN e.foreign_account_enc IS NOT NULL \
                AND (e.foreign_bank_bic IS NOT NULL OR e.foreign_bank_name IS NOT NULL) \
           ELSE false END)"
    };
}
pub(crate) use account_complete_sql;

macro_rules! read_sql {
    () => {
        "SELECT e.salary_destination, e.iban_enc IS NOT NULL AS has_iban, e.payroll_card_number_enc, \
                e.foreign_account_enc, e.foreign_bank_bic, e.foreign_bank_name, e.gosi_prior_periods, \
                e.gosi_registered_wage, e.gosi_registered_wage_on \
         FROM employees e WHERE e.tenant_id = $1 AND e.id = $2"
    };
}
const READ: &str = read_sql!();
const READ_FOR_UPDATE: &str = concat!(read_sql!(), " FOR UPDATE");

async fn read(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    employee_id: Uuid,
    for_update: bool,
) -> Result<PayrollDetails, AppError> {
    let query = if for_update {
        sqlx::query(READ_FOR_UPDATE)
    } else {
        sqlx::query(READ)
    };
    let row = query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read payroll details"))?
        .ok_or_else(AppError::not_found)?;
    let decode = query_failed("decode payroll details");
    let got = (|| -> Result<_, sqlx::Error> {
        let destination: String = row.try_get("salary_destination")?;
        let card: Option<Vec<u8>> = row.try_get("payroll_card_number_enc")?;
        let foreign: Option<Vec<u8>> = row.try_get("foreign_account_enc")?;
        let wage: Option<i64> = row.try_get("gosi_registered_wage")?;
        let wage_on: Option<NaiveDate> = row.try_get("gosi_registered_wage_on")?;
        Ok((
            SalaryDestination::parse(&destination),
            row.try_get::<bool, _>("has_iban")?,
            card,
            foreign,
            row.try_get::<Option<String>, _>("foreign_bank_bic")?,
            row.try_get::<Option<String>, _>("foreign_bank_name")?,
            row.try_get::<Option<bool>, _>("gosi_prior_periods")?,
            wage,
            wage_on,
        ))
    })()
    .map_err(decode)?;
    let (destination, has_iban, card, foreign, bic, bank_name, prior, wage, wage_on) = got;
    let payroll_card_number = PAYROLL_CARD_NUMBER
        .open_opt(ctx.keyring, tx, employee_id, card.as_deref())
        .await?;
    let foreign_account = FOREIGN_ACCOUNT
        .open_opt(ctx.keyring, tx, employee_id, foreign.as_deref())
        .await?;
    let account_complete = account_complete(
        destination,
        has_iban,
        payroll_card_number.is_some(),
        foreign_account.is_some() && (bic.is_some() || bank_name.is_some()),
    );
    Ok(PayrollDetails {
        employee_id,
        salary_destination: destination,
        has_iban,
        account_complete,
        payroll_card_number,
        foreign_account,
        foreign_bank_bic: bic,
        foreign_bank_name: bank_name,
        gosi_prior_periods: prior,
        gosi_registered_wage: wage.map(Money::from_halalas),
        gosi_registered_wage_on: wage_on.map(CivilDate::from_naive),
    })
}

/// [`account_complete_sql`] in Rust.
pub(crate) fn account_complete(
    destination: SalaryDestination,
    has_iban: bool,
    has_card: bool,
    has_foreign: bool,
) -> bool {
    match destination {
        SalaryDestination::BankAccountKsa => has_iban,
        SalaryDestination::PayrollCard => has_card,
        SalaryDestination::ForeignBankAccount => has_foreign,
        SalaryDestination::Cash => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(destination: SalaryDestination) -> PayrollDetailsInput {
        PayrollDetailsInput {
            salary_destination: destination,
            payroll_card_number: None,
            foreign_account: None,
            foreign_bank_bic: None,
            foreign_bank_name: None,
            gosi_prior_periods: None,
            gosi_registered_wage: None,
            gosi_registered_wage_on: None,
        }
    }

    fn codes(error: AppError) -> Vec<(String, String)> {
        error
            .details
            .into_iter()
            .map(|d| (d.field, d.code))
            .collect()
    }

    #[test]
    fn iban_check_digits() {
        // Synthetic numbers with valid check digits (ISO 13616 examples).
        assert!(iban_checksum_ok("GB82WEST12345698765432"));
        assert!(iban_checksum_ok("SA0380000000608010167519"));
        assert!(!iban_checksum_ok("GB82WEST12345698765433"));
        assert!(!iban_checksum_ok("GB8"));
    }

    #[test]
    fn a_payroll_card_has_twenty_digits() {
        let ok = PayrollDetailsInput {
            payroll_card_number: Some("1234 5678 9012 3456 7890".into()),
            ..input(SalaryDestination::PayrollCard)
        };
        assert_eq!(
            validate(&ok).unwrap().card.as_deref(),
            Some("12345678901234567890")
        );
        let short = PayrollDetailsInput {
            payroll_card_number: Some("123".into()),
            ..input(SalaryDestination::PayrollCard)
        };
        assert_eq!(
            codes(validate(&short).err().unwrap()),
            [("payroll_card_number".into(), "INVALID_FORMAT".into())]
        );
    }

    #[test]
    fn fields_of_another_destination_are_refused() {
        let mixed = PayrollDetailsInput {
            payroll_card_number: Some("12345678901234567890".into()),
            foreign_bank_name: Some("Synthetic Bank".into()),
            ..input(SalaryDestination::BankAccountKsa)
        };
        assert_eq!(
            codes(validate(&mixed).err().unwrap()),
            [
                ("payroll_card_number".into(), "NOT_FOR_DESTINATION".into()),
                ("foreign_bank_name".into(), "NOT_FOR_DESTINATION".into()),
            ]
        );
    }

    #[test]
    fn a_foreign_account_is_an_iban_with_check_digits_or_a_plain_number() {
        let foreign = |account: &str, bic: Option<&str>| PayrollDetailsInput {
            foreign_account: Some(account.into()),
            foreign_bank_bic: bic.map(Into::into),
            ..input(SalaryDestination::ForeignBankAccount)
        };
        let ok = validate(&foreign("gb82 west 1234 5698 7654 32", Some("westgb2l"))).unwrap();
        assert_eq!(
            ok.foreign_account.as_deref(),
            Some("GB82WEST12345698765432")
        );
        assert_eq!(ok.bic.as_deref(), Some("WESTGB2L"));
        assert!(validate(&foreign("000123456789", None)).is_ok());
        assert_eq!(
            codes(
                validate(&foreign("GB82WEST12345698765433", Some("WEST")))
                    .err()
                    .unwrap()
            ),
            [
                ("foreign_account".into(), "INVALID_FORMAT".into()),
                ("foreign_bank_bic".into(), "INVALID_FORMAT".into()),
            ]
        );
        assert_eq!(
            codes(
                validate(&foreign("SA0380000000608010167519", None))
                    .err()
                    .unwrap()
            ),
            [("foreign_account".into(), "SAUDI_IBAN".into())]
        );
    }

    #[test]
    fn the_gosi_wage_comes_with_its_date() {
        let half = PayrollDetailsInput {
            gosi_registered_wage: Some(Money::from_halalas(500_000)),
            ..input(SalaryDestination::Cash)
        };
        assert_eq!(
            codes(validate(&half).err().unwrap()),
            [("gosi_registered_wage_on".into(), "BOTH_OR_NONE".into())]
        );
    }

    #[test]
    fn an_account_is_complete_for_its_destination_only() {
        use SalaryDestination::*;
        assert!(account_complete(BankAccountKsa, true, false, false));
        assert!(!account_complete(PayrollCard, true, false, false));
        assert!(account_complete(PayrollCard, false, true, false));
        assert!(!account_complete(ForeignBankAccount, true, true, false));
        assert!(!account_complete(Cash, true, true, true));
    }
}
