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
//! - the wage registered at GOSI, per part as GOSI shows it (basic, housing, monthly commission) and their total, with
//!   the day HR confirmed it (T-0116 q788-1, knowledge/payroll-exports-and-part-time.md §11.3). The Mudad pre-check
//!   compares the WPS basic with the GOSI basic and with the total. A row from before the split may hold only the
//!   total: the pre-check then cannot check the +20 % band.
//! - T-0291: is he registered at GOSI, his number there (sealed), since when, and is he a pensioner. A fact that is not
//!   recorded changes nothing in the calculation (`payroll::gosi`). A change of one of these, or of `gosi_prior_periods`,
//!   needs a reason, and marks his calculated open runs ([`OpenPayRuns`]); it calculates nothing by itself.
//!
//! Read with `people.employee.read`, replaced with `people.employee.write`. The read shows the account numbers
//! (IBAN, payroll card, foreign account) and the number at GOSI MASKED: last 4 characters only (T-0116 s788-1, ADR-0013). The whole number is
//! shown by [`reveal`], one field at a time, with its own right `people.payroll_details.reveal`; every reveal is
//! audited with who, whom and which field, never the value. The bank file reads the numbers on the server side
//! (`crate::payroll::bank_details`). The card number and the foreign account are sealed per row and never logged or
//! audited: the audit row of a change names only which fields changed. A change of where the money goes tells the
//! employee and HR as an IBAN change does (BANK_ACCOUNT_CHANGED, T-0130 D6).

use std::future::Future;
use std::pin::Pin;

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::common::{Check, compact_upper, db_text, query_failed, write_failed};
use crate::crypto::{IBAN, SealedText};
use crate::insurance_dates::{DatedFacts, MAX_EARLIER, Timeline};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE, PAYROLL_DETAILS_REVEAL};

pub const PAYROLL_DETAILS_UPDATE: Action = Action::new("people.employee.payroll_details.update");
/// One whole account number shown to a reader (s788-1): who, whom, which field; never the value.
pub const PAYROLL_DETAILS_REVEALED: Action = Action::new("people.employee.payroll_details.reveal");

pub(crate) const PAYROLL_CARD_NUMBER: SealedText = SealedText {
    table: "employees",
    column: "payroll_card_number_enc",
};
pub(crate) const FOREIGN_ACCOUNT: SealedText = SealedText {
    table: "employees",
    column: "foreign_account_enc",
};

pub(crate) const GOSI_NUMBER: SealedText = SealedText {
    table: "employees",
    column: "gosi_number_enc",
};

/// What a Saudi is at GOSI (T-0291).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GosiCase {
    /// A contributor like everybody.
    Active,
    /// He draws a pension and works again.
    Pensioner,
}

db_text!(GosiCase {
    Active => "ACTIVE",
    Pensioner => "PENSIONER",
});

/// What becomes of facts that begin after the day new ones are recorded from (T-0291, q1078-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GosiLaterFacts {
    /// The new facts hold until the first of them begins.
    Keep,
    /// They are taken away: the new facts hold from their day on.
    Drop,
}

/// The facts at GOSI that hold from one month until the next entry (T-0291).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GosiDatedFacts {
    /// The first day of a month; null = from the beginning.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub applies_from: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gosi_registered: Option<bool>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gosi_case: Option<GosiCase>,
    /// The month of today is counted with it.
    pub holds_today: bool,
}

/// A locked month with a payslip of the employee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GosiLockedMonth {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
}

/// The future of [`OpenPayRuns::locked_months`].
pub type LockedMonthsFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<GosiLockedMonth>, AppError>> + Send + 'a>>;

/// The future an [`OpenPayRuns`] returns.
pub type OpenPayRunsFuture<'a> = Pin<Box<dyn Future<Output = Result<(), AppError>> + Send + 'a>>;

/// The payroll runs that a change of these facts reaches (T-0291). People does not know payroll, so the api gives it
/// (`payroll::time_locks::LockedMonths`).
pub trait OpenPayRuns: Send + Sync {
    /// Marks every calculated open run that pays `employee` for the month of `from` or a later one (`None` = for any month) as one
    /// to calculate again, in the caller's transaction. It never waits: 409 PAYROLL_BUSY while one of them is being worked on.
    fn insurance_changed<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employee: Uuid,
        from: Option<NaiveDate>,
    ) -> OpenPayRunsFuture<'a>;

    /// The locked months from that of `from` on (`None` = all) with a payslip of his, oldest first. Nothing changes them but a
    /// correction or a reopening.
    fn locked_months<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employee: Uuid,
        from: Option<NaiveDate>,
    ) -> LockedMonthsFuture<'a>;
}

/// No payroll beside it.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoPayRuns;

impl OpenPayRuns for NoPayRuns {
    fn insurance_changed<'a>(
        &'a self,
        _: &'a mut TenantTx,
        _: Uuid,
        _: Option<NaiveDate>,
    ) -> OpenPayRunsFuture<'a> {
        Box::pin(async { Ok(()) })
    }

    fn locked_months<'a>(
        &'a self,
        _: &'a mut TenantTx,
        _: Uuid,
        _: Option<NaiveDate>,
    ) -> LockedMonthsFuture<'a> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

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

/// Where the salary goes and the GOSI facts of one employee. The account numbers are masked (last 4 characters);
/// [`reveal`] shows one whole.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollDetails {
    pub employee_id: Uuid,
    pub salary_destination: SalaryDestination,
    /// An IBAN is on the employee record (BANK_ACCOUNT_KSA pays into it).
    pub has_iban: bool,
    /// The destination has what the bank file needs (IBAN, card number, foreign account and bank); always false
    /// for CASH.
    pub account_complete: bool,
    /// The IBAN of the employee record, masked: `*` for every character but the last 4.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub iban_masked: Option<String>,
    /// The payroll card number (only with PAYROLL_CARD), masked as `iban_masked`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payroll_card_number_masked: Option<String>,
    /// The foreign account (only with FOREIGN_BANK_ACCOUNT), masked as `iban_masked`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub foreign_account_masked: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub foreign_bank_bic: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub foreign_bank_name: Option<String>,
    /// True = GOSI contribution periods before 2024-07-03 (old law); false = none (new law); null = unknown (the
    /// regime is derived from the hire date).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gosi_prior_periods: Option<bool>,
    /// The basic wage registered at GOSI, halalas (null on a row from before the split: only the total is known).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gosi_registered_basic: Option<Money>,
    /// The housing allowance registered at GOSI, halalas (with the basic).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gosi_registered_housing: Option<Money>,
    /// The monthly commission registered at GOSI, halalas, if any.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gosi_registered_commission: Option<Money>,
    /// The whole wage registered at GOSI, halalas: basic + housing + commission when the parts are known.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gosi_registered_wage: Option<Money>,
    /// When HR last confirmed the registered wage.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gosi_registered_wage_on: Option<CivilDate>,
    /// Is he registered at GOSI (T-0291)? false = no share is calculated, his or the employer's; null = not recorded:
    /// calculated as registered.
    pub gosi_registered: Option<bool>,
    /// His number at GOSI, masked as `iban_masked`. [`reveal`] shows it whole.
    pub gosi_number_masked: Option<String>,
    /// The day he was registered. For the record: no amount follows from it.
    pub gosi_registered_on: Option<CivilDate>,
    /// Saudis only; null = not recorded: calculated as ACTIVE. PENSIONER: only the employer's hazards share, once he has
    /// reached the pension age of his law on the first day of the month; before it, or without a birth date, the usual shares.
    pub gosi_case: Option<GosiCase>,
    /// The first day of the month from which `gosi_registered` and `gosi_case` apply; it may lie ahead, so they are the latest
    /// recorded, not always those of today (`gosi_timeline`). Null = from the beginning. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub gosi_applies_from: Option<CivilDate>,
    /// Everything recorded about `gosi_registered` and `gosi_case`, oldest first; empty when nothing is. A month before the first
    /// entry has nothing recorded. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub gosi_timeline: Vec<GosiDatedFacts>,
    /// Only in the answer of a save that changed these facts or `gosi_prior_periods`: the locked months with a payslip of his from
    /// the first month that reads otherwise. They stay as they were paid; a correction by the data of today settles them. Not sent when
    /// there is none.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gosi_locked_months: Vec<GosiLockedMonth>,
    /// Why `gosi_registered`, `gosi_number`, `gosi_registered_on`, `gosi_case`, `gosi_applies_from`
    /// or `gosi_prior_periods` was last changed.
    pub gosi_change_reason: Option<String>,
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

/// The new payroll details of an employee (full replace). Optional fields may be omitted or null; the two sealed
/// numbers are kept when omitted (the read shows them masked only).
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollDetailsInput {
    /// CASH: 409 `salary_destination` CASH_NOT_EXEMPT while the company has not recorded its exemption
    /// (`payroll.cash_exemption_reference` and `payroll.cash_exemption_date`).
    pub salary_destination: SalaryDestination,
    /// PAYROLL_CARD only (else 400 NOT_FOR_DESTINATION): 20 digits, spaces allowed on input (INVALID_FORMAT).
    /// Omitted: the stored number stays while the destination is PAYROLL_CARD (it is cleared for any other
    /// destination); null clears it. The masked number of a read sent back unchanged is read as omitted.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>))]
    #[serde(default, deserialize_with = "crate::common::present")]
    pub payroll_card_number: Option<Option<String>>,
    /// FOREIGN_BANK_ACCOUNT only (else NOT_FOR_DESTINATION): 1–34 letters and digits, spaces allowed on input; an IBAN
    /// (two letters, two digits, …) must pass its check digits (INVALID_FORMAT). A Saudi IBAN is BANK_ACCOUNT_KSA
    /// (SAUDI_IBAN). Omitted: kept while the destination is FOREIGN_BANK_ACCOUNT; null clears it. The masked number of a
    /// read sent back unchanged is read as omitted.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>))]
    #[serde(default, deserialize_with = "crate::common::present")]
    pub foreign_account: Option<Option<String>>,
    /// FOREIGN_BANK_ACCOUNT only: SWIFT BIC, 8 or 11 characters (INVALID_FORMAT).
    #[serde(default)]
    pub foreign_bank_bic: Option<String>,
    /// FOREIGN_BANK_ACCOUNT only: the bank and branch, 1–140 characters (INVALID_VALUE). Stored and shown in clear:
    /// never put an account, card or identity number here (they go in `foreign_account`, which is sealed).
    #[serde(default)]
    pub foreign_bank_name: Option<String>,
    #[serde(default)]
    pub gosi_prior_periods: Option<bool>,
    /// Halalas ≥ 0 (NEGATIVE), with `gosi_registered_housing` (BOTH_OR_NONE on the one missing).
    #[serde(default)]
    pub gosi_registered_basic: Option<Money>,
    /// Halalas ≥ 0, with `gosi_registered_basic`.
    #[serde(default)]
    pub gosi_registered_housing: Option<Money>,
    /// Halalas ≥ 0; only with the basic and housing (WITHOUT_BASIC).
    #[serde(default)]
    pub gosi_registered_commission: Option<Money>,
    /// The whole registered wage. With the parts it is their sum: omit it, or send the same sum (TOTAL_MISMATCH).
    /// Without the parts: a total alone, as kept from before the split (the +20 % band of the Mudad pre-check stays
    /// unchecked).
    #[serde(default)]
    pub gosi_registered_wage: Option<Money>,
    /// With a registered wage or any of its parts, and only then (BOTH_OR_NONE).
    #[serde(default)]
    pub gosi_registered_wage_on: Option<CivilDate>,
    /// T-0291. This and the next four keep what is recorded when they are left out; null clears it.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<bool>))]
    #[serde(default, deserialize_with = "crate::common::present")]
    pub gosi_registered: Option<Option<bool>>,
    /// 1–15 digits, spaces allowed on input (INVALID_FORMAT); a new one only with `gosi_registered` true
    /// (WITHOUT_REGISTRATION). The masked number of a read sent back unchanged is read as omitted.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>))]
    #[serde(default, deserialize_with = "crate::common::present")]
    pub gosi_number: Option<Option<String>>,
    /// Not after today (IN_FUTURE); a new one only with `gosi_registered` true (WITHOUT_REGISTRATION).
    #[cfg_attr(feature = "openapi", schema(value_type = Option<CivilDate>))]
    #[serde(default, deserialize_with = "crate::common::present")]
    pub gosi_registered_on: Option<Option<CivilDate>>,
    /// Saudis only (NOT_SAUDI).
    #[cfg_attr(feature = "openapi", schema(value_type = Option<GosiCase>))]
    #[serde(default, deserialize_with = "crate::common::present")]
    pub gosi_case: Option<Option<GosiCase>>,
    /// From when `gosi_registered` and `gosi_case` apply: the first day of a month (NOT_MONTH_START), also one ahead. Sent with other
    /// facts, they apply from it and the months before it keep theirs. Sent with the recorded facts, their date is
    /// corrected, unless other facts begin after it (`gosi_later_facts`). Null:
    /// from the beginning, for every month that is not locked; a correction by the data of today or a reopening of a locked month uses
    /// them too. Left out, the recorded date stays; REQUIRED when one is recorded and one of the two facts changes. After 100 changes
    /// kept for earlier months no further one (TOO_MANY).
    #[cfg_attr(feature = "openapi", schema(value_type = Option<CivilDate>))]
    #[serde(default, deserialize_with = "crate::common::present")]
    pub gosi_applies_from: Option<Option<CivilDate>>,
    /// Needed only when facts are recorded that begin after `gosi_applies_from`: else 409 `gosi_later_facts` LATER_FACTS, with one
    /// `gosi_timeline:<first day>` LATER_FACTS for each of them, and nothing is stored.
    #[serde(default)]
    pub gosi_later_facts: Option<GosiLaterFacts>,
    /// 1–500 characters. REQUIRED when one of the five above or `gosi_prior_periods` changes; not stored otherwise.
    #[serde(default)]
    pub gosi_change_reason: Option<String>,
}

impl std::fmt::Debug for PayrollDetailsInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PayrollDetailsInput")
            .field("salary_destination", &self.salary_destination)
            .finish_non_exhaustive()
    }
}

/// What a write does with one sealed number.
#[derive(Clone, PartialEq, Eq)]
enum Change {
    /// Leave the stored ciphertext as it is.
    Keep,
    Clear,
    Set(String),
}

impl Change {
    fn keeps(&self) -> bool {
        *self == Change::Keep
    }

    fn value(&self) -> Option<&str> {
        match self {
            Change::Set(value) => Some(value.as_str()),
            Change::Keep | Change::Clear => None,
        }
    }
}

/// The input after its checks: numbers without spaces, upper case.
#[derive(Clone, PartialEq, Eq)]
struct Valid {
    destination: SalaryDestination,
    card: Change,
    foreign_account: Change,
    bic: Option<String>,
    bank_name: Option<String>,
    prior: Option<bool>,
    basic: Option<i64>,
    housing: Option<i64>,
    commission: Option<i64>,
    wage: Option<i64>,
    wage_on: Option<NaiveDate>,
}

/// What a full-replace write of a masked field means (T-0116 s818-1): the masked value sent back unchanged keeps the
/// stored one (spaces around it ignored, as the document write does, s845-3); anything else is the new value as
/// given.
pub(crate) fn unmask(given: &Option<String>, stored: Option<&str>) -> Option<String> {
    match (given.as_deref(), stored) {
        (Some(given), Some(stored)) if given.trim() == mask(stored) => Some(stored.to_owned()),
        _ => given.clone(),
    }
}

/// A sealed-number field of the payroll-details write with the masked echo of the stored number read as omitted
/// (kept while the destination stays its own); anything else as given.
fn kept_if_echoed(given: &Option<Option<String>>, stored: Option<&str>) -> Option<Option<String>> {
    match (given, stored) {
        (Some(Some(value)), Some(stored)) if value.trim() == mask(stored) => None,
        _ => given.clone(),
    }
}

/// `value` with every character but the last 4 replaced by `*` (all of them when it has 4 or fewer).
pub fn mask(value: &str) -> String {
    let count = value.chars().count();
    let hidden = if count > 4 { count - 4 } else { count };
    value
        .chars()
        .enumerate()
        .map(|(at, c)| if at < hidden { '*' } else { c })
        .collect()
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
        && (!looks_like_iban(value) || kernel::iban::checksum_ok(value))
}

pub(crate) fn is_bic(value: &str) -> bool {
    let bytes = value.as_bytes();
    (bytes.len() == 8 || bytes.len() == 11)
        && bytes[..6].iter().all(u8::is_ascii_uppercase)
        && bytes[6..]
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// The sealed-number change of one field: a value given, null, or omitted (kept only while the destination is the
/// one it belongs to).
fn change_of(
    given: &Option<Option<String>>,
    valid: Option<String>,
    own_destination: bool,
) -> Change {
    match (given, valid) {
        (Some(Some(_)), Some(value)) => Change::Set(value),
        (None, _) if own_destination => Change::Keep,
        _ => Change::Clear,
    }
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
    let is_given = |value: &Option<Option<String>>| matches!(value, Some(Some(_)));
    only(
        &mut check,
        "payroll_card_number",
        PayrollCard,
        is_given(&input.payroll_card_number),
    );
    for (field, given) in [
        ("foreign_account", is_given(&input.foreign_account)),
        ("foreign_bank_bic", input.foreign_bank_bic.is_some()),
        ("foreign_bank_name", input.foreign_bank_name.is_some()),
    ] {
        only(&mut check, field, ForeignBankAccount, given);
    }
    let card = check.opt_format(
        "payroll_card_number",
        &input.payroll_card_number.clone().flatten(),
        compact_upper,
        is_card_number,
    );
    let foreign_account = check.opt_format(
        "foreign_account",
        &input.foreign_account.clone().flatten(),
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
    let (basic, housing, commission, wage) = gosi_wage(&mut check, input);
    let wage_given = [
        input.gosi_registered_basic,
        input.gosi_registered_housing,
        input.gosi_registered_commission,
        input.gosi_registered_wage,
    ]
    .iter()
    .any(Option::is_some);
    if wage_given != input.gosi_registered_wage_on.is_some() {
        check.fail("gosi_registered_wage_on", "BOTH_OR_NONE");
    }
    check.finish()?;
    Ok(Valid {
        destination,
        card: change_of(&input.payroll_card_number, card, destination == PayrollCard),
        foreign_account: change_of(
            &input.foreign_account,
            foreign_account,
            destination == ForeignBankAccount,
        ),
        bic,
        bank_name,
        prior: input.gosi_prior_periods,
        basic,
        housing,
        commission,
        wage,
        wage_on: input.gosi_registered_wage_on.map(|date| date.as_naive()),
    })
}

/// What is recorded about a person at GOSI (T-0291).
#[derive(Clone, Default, PartialEq, Eq)]
struct Insurance {
    registered: Option<bool>,
    number: Option<String>,
    registered_on: Option<NaiveDate>,
    case: Option<GosiCase>,
    /// From when `registered` and `case` apply ([`crate::insurance_dates`]).
    applies_from: Option<NaiveDate>,
}

impl Insurance {
    fn dated(&self) -> DatedFacts {
        DatedFacts {
            from: self.applies_from,
            registered: self.registered,
            case: self.case,
        }
    }
}

/// An [`Insurance`] as the input wants it.
struct InsuranceChange {
    after: Insurance,
    /// The reason, when one of these facts or `gosi_prior_periods` changes.
    reason: Option<String>,
}

fn is_gosi_number(value: &str) -> bool {
    (1..=15).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())
}

/// The facts after the write. What the input leaves out, or sends back as it is recorded, is never judged, so an old
/// record never blocks the save of another field.
fn insurance_change(
    input: &PayrollDetailsInput,
    before: &Stored,
    today: NaiveDate,
) -> Result<InsuranceChange, AppError> {
    let mut check = Check::default();
    let was = &before.insurance;
    let given = kept_if_echoed(&input.gosi_number, was.number.as_deref());
    let number = match &given {
        None => was.number.clone(),
        Some(number) => check.opt_format("gosi_number", number, compact_upper, is_gosi_number),
    };
    let on = input.gosi_registered_on;
    let after = Insurance {
        registered: input.gosi_registered.unwrap_or(was.registered),
        number,
        registered_on: on.map_or(was.registered_on, |on| on.map(|on| on.as_naive())),
        case: input.gosi_case.unwrap_or(was.case),
        applies_from: input
            .gosi_applies_from
            .map_or(was.applies_from, |on| on.map(|on| on.as_naive())),
    };
    if after.applies_from.is_some_and(|on| on.day() != 1) {
        check.fail("gosi_applies_from", "NOT_MONTH_START");
    }
    // q1078-3: other facts under the old date would change months nobody thinks of.
    if was.applies_from.is_some()
        && input.gosi_applies_from.is_none()
        && (after.registered, after.case) != (was.registered, was.case)
    {
        check.fail("gosi_applies_from", "REQUIRED");
    }
    let new_number = after.number.is_some() && after.number != was.number;
    let new_date = after
        .registered_on
        .filter(|on| was.registered_on != Some(*on));
    if after.registered != Some(true) {
        for (field, new) in [
            ("gosi_number", new_number),
            ("gosi_registered_on", new_date.is_some()),
        ] {
            if new {
                check.fail(field, "WITHOUT_REGISTRATION");
            }
        }
    }
    if new_date.is_some_and(|on| on > today) {
        check.fail("gosi_registered_on", "IN_FUTURE");
    }
    if after.case.is_some() && after.case != was.case && before.nationality != "SAU" {
        check.fail("gosi_case", "NOT_SAUDI");
    }
    let mut reason = None;
    if after != *was || input.gosi_prior_periods != before.prior {
        let given = input.gosi_change_reason.as_deref().map(str::trim);
        match given.filter(|text| !text.is_empty()) {
            None => check.fail("gosi_change_reason", "REQUIRED"),
            Some(text) => reason = Some(check.text("gosi_change_reason", text, 500)),
        }
    }
    check.finish()?;
    Ok(InsuranceChange { after, reason })
}

/// The registered GOSI wage of the input: (basic, housing, commission, total). The total is the sum of the parts when
/// they are given, else the total alone (a row from before the split).
fn gosi_wage(
    check: &mut Check,
    input: &PayrollDetailsInput,
) -> (Option<i64>, Option<i64>, Option<i64>, Option<i64>) {
    let basic = input.gosi_registered_basic.map(Money::halalas);
    let housing = input.gosi_registered_housing.map(Money::halalas);
    let commission = input.gosi_registered_commission.map(Money::halalas);
    let total = input.gosi_registered_wage.map(Money::halalas);
    for (field, value) in [
        ("gosi_registered_basic", basic),
        ("gosi_registered_housing", housing),
        ("gosi_registered_commission", commission),
        ("gosi_registered_wage", total),
    ] {
        if value.is_some_and(|value| value < 0) {
            check.fail(field, "NEGATIVE");
        }
    }
    match (basic, housing) {
        (Some(_), None) => check.fail("gosi_registered_housing", "BOTH_OR_NONE"),
        (None, Some(_)) => check.fail("gosi_registered_basic", "BOTH_OR_NONE"),
        _ => {}
    }
    if commission.is_some() && (basic.is_none() || housing.is_none()) {
        check.fail("gosi_registered_commission", "WITHOUT_BASIC");
    }
    let Some((basic_part, housing_part)) = basic.zip(housing) else {
        return (basic, housing, commission, total);
    };
    let sum = basic_part
        .checked_add(housing_part)
        .and_then(|sum| sum.checked_add(commission.unwrap_or(0)));
    match sum {
        None => check.fail("gosi_registered_wage", "OUT_OF_RANGE"),
        Some(sum) if total.is_some_and(|total| total != sum) => {
            check.fail("gosi_registered_wage", "TOTAL_MISMATCH");
        }
        Some(_) => {}
    }
    (basic, housing, commission, sum)
}

/// Needs `people.employee.read`. 404 unknown employee. The account numbers are masked.
pub async fn get(ctx: &Ctx<'_>, employee_id: Uuid) -> Result<PayrollDetails, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    let details = read(&mut tx, ctx, employee_id, false).await?;
    let today = crate::common::today(&mut tx).await?;
    tx.commit().await?;
    Ok(details.view(employee_id, today))
}

/// [`update_marking`] where no payroll stands beside it.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &PayrollDetailsInput,
) -> Result<PayrollDetails, AppError> {
    update_marking(ctx, meta, employee_id, input, &NoPayRuns).await
}

/// Replaces the payroll details. Needs `people.employee.write`. 404 unknown employee; 409 CASH_NOT_EXEMPT (see
/// [`PayrollDetailsInput::salary_destination`]); 409 PAYROLL_BUSY of `runs`, asked only when a fact the insurance shares follow
/// from changes. Audited with the names of the changed fields; of the insurance facts also their values, never the number.
pub async fn update_marking(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &PayrollDetailsInput,
    runs: &dyn OpenPayRuns,
) -> Result<PayrollDetails, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let after = update_in(&mut tx, ctx, meta, employee_id, input, runs).await?;
    tx.commit().await?;
    Ok(after)
}

/// What a file of many employees asks of where one salary goes (T-0151): `None` = leave as it is, `Some(None)` =
/// clear, `Some(Some(_))` = the new value.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct WherePaidChange {
    pub destination: Option<SalaryDestination>,
    pub card: Option<Option<String>>,
    pub foreign_account: Option<Option<String>>,
    pub bic: Option<Option<String>>,
    pub bank_name: Option<Option<String>>,
}

/// [`update`] with only the parts `change` names, in the caller's transaction, after his check of
/// `people.employee.write`: the GOSI facts stay, a number that is not named stays as an omitted one does, and the
/// bank of a foreign account is carried over only while the salary still goes abroad. Every rule is [`update`]'s.
pub(crate) async fn change_in(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    change: &WherePaidChange,
) -> Result<PayrollDetails, AppError> {
    let stored = read(tx, ctx, employee_id, true).await?;
    let destination = change.destination.unwrap_or(stored.destination);
    let abroad = destination == SalaryDestination::ForeignBankAccount;
    let money = |value: Option<i64>| value.map(Money::from_halalas);
    let input = PayrollDetailsInput {
        salary_destination: destination,
        payroll_card_number: change.card.clone(),
        foreign_account: change.foreign_account.clone(),
        foreign_bank_bic: change.bic.clone().unwrap_or(stored.bic.filter(|_| abroad)),
        foreign_bank_name: change
            .bank_name
            .clone()
            .unwrap_or(stored.bank_name.filter(|_| abroad)),
        gosi_prior_periods: stored.prior,
        gosi_registered_basic: money(stored.basic),
        gosi_registered_housing: money(stored.housing),
        gosi_registered_commission: money(stored.commission),
        gosi_registered_wage: money(stored.wage),
        gosi_registered_wage_on: stored.wage_on.map(CivilDate::from_naive),
        gosi_registered: None,
        gosi_number: None,
        gosi_registered_on: None,
        gosi_case: None,
        gosi_applies_from: None,
        gosi_later_facts: None,
        gosi_change_reason: None,
    };
    // The facts of the insurance stay, so no run is reached.
    update_in(tx, ctx, meta, employee_id, &input, &NoPayRuns).await
}

/// [`update`] in the caller's transaction, after his check of `people.employee.write`.
pub(crate) async fn update_in(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &PayrollDetailsInput,
    runs: &dyn OpenPayRuns,
) -> Result<PayrollDetails, AppError> {
    let before = read(tx, ctx, employee_id, true).await?;
    // The masked number of a read sent back unchanged keeps the stored one, as if the key were left out.
    let input = &PayrollDetailsInput {
        payroll_card_number: kept_if_echoed(&input.payroll_card_number, before.card.as_deref()),
        foreign_account: kept_if_echoed(&input.foreign_account, before.foreign.as_deref()),
        ..input.clone()
    };
    let valid = validate(input)?;
    let today = crate::common::today(tx).await?;
    let insurance = insurance_change(input, &before, today)?;
    let dated = before
        .timeline()
        .record(insurance.after.dated(), input.gosi_later_facts)
        .map_err(|days| later_facts(&days))?;
    if dated.earlier.len() > MAX_EARLIER {
        return Err(AppError::validation(vec![crate::common::field_error(
            "gosi_applies_from",
            "TOO_MANY",
        )]));
    }
    // u822-17: a wage is registered on a day that has come. A date already on the record may be sent back as it
    // is (full-replace write), so an old row never blocks the save of another field.
    if let Some(on) = valid.wage_on.filter(|on| before.wage_on != Some(*on))
        && on > today
    {
        return Err(AppError::validation(vec![crate::common::field_error(
            "gosi_registered_wage_on",
            "IN_FUTURE",
        )]));
    }
    if valid.destination == SalaryDestination::Cash
        && before.destination != SalaryDestination::Cash
        && !tenancy::settings::pays_wages_in_cash(tx).await?
    {
        return Err(crate::common::conflict(
            "salary_destination",
            "CASH_NOT_EXEMPT",
            "Salaries are paid in cash only with the company's recorded exemption from paying through a bank.",
        ));
    }
    let card = PAYROLL_CARD_NUMBER
        .seal_opt(ctx.keyring, tx, employee_id, valid.card.value())
        .await?;
    let foreign = FOREIGN_ACCOUNT
        .seal_opt(ctx.keyring, tx, employee_id, valid.foreign_account.value())
        .await?;
    let keeps_number = insurance.after.number == before.insurance.number;
    let new_number = insurance.after.number.as_deref().filter(|_| !keeps_number);
    let number = GOSI_NUMBER
        .seal_opt(ctx.keyring, tx, employee_id, new_number)
        .await?;
    sqlx::query(
        "UPDATE employees SET salary_destination = $3, \
           payroll_card_number_enc = CASE WHEN $14 THEN payroll_card_number_enc ELSE $4 END, \
           foreign_account_enc = CASE WHEN $15 THEN foreign_account_enc ELSE $5 END, \
           foreign_bank_bic = $6, foreign_bank_name = $7, gosi_prior_periods = $8, gosi_registered_wage = $9, \
           gosi_registered_wage_on = $10, gosi_registered_basic = $11, gosi_registered_housing = $12, \
           gosi_registered_commission = $13, gosi_registered = $16, \
           gosi_number_enc = CASE WHEN $17 THEN gosi_number_enc ELSE $18 END, gosi_registered_on = $19, \
           gosi_case = $20, gosi_change_reason = COALESCE($21, gosi_change_reason), gosi_applies_from = $22, \
           gosi_earlier = $23 \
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
    .bind(valid.basic)
    .bind(valid.housing)
    .bind(valid.commission)
    .bind(valid.card.keeps())
    .bind(valid.foreign_account.keeps())
    .bind(dated.now.registered)
    .bind(keeps_number)
    .bind(number)
    .bind(insurance.after.registered_on)
    .bind(dated.now.case.map(GosiCase::db_value))
    .bind(&insurance.reason)
    .bind(dated.now.from)
    .bind(dated.earlier_json())
    .execute(&mut **tx)
    .await
    .map_err(write_failed("update payroll details", &[]))?;
    let after = read(tx, ctx, employee_id, false).await?;
    let changed = changed_fields(&before, &after);
    // His periods before the new law have no date: they decide every month.
    let changed_from = if before.prior == after.prior {
        before.timeline().first_change(&after.timeline())
    } else {
        Some(None)
    };
    let mut locked = Vec::new();
    if let Some(from) = changed_from {
        runs.insurance_changed(tx, employee_id, from).await?;
        locked = runs.locked_months(tx, employee_id, from).await?;
    }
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
                tx,
                employee_id,
                ctx.caller.principal.membership_id,
            )
            .await?;
        }
        let mut was = json!({ "salary_destination": before.destination });
        let mut is = json!({
            "salary_destination": after.destination,
            "changed_fields": changed,
        });
        if let Some(reason) = &insurance.reason {
            was["insurance"] = insurance_audit(&before);
            is["insurance"] = insurance_audit(&after);
            is["insurance"]["reason"] = json!(reason);
        }
        audit::record(
            tx,
            &Actor::from_principal(&ctx.caller.principal),
            meta,
            AuditEvent {
                action: PAYROLL_DETAILS_UPDATE,
                entity_type: "employee",
                entity_id: Some(employee_id),
                before: Some(was),
                after: Some(is),
            },
        )
        .await?;
    }
    Ok(PayrollDetails {
        gosi_locked_months: locked,
        ..after.view(employee_id, today)
    })
}

/// 409: facts begin after the day the new ones are recorded from, and nobody said what becomes of them.
fn later_facts(days: &[NaiveDate]) -> AppError {
    let named: Vec<String> = days.iter().map(ToString::to_string).collect();
    let mut error = crate::common::conflict(
        "gosi_later_facts",
        "LATER_FACTS",
        &format!(
            "Other facts are recorded from {}. Say whether they stay (KEEP) or go (DROP).",
            named.join(", ")
        ),
    );
    let fields = days
        .iter()
        .map(|day| crate::common::field_error(format!("gosi_timeline:{day}"), "LATER_FACTS"));
    error.details.extend(fields);
    error
}

/// Another nationality (q1064-4): the case is a fact of a Saudi. Left behind it would say nothing now and take his shares away
/// the day he is a Saudi again, so it is cleared for every month, and audited as a change of the payroll details.
pub(crate) async fn forget_case(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
) -> Result<(), AppError> {
    let before = read(tx, ctx, employee_id, true).await?;
    let cleared = before.timeline().without_case();
    if cleared == before.timeline() {
        return Ok(());
    }
    // The reason HR wrote was that of the case; the audit log explains what is left.
    sqlx::query(
        "UPDATE employees SET gosi_case = NULL, gosi_change_reason = NULL, gosi_earlier = $3 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(cleared.earlier_json())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("clear the insurance case"))?;
    let after = read(tx, ctx, employee_id, false).await?;
    let mut is = json!({
        "changed_fields": changed_fields(&before, &after),
        "insurance": insurance_audit(&after),
    });
    is["insurance"]["reason"] = json!("NATIONALITY_CHANGED");
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action: PAYROLL_DETAILS_UPDATE,
            entity_type: "employee",
            entity_id: Some(employee_id),
            before: Some(json!({ "insurance": insurance_audit(&before) })),
            after: Some(is),
        },
    )
    .await?;
    Ok(())
}

/// The insurance facts for the audit log: the number only as recorded or not.
fn insurance_audit(stored: &Stored) -> serde_json::Value {
    let of = &stored.insurance;
    json!({
        "prior_periods": stored.prior,
        "registered": of.registered,
        "number_recorded": of.number.is_some(),
        "registered_on": of.registered_on.map(CivilDate::from_naive),
        "case": of.case,
        "applies_from": of.applies_from.map(CivilDate::from_naive),
        "earlier": stored.earlier,
    })
}

/// A number [`reveal`] shows whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayrollNumberField {
    /// The IBAN of the employee record.
    Iban,
    PayrollCardNumber,
    ForeignAccount,
    /// The number of the employee at GOSI (T-0291).
    GosiNumber,
}

impl PayrollNumberField {
    const fn code(self) -> &'static str {
        match self {
            PayrollNumberField::Iban => "IBAN",
            PayrollNumberField::PayrollCardNumber => "PAYROLL_CARD_NUMBER",
            PayrollNumberField::ForeignAccount => "FOREIGN_ACCOUNT",
            PayrollNumberField::GosiNumber => "GOSI_NUMBER",
        }
    }
}

/// Which number to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollNumberRevealInput {
    pub field: PayrollNumberField,
}

/// One whole account number of an employee (personal data: never cached, never logged).
#[derive(Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollNumberRevealed {
    pub employee_id: Uuid,
    pub field: PayrollNumberField,
    /// The whole number; null when none is recorded.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub value: Option<String>,
}

impl std::fmt::Debug for PayrollNumberRevealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PayrollNumberRevealed")
            .field("employee_id", &self.employee_id)
            .field("field", &self.field)
            .finish_non_exhaustive()
    }
}

/// Shows one account number whole (s788-1). Needs `people.payroll_details.reveal` and `people.employee.read`, both
/// for the whole company. 404 unknown employee. Every call is audited (`people.employee.payroll_details.reveal`
/// on the employee, by the caller: the field and whether a number was recorded, never the number).
pub async fn reveal(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &PayrollNumberRevealInput,
) -> Result<PayrollNumberRevealed, AppError> {
    let mut tx = ctx.begin(PAYROLL_DETAILS_REVEAL).await?;
    ctx.caller.require(&mut tx, EMPLOYEE_READ).await?;
    let stored = read(&mut tx, ctx, employee_id, false).await?;
    let value = match input.field {
        PayrollNumberField::Iban => stored.iban,
        PayrollNumberField::PayrollCardNumber => stored.card,
        PayrollNumberField::ForeignAccount => stored.foreign,
        PayrollNumberField::GosiNumber => stored.insurance.number,
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action: PAYROLL_DETAILS_REVEALED,
            entity_type: "employee",
            entity_id: Some(employee_id),
            before: None,
            after: Some(json!({
                "field": input.field.code(),
                "recorded": value.is_some(),
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(PayrollNumberRevealed {
        employee_id,
        field: input.field,
        value,
    })
}

/// The stored payroll details with the numbers opened (server side only: [`Stored::view`] masks them).
#[derive(Clone, PartialEq, Eq)]
struct Stored {
    destination: SalaryDestination,
    iban: Option<String>,
    card: Option<String>,
    foreign: Option<String>,
    bic: Option<String>,
    bank_name: Option<String>,
    prior: Option<bool>,
    basic: Option<i64>,
    housing: Option<i64>,
    commission: Option<i64>,
    wage: Option<i64>,
    wage_on: Option<NaiveDate>,
    nationality: String,
    insurance: Insurance,
    /// The facts of the months before `insurance.applies_from`, oldest first.
    earlier: Vec<DatedFacts>,
    change_reason: Option<String>,
}

impl Stored {
    fn timeline(&self) -> Timeline {
        Timeline {
            earlier: self.earlier.clone(),
            now: self.insurance.dated(),
        }
    }

    /// What is recorded, each with its first day, and which of it counts in the month of `today`.
    fn dated(&self, today: NaiveDate) -> Vec<GosiDatedFacts> {
        let all = self.timeline().all();
        let month = today.with_day(1).unwrap_or(today);
        let held = all
            .iter()
            .rposition(|one| one.from.is_none_or(|from| from <= month));
        all.iter()
            .enumerate()
            .map(|(at, one)| GosiDatedFacts {
                applies_from: one.from.map(CivilDate::from_naive),
                gosi_registered: one.registered,
                gosi_case: one.case,
                holds_today: held == Some(at),
            })
            .collect()
    }

    fn view(self, employee_id: Uuid, today: NaiveDate) -> PayrollDetails {
        let money = |value: Option<i64>| value.map(Money::from_halalas);
        let gosi_timeline = self.dated(today);
        PayrollDetails {
            employee_id,
            salary_destination: self.destination,
            has_iban: self.iban.is_some(),
            account_complete: account_complete(
                self.destination,
                self.iban.is_some(),
                self.card.is_some(),
                self.foreign.is_some() && (self.bic.is_some() || self.bank_name.is_some()),
            ),
            iban_masked: self.iban.as_deref().map(mask),
            payroll_card_number_masked: self.card.as_deref().map(mask),
            foreign_account_masked: self.foreign.as_deref().map(mask),
            foreign_bank_bic: self.bic,
            foreign_bank_name: self.bank_name,
            gosi_prior_periods: self.prior,
            gosi_registered_basic: money(self.basic),
            gosi_registered_housing: money(self.housing),
            gosi_registered_commission: money(self.commission),
            gosi_registered_wage: money(self.wage),
            gosi_registered_wage_on: self.wage_on.map(CivilDate::from_naive),
            gosi_registered: self.insurance.registered,
            gosi_number_masked: self.insurance.number.as_deref().map(mask),
            gosi_registered_on: self.insurance.registered_on.map(CivilDate::from_naive),
            gosi_case: self.insurance.case,
            gosi_applies_from: self.insurance.applies_from.map(CivilDate::from_naive),
            gosi_timeline,
            gosi_locked_months: Vec::new(),
            gosi_change_reason: self.change_reason,
        }
    }
}

/// The names of the fields that differ (never a value: card number and account are personal data).
fn changed_fields(before: &Stored, after: &Stored) -> Vec<&'static str> {
    let (was, is) = (&before.insurance, &after.insurance);
    [
        (
            "salary_destination",
            before.destination != after.destination,
        ),
        ("payroll_card_number", before.card != after.card),
        ("foreign_account", before.foreign != after.foreign),
        ("foreign_bank_bic", before.bic != after.bic),
        ("foreign_bank_name", before.bank_name != after.bank_name),
        ("gosi_prior_periods", before.prior != after.prior),
        ("gosi_registered", was.registered != is.registered),
        ("gosi_number", was.number != is.number),
        ("gosi_registered_on", was.registered_on != is.registered_on),
        ("gosi_case", was.case != is.case),
        ("gosi_applies_from", was.applies_from != is.applies_from),
        ("gosi_earlier", before.earlier != after.earlier),
        (
            "gosi_registered_wage",
            (
                before.basic,
                before.housing,
                before.commission,
                before.wage,
                before.wage_on,
            ) != (
                after.basic,
                after.housing,
                after.commission,
                after.wage,
                after.wage_on,
            ),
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
        "SELECT e.salary_destination, e.iban_enc, e.payroll_card_number_enc, e.foreign_account_enc, \
                e.foreign_bank_bic, e.foreign_bank_name, e.gosi_prior_periods, e.gosi_registered_basic, \
                e.gosi_registered_housing, e.gosi_registered_commission, e.gosi_registered_wage, \
                e.gosi_registered_wage_on, e.nationality, e.gosi_registered, e.gosi_number_enc, e.gosi_registered_on, \
                e.gosi_case, e.gosi_change_reason, e.gosi_applies_from, e.gosi_earlier \
         FROM employees e WHERE e.tenant_id = $1 AND e.id = $2"
    };
}
const READ: &str = read_sql!();
const READ_FOR_UPDATE: &str = concat!(read_sql!(), " FOR UPDATE");

/// Nationality, registered, the sealed number, the date, the case, the reason, from when, and the earlier facts of one row.
type InsuranceRow = (
    String,
    Option<bool>,
    Option<Vec<u8>>,
    Option<NaiveDate>,
    Option<GosiCase>,
    Option<String>,
    Option<NaiveDate>,
    Option<serde_json::Value>,
);

/// The sealed columns and the plain columns of one row.
type StoredRow = (
    String,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Option<String>,
    Option<String>,
    Option<bool>,
    [Option<i64>; 4],
    Option<NaiveDate>,
    InsuranceRow,
);

async fn read(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    employee_id: Uuid,
    for_update: bool,
) -> Result<Stored, AppError> {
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
    let got: StoredRow = (|| -> Result<StoredRow, sqlx::Error> {
        let money = |column: &str| row.try_get::<Option<i64>, _>(column);
        Ok((
            row.try_get("salary_destination")?,
            row.try_get("iban_enc")?,
            row.try_get("payroll_card_number_enc")?,
            row.try_get("foreign_account_enc")?,
            row.try_get("foreign_bank_bic")?,
            row.try_get("foreign_bank_name")?,
            row.try_get("gosi_prior_periods")?,
            [
                money("gosi_registered_basic")?,
                money("gosi_registered_housing")?,
                money("gosi_registered_commission")?,
                money("gosi_registered_wage")?,
            ],
            row.try_get("gosi_registered_wage_on")?,
            (
                row.try_get("nationality")?,
                row.try_get("gosi_registered")?,
                row.try_get("gosi_number_enc")?,
                row.try_get("gosi_registered_on")?,
                row.try_get::<Option<String>, _>("gosi_case")?
                    .as_deref()
                    .map(GosiCase::from_db)
                    .transpose()?,
                row.try_get("gosi_change_reason")?,
                row.try_get("gosi_applies_from")?,
                row.try_get("gosi_earlier")?,
            ),
        ))
    })()
    .map_err(decode)?;
    let (destination, iban, card, foreign, bic, bank_name, prior, wages, wage_on, insurance) = got;
    let (
        nationality,
        registered,
        number,
        registered_on,
        case,
        change_reason,
        applies_from,
        earlier,
    ) = insurance;
    let earlier = Timeline::of(DatedFacts::default(), earlier)
        .map_err(|_| AppError::internal())?
        .earlier;
    let [basic, housing, commission, wage] = wages;
    let iban = IBAN
        .open_opt(ctx.keyring, tx, employee_id, iban.as_deref())
        .await?;
    let card = PAYROLL_CARD_NUMBER
        .open_opt(ctx.keyring, tx, employee_id, card.as_deref())
        .await?;
    let foreign = FOREIGN_ACCOUNT
        .open_opt(ctx.keyring, tx, employee_id, foreign.as_deref())
        .await?;
    let number = GOSI_NUMBER
        .open_opt(ctx.keyring, tx, employee_id, number.as_deref())
        .await?;
    Ok(Stored {
        destination: SalaryDestination::parse(&destination),
        iban,
        card,
        foreign,
        bic,
        bank_name,
        prior,
        basic,
        housing,
        commission,
        wage,
        wage_on,
        nationality,
        insurance: Insurance {
            registered,
            number,
            registered_on,
            case,
            applies_from,
        },
        earlier,
        change_reason,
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
            gosi_registered_basic: None,
            gosi_registered_housing: None,
            gosi_registered_commission: None,
            gosi_registered_wage: None,
            gosi_registered_wage_on: None,
            gosi_registered: None,
            gosi_number: None,
            gosi_registered_on: None,
            gosi_case: None,
            gosi_applies_from: None,
            gosi_later_facts: None,
            gosi_change_reason: None,
        }
    }

    fn stored(nationality: &str, insurance: Insurance) -> Stored {
        Stored {
            destination: SalaryDestination::BankAccountKsa,
            iban: None,
            card: None,
            foreign: None,
            bic: None,
            bank_name: None,
            prior: None,
            basic: None,
            housing: None,
            commission: None,
            wage: None,
            wage_on: None,
            nationality: nationality.to_owned(),
            insurance,
            earlier: Vec::new(),
            change_reason: None,
        }
    }

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    /// (field, code) of what is refused when `input` meets `before` on 2 January 2027; empty = accepted.
    fn refused(input: &PayrollDetailsInput, before: &Stored) -> Vec<(String, String)> {
        insurance_change(input, before, day(2027, 1, 2))
            .err()
            .map(codes)
            .unwrap_or_default()
    }

    fn one(field: &str, code: &str) -> Vec<(String, String)> {
        vec![(field.to_owned(), code.to_owned())]
    }

    /// T-0291: each change of a fact needs a reason; nothing changed needs none and stores none.
    #[test]
    fn a_change_of_an_insurance_fact_needs_a_reason() {
        let bank = || input(SalaryDestination::BankAccountKsa);
        let nobody = stored("SAU", Insurance::default());
        let changes = [
            PayrollDetailsInput {
                gosi_registered: Some(Some(false)),
                ..bank()
            },
            PayrollDetailsInput {
                gosi_case: Some(Some(GosiCase::Pensioner)),
                ..bank()
            },
            PayrollDetailsInput {
                gosi_prior_periods: Some(true),
                ..bank()
            },
            PayrollDetailsInput {
                gosi_registered: Some(Some(true)),
                gosi_number: Some(Some("123 456 789".into())),
                gosi_registered_on: Some(Some(CivilDate::from_ymd(2027, 1, 2).unwrap())),
                ..bank()
            },
        ];
        for change in changes {
            for blank in [None, Some("  ".to_owned())] {
                let without = PayrollDetailsInput {
                    gosi_change_reason: blank,
                    ..change.clone()
                };
                let expected = one("gosi_change_reason", "REQUIRED");
                assert_eq!(refused(&without, &nobody), expected);
            }
            let with = PayrollDetailsInput {
                gosi_change_reason: Some(" As GOSI shows it ".into()),
                ..change
            };
            let change = insurance_change(&with, &nobody, day(2027, 1, 2)).ok();
            let reason = change.and_then(|change| change.reason);
            assert_eq!(reason.as_deref(), Some("As GOSI shows it"));
        }
        let long = PayrollDetailsInput {
            gosi_registered: Some(Some(true)),
            gosi_change_reason: Some("x".repeat(501)),
            ..bank()
        };
        assert_eq!(refused(&long, &nobody)[0].0, "gosi_change_reason");
        let same = PayrollDetailsInput {
            gosi_change_reason: Some("Nothing changed".into()),
            ..bank()
        };
        let change = insurance_change(&same, &nobody, day(2027, 1, 2)).ok();
        assert!(change.is_some_and(|change| change.reason.is_none()));
    }

    /// A client that does not know the facts leaves them out: they stay. Null clears. What is recorded is not judged again.
    #[test]
    fn insurance_facts_left_out_or_sent_back_stay() {
        let recorded = Insurance {
            registered: Some(false),
            number: Some("123456789".into()),
            registered_on: Some(day(2027, 2, 1)),
            case: Some(GosiCase::Pensioner),
            applies_from: None,
        };
        // Not a Saudi any more, no longer registered, and the date lies ahead: all of it from before.
        let before = stored("EGY", recorded.clone());
        let bank = || input(SalaryDestination::BankAccountKsa);
        let echoed = PayrollDetailsInput {
            gosi_registered: Some(Some(false)),
            gosi_number: Some(Some(mask("123456789"))),
            gosi_registered_on: Some(Some(CivilDate::from_ymd(2027, 2, 1).unwrap())),
            gosi_case: Some(Some(GosiCase::Pensioner)),
            ..bank()
        };
        for input in [bank(), echoed] {
            let change = insurance_change(&input, &before, day(2027, 1, 2)).ok();
            let change = change.expect("nothing to refuse");
            assert!(change.after == recorded && change.reason.is_none());
        }
        let cleared = PayrollDetailsInput {
            gosi_registered: Some(None),
            gosi_number: Some(None),
            gosi_registered_on: Some(None),
            gosi_case: Some(None),
            gosi_change_reason: Some("Entered for the wrong person".into()),
            ..bank()
        };
        let change = insurance_change(&cleared, &before, day(2027, 1, 2)).ok();
        assert!(change.is_some_and(|change| change.after == Insurance::default()));
    }

    #[test]
    fn insurance_facts_that_cannot_be_are_refused() {
        let with = |change: fn(&mut PayrollDetailsInput)| {
            let mut input = PayrollDetailsInput {
                gosi_registered: Some(Some(true)),
                gosi_change_reason: Some("As GOSI shows it".into()),
                ..input(SalaryDestination::BankAccountKsa)
            };
            change(&mut input);
            input
        };
        let saudi = stored("SAU", Insurance::default());
        for wrong in ["", "12A4", "1234567890123456"] {
            let mut input = with(|_| {});
            input.gosi_number = Some(Some(wrong.to_owned()));
            let expected = one("gosi_number", "INVALID_FORMAT");
            assert_eq!(refused(&input, &saudi), expected, "{wrong}");
        }
        let tomorrow = with(|i| {
            i.gosi_registered_on = Some(CivilDate::from_ymd(2027, 1, 3));
        });
        assert_eq!(
            refused(&tomorrow, &saudi),
            one("gosi_registered_on", "IN_FUTURE")
        );
        for registered in [Some(None), Some(Some(false)), None] {
            let mut input = with(|i| {
                i.gosi_number = Some(Some("123456789".into()));
                i.gosi_registered_on = Some(CivilDate::from_ymd(2026, 1, 1));
            });
            input.gosi_registered = registered;
            assert_eq!(
                refused(&input, &saudi),
                [
                    one("gosi_number", "WITHOUT_REGISTRATION"),
                    one("gosi_registered_on", "WITHOUT_REGISTRATION")
                ]
                .concat()
            );
        }
        let from = |d| PayrollDetailsInput {
            gosi_applies_from: Some(Some(CivilDate::from_naive(day(2027, 3, d)))),
            ..with(|_| {})
        };
        assert_eq!(
            refused(&from(2), &saudi),
            one("gosi_applies_from", "NOT_MONTH_START")
        );
        // q1078-3: with a date on the record, other facts say from when; another field does not.
        let dated = stored(
            "SAU",
            Insurance {
                registered: Some(true),
                applies_from: Some(day(2027, 3, 1)),
                ..Insurance::default()
            },
        );
        let gone = with(|i| i.gosi_registered = Some(Some(false)));
        assert_eq!(refused(&gone, &dated), one("gosi_applies_from", "REQUIRED"));
        assert_eq!(refused(&with(|_| {}), &dated), []);
        // A month that lies ahead is fine.
        assert_eq!(refused(&from(1), &saudi), []);
        let pensioner = with(|i| i.gosi_case = Some(Some(GosiCase::Pensioner)));
        assert_eq!(refused(&pensioner, &saudi), []);
        let foreigner = stored("EGY", Insurance::default());
        assert_eq!(
            refused(&pensioner, &foreigner),
            one("gosi_case", "NOT_SAUDI")
        );
    }

    fn codes(error: AppError) -> Vec<(String, String)> {
        error
            .details
            .into_iter()
            .map(|d| (d.field, d.code))
            .collect()
    }

    #[test]
    fn a_payroll_card_has_twenty_digits() {
        let ok = PayrollDetailsInput {
            payroll_card_number: Some(Some("1234 5678 9012 3456 7890".into())),
            ..input(SalaryDestination::PayrollCard)
        };
        assert!(validate(&ok).unwrap().card == Change::Set("12345678901234567890".into()));
        let short = PayrollDetailsInput {
            payroll_card_number: Some(Some("123".into())),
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
            payroll_card_number: Some(Some("12345678901234567890".into())),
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
            foreign_account: Some(Some(account.into())),
            foreign_bank_bic: bic.map(Into::into),
            ..input(SalaryDestination::ForeignBankAccount)
        };
        let ok = validate(&foreign("gb82 west 1234 5698 7654 32", Some("westgb2l"))).unwrap();
        assert!(ok.foreign_account == Change::Set("GB82WEST12345698765432".into()));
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
    fn the_gosi_wage_is_stored_by_part_and_their_sum_is_the_total() {
        let money = |halalas| Some(Money::from_halalas(halalas));
        let parts = PayrollDetailsInput {
            gosi_registered_basic: money(1_000_000),
            gosi_registered_housing: money(250_000),
            gosi_registered_commission: money(50_000),
            gosi_registered_wage_on: Some(CivilDate::from_ymd(2026, 1, 1).unwrap()),
            ..input(SalaryDestination::BankAccountKsa)
        };
        let valid = validate(&parts).unwrap();
        assert_eq!(
            (valid.basic, valid.housing, valid.commission, valid.wage),
            (
                Some(1_000_000),
                Some(250_000),
                Some(50_000),
                Some(1_300_000)
            )
        );
        // The same sum may be sent; another is refused.
        let same = PayrollDetailsInput {
            gosi_registered_wage: money(1_300_000),
            ..parts.clone()
        };
        assert!(validate(&same).is_ok());
        let other = PayrollDetailsInput {
            gosi_registered_wage: money(1_250_000),
            ..parts.clone()
        };
        assert_eq!(
            codes(validate(&other).err().unwrap()),
            [("gosi_registered_wage".into(), "TOTAL_MISMATCH".into())]
        );
        // Basic and housing together; a commission only with them.
        let alone = PayrollDetailsInput {
            gosi_registered_housing: None,
            gosi_registered_commission: None,
            ..parts.clone()
        };
        assert_eq!(
            codes(validate(&alone).err().unwrap()),
            [("gosi_registered_housing".into(), "BOTH_OR_NONE".into())]
        );
        let commission = PayrollDetailsInput {
            gosi_registered_basic: None,
            gosi_registered_housing: None,
            ..parts.clone()
        };
        assert_eq!(
            codes(validate(&commission).err().unwrap()),
            [("gosi_registered_commission".into(), "WITHOUT_BASIC".into())]
        );
        // A total alone (a row from before the split) is still accepted.
        let total = PayrollDetailsInput {
            gosi_registered_wage: money(1_250_000),
            gosi_registered_wage_on: parts.gosi_registered_wage_on,
            ..input(SalaryDestination::BankAccountKsa)
        };
        let valid = validate(&total).unwrap();
        assert_eq!((valid.basic, valid.wage), (None, Some(1_250_000)));
        let overflow = PayrollDetailsInput {
            gosi_registered_basic: money(i64::MAX),
            ..parts
        };
        assert_eq!(
            codes(validate(&overflow).err().unwrap()),
            [("gosi_registered_wage".into(), "OUT_OF_RANGE".into())]
        );
    }

    #[test]
    fn an_omitted_number_is_kept_only_for_its_own_destination() {
        let card = input(SalaryDestination::PayrollCard);
        assert!(validate(&card).unwrap().card == Change::Keep);
        let cleared = PayrollDetailsInput {
            payroll_card_number: Some(None),
            ..card
        };
        assert!(validate(&cleared).unwrap().card == Change::Clear);
        // Another destination clears both numbers, omitted or null.
        let bank = validate(&input(SalaryDestination::BankAccountKsa)).unwrap();
        assert!(bank.card == Change::Clear && bank.foreign_account == Change::Clear);
        let foreign = validate(&input(SalaryDestination::ForeignBankAccount)).unwrap();
        assert!(foreign.foreign_account == Change::Keep && foreign.card == Change::Clear);
    }

    #[test]
    fn the_mask_sent_back_keeps_the_stored_value() {
        let stored = Some("SA0380000000608010167519");
        let echo = Some(mask("SA0380000000608010167519"));
        assert_eq!(unmask(&echo, stored).as_deref(), stored);
        // s845-3: spaces around the echo do not make it a new value (as the document write reads it).
        let padded = echo.as_ref().map(|mask| format!(" {mask} "));
        assert_eq!(unmask(&padded, stored).as_deref(), stored);
        let typed = Some("SA4420000001234567891234".to_owned());
        assert_eq!(unmask(&typed, stored), typed);
        assert_eq!(unmask(&None, stored), None);
        // A mask of nothing stored stays as given (and fails the format check).
        assert_eq!(unmask(&echo, None), echo);
    }

    #[test]
    fn a_masked_card_or_account_sent_back_is_read_as_omitted() {
        let stored = Some("12345678901234567890");
        let echo = Some(Some("****************7890".to_owned()));
        assert_eq!(kept_if_echoed(&echo, stored), None);
        let typed = Some(Some("09876543210987654321".to_owned()));
        assert_eq!(kept_if_echoed(&typed, stored), typed);
        assert_eq!(kept_if_echoed(&Some(None), stored), Some(None));
        assert_eq!(kept_if_echoed(&echo, None), echo);
    }

    #[test]
    fn a_number_is_masked_but_its_last_four() {
        assert_eq!(mask("SA0380000000608010167519"), "********************7519");
        assert_eq!(mask("12345678901234567890"), "****************7890");
        assert_eq!(mask("12345"), "*2345");
        assert_eq!(mask("1234"), "****");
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
