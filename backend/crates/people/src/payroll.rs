//! What the payroll module may know about employees (card T-0121), read inside the caller's
//! tenant transaction (module-boundaries rule 2: payroll never queries the people tables):
//! - [`employees_for_period`]: the employees of one legal entity employed in a period, with the
//!   contract that pays them (the latest contract started on or before the period end and not ended
//!   before its start) — no names, no identity numbers;
//! - [`employed_in_period`]: the same people of every legal entity at once, only who and where (T-0278);
//! - [`bank_details`]: where the salary goes (IBAN, payroll card or foreign account by the employee's salary
//!   destination, T-0244 S8) + national id / iqama of employees, decrypted for the WPS bank file ONLY. The caller
//!   must hold the export permission and must never log the values;
//! - [`pay_facts`]: what the payroll summary, the bank file and the Mudad pre-check read of a person as yes / no and
//!   kinds (destination, a complete account, the kind of employment, the GOSI wage): never a number.

use std::collections::{HashMap, HashSet};

use access::Principal;
use audit::{Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use secrets::Keyring;
use sqlx::Row;
use uuid::Uuid;

use crate::common::query_failed;
use crate::contracts::EmploymentKind;
use crate::crypto::{IBAN, IQAMA, NATIONAL_ID, Unopened};
use crate::employees::LIST_COLUMNS_READ;
use crate::insights::{name_columns, to_ref};
use crate::insurance_dates::{DatedFacts, Timeline};
use crate::pay_changes::{PayAmounts, join_pay_on, pay_columns};
use crate::payroll_details::{
    FOREIGN_ACCOUNT, GosiCase, PAYROLL_CARD_NUMBER, SalaryDestination, account_complete_sql,
};

/// The pay of one contract, money in halalas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContractPay {
    pub contract_id: Uuid,
    pub basic_salary: i64,
    pub housing_allowance: i64,
    pub other_allowances: i64,
    pub weekly_hours: i32,
}

/// One employee as payroll sees him.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayrollEmployee {
    pub id: Uuid,
    pub employee_code: String,
    /// ISO 3166-1 alpha-3.
    pub nationality: String,
    pub hire_date: NaiveDate,
    pub end_date: Option<NaiveDate>,
    pub legal_entity_id: Uuid,
    /// The last day of [`Self::contract`], when it has one: nothing dated after it is paid.
    pub contract_end: Option<NaiveDate>,
    /// `None` = no contract covers the period.
    pub contract: Option<ContractPay>,
    /// GOSI contribution periods before 2024-07-03 anywhere (T-0244 S8); `None` = unknown.
    pub gosi_prior_periods: Option<bool>,
    /// Registered at GOSI in the month that was asked for (T-0291, `crate::insurance_dates`); `None` = not recorded.
    pub gosi_registered: Option<bool>,
    /// His case in that month; `None` = not recorded.
    pub gosi_case: Option<GosiCase>,
    pub birth_date: Option<NaiveDate>,
}

impl PayrollEmployee {
    /// A citizen of another state of the Gulf Cooperation Council.
    pub fn is_gcc_national(&self) -> bool {
        crate::overview::GCC.contains(&self.nationality.as_str())
    }
}

/// SQL condition: the employee `e` is one payroll counts as employed at some point in `$3..=$4`. The one rule of
/// [`employees_for_period`] and [`employed_in_period`]. Only literals are joined.
macro_rules! employed_in_period {
    () => {
        " e.hire_date <= $4 AND (e.end_date IS NULL OR e.end_date >= $3) \
           AND (e.status = 'ACTIVE' OR e.end_date IS NOT NULL) "
    };
}

/// Each contract that was entered or changed since `since`: (employee, when, the first
/// day whose pay it may move). Only for saying that a calculated run is out of date; a calculation says what the pay is.
pub async fn changed_since(
    tx: &mut TenantTx,
    since: DateTime<Utc>,
) -> Result<Vec<(Uuid, DateTime<Utc>, NaiveDate)>, AppError> {
    sqlx::query_as(
        "SELECT employee_id, updated_at, start_date FROM contracts WHERE tenant_id = $1 AND updated_at > $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(since)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what changed for a run"))
}

/// (employee, his legal entity) of everybody [`employees_for_period`] gives for `from..=to`, for one legal entity or
/// for all of them in one query.
pub async fn employed_in_period(
    tx: &mut TenantTx,
    legal_entity_id: Option<Uuid>,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<(Uuid, Uuid)>, AppError> {
    sqlx::query_as(concat!(
        "SELECT e.id, e.legal_entity_id FROM employees e \
         WHERE e.tenant_id = $1 AND e.legal_entity_id IS NOT NULL \
           AND ($2::uuid IS NULL OR e.legal_entity_id = $2) AND",
        employed_in_period!(),
        "ORDER BY e.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity_id)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list who is employed in a period"))
}

/// (first day of the month, his legal entity today) of every month from that of `first` to that of `last` in which `employee_id` is
/// employed, oldest first: the rule of [`employed_in_period`], for one person and several months (T-0280).
pub async fn months_employed(
    tx: &mut TenantTx,
    employee_id: Uuid,
    first: NaiveDate,
    last: NaiveDate,
) -> Result<Vec<(NaiveDate, Uuid)>, AppError> {
    sqlx::query_as(
        "SELECT g.month::date, e.legal_entity_id FROM employees e \
         CROSS JOIN LATERAL generate_series(date_trunc('month', $3::date::timestamp), $4::date::timestamp, \
                                            interval '1 month') AS g(month) \
         WHERE e.tenant_id = $1 AND e.id = $2 AND e.legal_entity_id IS NOT NULL \
           AND e.hire_date < (g.month + interval '1 month')::date AND (e.end_date IS NULL OR e.end_date >= g.month::date) \
           AND (e.status = 'ACTIVE' OR e.end_date IS NOT NULL) ORDER BY g.month",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(first)
    .bind(last)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list the months of an employee"))
}

/// Who of `employees` was added to the company's people after `since` (T-0280).
pub async fn recorded_since(
    tx: &mut TenantTx,
    employees: &[Uuid],
    since: DateTime<Utc>,
) -> Result<HashSet<Uuid>, AppError> {
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM employees WHERE tenant_id = $1 AND id = ANY($2) AND created_at > $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(since)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who was added since"))?;
    Ok(rows.into_iter().collect())
}

/// Every employee of `legal_entity_id` employed at some point in `from..=to` (only `employee_id`
/// when given), by employee code.
pub async fn employees_for_period(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
    from: NaiveDate,
    to: NaiveDate,
    employee_id: Option<Uuid>,
) -> Result<Vec<PayrollEmployee>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT e.id, e.employee_code, e.nationality, e.hire_date, e.end_date, e.legal_entity_id, \
                e.gosi_prior_periods, e.gosi_registered, e.gosi_case, e.gosi_applies_from, \
                e.gosi_earlier, e.birth_date, c.id AS contract_id, c.end_date AS contract_end, c.weekly_hours, ",
        pay_columns!("c", "pay"),
        " \
         FROM employees e \
         LEFT JOIN LATERAL ( \
             SELECT id, end_date, basic_salary, housing_allowance, other_allowances, weekly_hours FROM contracts \
             WHERE tenant_id = e.tenant_id AND employee_id = e.id AND start_date <= $4 \
               AND (end_date IS NULL OR end_date >= $3) \
             ORDER BY start_date DESC, created_at DESC LIMIT 1) c ON true ",
        // T-0278: a change from a date counts for the month when it is in force on the last paid day, as a
        // recurring component does (`payroll::components`); one after the last day of the contract never is (q970-4).
        join_pay_on!(
            "e.tenant_id",
            "c.id",
            "LEAST(e.end_date, c.end_date, $4)",
            "pay"
        ),
        " WHERE e.tenant_id = $1 AND e.legal_entity_id = $2 AND",
        employed_in_period!(),
        "AND ($5::uuid IS NULL OR e.id = $5) \
         ORDER BY e.employee_code"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity_id)
    .bind(from)
    .bind(to)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list payroll employees"))?;
    rows.iter()
        .map(|row| {
            let contract_id: Option<Uuid> = row.try_get("contract_id")?;
            let contract = match contract_id {
                Some(contract_id) => Some(ContractPay {
                    contract_id,
                    basic_salary: row.try_get("basic_salary")?,
                    housing_allowance: row.try_get("housing_allowance")?,
                    other_allowances: row.try_get("other_allowances")?,
                    weekly_hours: row.try_get("weekly_hours")?,
                }),
                None => None,
            };
            let now = DatedFacts {
                from: row.try_get("gosi_applies_from")?,
                registered: row.try_get("gosi_registered")?,
                case: row
                    .try_get::<Option<String>, _>("gosi_case")?
                    .as_deref()
                    .map(GosiCase::from_db)
                    .transpose()?,
            };
            let insurance = Timeline::of(now, row.try_get("gosi_earlier")?)
                .map_err(|error| sqlx::Error::Decode(Box::new(error)))?
                .on(from);
            Ok(PayrollEmployee {
                id: row.try_get("id")?,
                employee_code: row.try_get("employee_code")?,
                nationality: row.try_get("nationality")?,
                hire_date: row.try_get("hire_date")?,
                end_date: row.try_get("end_date")?,
                legal_entity_id: row.try_get("legal_entity_id")?,
                contract_end: row.try_get("contract_end")?,
                contract,
                gosi_prior_periods: row.try_get("gosi_prior_periods")?,
                gosi_registered: insurance.registered,
                gosi_case: insurance.case,
                birth_date: row.try_get("birth_date")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode payroll employee"))
}

/// Whether each of `employees` is registered in the social insurance in the month that starts on `month`; `None` when nobody
/// recorded it for that month. Unknown ids are missing (T-0261).
pub async fn registered_in(
    tx: &mut TenantTx,
    employees: &[Uuid],
    month: NaiveDate,
) -> Result<HashMap<Uuid, Option<bool>>, AppError> {
    type Recorded = (
        Uuid,
        Option<bool>,
        Option<NaiveDate>,
        Option<serde_json::Value>,
    );
    let rows: Vec<Recorded> = sqlx::query_as(
        "SELECT id, gosi_registered, gosi_applies_from, gosi_earlier FROM employees \
         WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who is registered in the insurance"))?;
    rows.into_iter()
        .map(|(id, registered, from, earlier)| {
            let now = DatedFacts {
                from,
                registered,
                case: None,
            };
            let timeline =
                Timeline::of(now, earlier).map_err(|error| sqlx::Error::Decode(Box::new(error)))?;
            Ok((id, timeline.on(month).registered))
        })
        .collect::<Result<_, sqlx::Error>>()
        .map_err(query_failed("decode who is registered in the insurance"))
}

/// The days inside each `(employee, first, last)`, after its first, on which another contract or a salary change starts to be in
/// force, and those after the last day of a contract.
pub async fn pay_starts(
    tx: &mut TenantTx,
    spans: &[(Uuid, NaiveDate, NaiveDate)],
) -> Result<Vec<(Uuid, NaiveDate)>, AppError> {
    let ids: Vec<Uuid> = spans.iter().map(|(id, ..)| *id).collect();
    let firsts: Vec<NaiveDate> = spans.iter().map(|(_, first, _)| *first).collect();
    let lasts: Vec<NaiveDate> = spans.iter().map(|(.., last)| *last).collect();
    sqlx::query_as(
        "SELECT s.employee_id, d.day \
         FROM UNNEST($2::uuid[], $3::date[], $4::date[]) AS s (employee_id, first, last) \
         JOIN contracts c ON c.tenant_id = $1 AND c.employee_id = s.employee_id \
         CROSS JOIN LATERAL (SELECT c.start_date AS day UNION SELECT c.end_date + 1 UNION \
                             SELECT p.effective_from FROM contract_pay_changes p \
                             WHERE p.tenant_id = c.tenant_id AND p.contract_id = c.id) AS d \
         WHERE d.day > s.first AND d.day <= s.last",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .bind(&firsts)
    .bind(&lasts)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read when the pay changes in a period"))
}

/// The contract pay in force on a day, for `(employee, day)` pairs with one day for each person; nobody without a contract on
/// that day. The contract of [`employees_for_period`] for a period of that one day.
pub async fn pay_on(
    tx: &mut TenantTx,
    days: &[(Uuid, NaiveDate)],
) -> Result<HashMap<Uuid, PayAmounts>, AppError> {
    let ids: Vec<Uuid> = days.iter().map(|(id, _)| *id).collect();
    let dates: Vec<NaiveDate> = days.iter().map(|(_, day)| *day).collect();
    let rows: Vec<(Uuid, i64, i64, i64)> = sqlx::query_as(concat!(
        "SELECT d.employee_id, ",
        pay_columns!("c", "pay"),
        " FROM UNNEST($2::uuid[], $3::date[]) AS d (employee_id, day) \
         JOIN LATERAL (SELECT id, basic_salary, housing_allowance, other_allowances FROM contracts \
             WHERE tenant_id = $1 AND employee_id = d.employee_id AND start_date <= d.day \
               AND (end_date IS NULL OR end_date >= d.day) \
             ORDER BY start_date DESC, created_at DESC LIMIT 1) c ON true ",
        join_pay_on!("$1", "c.id", "d.day", "pay"),
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .bind(&dates)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the contract pay of a day"))?;
    Ok(rows
        .into_iter()
        .map(|(id, basic_salary, housing_allowance, other_allowances)| {
            let pay = PayAmounts {
                basic_salary,
                housing_allowance,
                other_allowances,
            };
            (id, pay)
        })
        .collect())
}

/// Where one employee's salary goes, decrypted (personal data: never log, never store in clear).
#[derive(Clone, PartialEq, Eq)]
pub enum PayAccount {
    /// A Saudi IBAN (BANK_ACCOUNT_KSA).
    Iban(String),
    /// The 20-digit prepaid record number of a payroll card (PAYROLL_CARD).
    PayrollCard(String),
    /// An account at a bank outside the Kingdom with its SWIFT BIC or, when there is none, the bank's name.
    Foreign {
        account: String,
        bic: Option<String>,
        bank_name: Option<String>,
    },
}

/// Decrypted bank details of one employee (personal data: never log, never store in clear).
#[derive(Clone, PartialEq, Eq)]
pub struct BankDetails {
    pub destination: SalaryDestination,
    /// The account of `destination`; `None` for CASH or when the account is missing (or a foreign account has no
    /// bank).
    pub account: Option<PayAccount>,
    /// National id for Saudis, otherwise the iqama number.
    pub id_number: Option<String>,
}

impl std::fmt::Debug for BankDetails {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BankDetails")
            .field("destination", &self.destination)
            .field("account", &self.account.as_ref().map(|_| "<redacted>"))
            .field("id_number", &self.id_number.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

/// The bank details of `employees` (unknown ids are missing from the map). Opens only the encrypted
/// column of each person's destination, with the tenant keyring.
pub async fn bank_details(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, BankDetails>, AppError> {
    let mut out = HashMap::new();
    for row in sealed_details(tx, employees).await? {
        let id = row.id;
        out.insert(id, row.open(tx, keyring).await?);
    }
    Ok(out)
}

/// The sealed bank details of one employee, as stored.
#[derive(sqlx::FromRow)]
struct SealedDetails {
    id: Uuid,
    salary_destination: String,
    iban_enc: Option<Vec<u8>>,
    payroll_card_number_enc: Option<Vec<u8>>,
    foreign_account_enc: Option<Vec<u8>>,
    foreign_bank_bic: Option<String>,
    foreign_bank_name: Option<String>,
    national_id_enc: Option<Vec<u8>>,
    iqama_number_enc: Option<Vec<u8>>,
}

async fn sealed_details(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<Vec<SealedDetails>, AppError> {
    sqlx::query_as(
        "SELECT id, salary_destination, iban_enc, payroll_card_number_enc, foreign_account_enc, foreign_bank_bic, \
                foreign_bank_name, national_id_enc, iqama_number_enc FROM employees \
         WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read payroll bank details"))
}

impl SealedDetails {
    async fn open(
        self,
        tx: &mut TenantTx,
        keyring: Option<&Keyring>,
    ) -> Result<BankDetails, Unopened> {
        let id = self.id;
        let destination = SalaryDestination::parse(&self.salary_destination);
        let account = match destination {
            SalaryDestination::BankAccountKsa => IBAN
                .try_open(keyring, tx, id, self.iban_enc.as_deref())
                .await?
                .map(PayAccount::Iban),
            SalaryDestination::PayrollCard => PAYROLL_CARD_NUMBER
                .try_open(keyring, tx, id, self.payroll_card_number_enc.as_deref())
                .await?
                .map(PayAccount::PayrollCard),
            SalaryDestination::ForeignBankAccount => {
                let (bic, bank_name) = (self.foreign_bank_bic, self.foreign_bank_name);
                FOREIGN_ACCOUNT
                    .try_open(keyring, tx, id, self.foreign_account_enc.as_deref())
                    .await?
                    .filter(|_| bic.is_some() || bank_name.is_some())
                    .map(|account| PayAccount::Foreign {
                        account,
                        bic,
                        bank_name,
                    })
            }
            SalaryDestination::Cash => None,
        };
        let national = NATIONAL_ID
            .try_open(keyring, tx, id, self.national_id_enc.as_deref())
            .await?;
        let id_number = match national {
            Some(number) => Some(number),
            None => {
                IQAMA
                    .try_open(keyring, tx, id, self.iqama_number_enc.as_deref())
                    .await?
            }
        };
        Ok(BankDetails {
            destination,
            account,
            id_number,
        })
    }
}

/// Where a salary goes and who the person is, masked to the last 4 characters (T-0278 S10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaskedDetails {
    /// The account of his destination: IBAN, payroll card or foreign account; `None` for CASH or when it is missing.
    pub account: Option<String>,
    /// The name, else the BIC, on file for a foreign account; nothing is on file for the others.
    pub bank_name: Option<String>,
    /// The bank of a Saudi IBAN, read from the number (T-0278 S12); `None` when its code is not known.
    pub saudi_bank: Option<kernel::iban::SaudiBank>,
    /// National id, else the iqama number.
    pub id_number: Option<String>,
}

impl MaskedDetails {
    fn of(details: &BankDetails) -> Self {
        use crate::payroll_details::mask;
        let (account, bank_name, saudi_bank) = match &details.account {
            Some(PayAccount::Iban(number)) => {
                (Some(mask(number)), None, kernel::iban::saudi_bank(number))
            }
            // Not an IBAN: its digits name no bank.
            Some(PayAccount::PayrollCard(number)) => (Some(mask(number)), None, None),
            Some(PayAccount::Foreign {
                account,
                bic,
                bank_name,
            }) => (
                Some(mask(account)),
                bank_name.clone().or_else(|| bic.clone()),
                None,
            ),
            None => (None, None, None),
        };
        MaskedDetails {
            account,
            bank_name,
            saudi_bank,
            id_number: details.id_number.as_deref().map(mask),
        }
    }
}

/// [`bank_details`] masked as [`crate::payroll_details::get`] and the list of employees show them, for a list of people who
/// stand in the payroll run `run_id`. The whole numbers never leave this function. `None` for a person whose stored value
/// cannot be opened: the others are still there. The caller has checked [`crate::EMPLOYEE_READ`], the right of those two.
/// Audited like the identity columns of the list of employees: which columns of how many people, never a value.
pub async fn masked_details(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    (principal, meta): (&Principal, &RequestMeta),
    run_id: Uuid,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, Option<MaskedDetails>>, AppError> {
    let mut out = HashMap::new();
    for row in sealed_details(tx, employees).await? {
        let id = row.id;
        let details = match row.open(tx, keyring).await {
            Ok(details) => Some(MaskedDetails::of(&details)),
            Err(Unopened::Unreadable) => {
                tracing::error!(employee_id = %id, "masked details left out of a payroll list");
                None
            }
            Err(Unopened::Failed(error)) => return Err(error),
        };
        out.insert(id, details);
    }
    if !out.is_empty() {
        let after = serde_json::json!({
            "columns": ["ID_NUMBER", "SALARY_ACCOUNT"], "row_count": out.len(), "payroll_run_id": run_id,
        });
        audit::record(
            tx,
            &Actor::from_principal(principal),
            meta,
            AuditEvent {
                action: LIST_COLUMNS_READ,
                entity_type: "employee_list",
                entity_id: None,
                before: None,
                after: Some(after),
            },
        )
        .await?;
    }
    Ok(out)
}

/// The national id, else the iqama number, of each of `employees` masked as in [`masked_details`], for a payroll list that shows
/// nothing else of their identity (T-0291). No account number is opened. Missing from the map: nobody recorded one, or the stored
/// one cannot be opened. The caller has checked [`crate::EMPLOYEE_READ`]. Audited as there.
pub async fn masked_id_numbers(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    (principal, meta): (&Principal, &RequestMeta),
    employees: &[Uuid],
) -> Result<HashMap<Uuid, String>, AppError> {
    type Sealed = Option<Vec<u8>>;
    let rows: Vec<(Uuid, Sealed, Sealed)> = sqlx::query_as(
        "SELECT id, national_id_enc, iqama_number_enc FROM employees WHERE tenant_id = $1 AND id = ANY($2) \
           AND (national_id_enc IS NOT NULL OR iqama_number_enc IS NOT NULL)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the identity numbers of a payroll list"))?;
    let mut out = HashMap::new();
    for (id, national, iqama) in rows {
        let opened = match &national {
            Some(sealed) => NATIONAL_ID.try_open(keyring, tx, id, Some(sealed)).await,
            None => IQAMA.try_open(keyring, tx, id, iqama.as_deref()).await,
        };
        match opened {
            Ok(Some(number)) => {
                out.insert(id, crate::payroll_details::mask(&number));
            }
            Ok(None) => {}
            Err(Unopened::Unreadable) => {
                tracing::error!(employee_id = %id, "identity number left out of a payroll list");
            }
            Err(Unopened::Failed(error)) => return Err(error),
        }
    }
    if !out.is_empty() {
        let after = serde_json::json!({ "columns": ["ID_NUMBER"], "row_count": out.len() });
        audit::record(
            tx,
            &Actor::from_principal(principal),
            meta,
            AuditEvent {
                action: LIST_COLUMNS_READ,
                entity_type: "employee_list",
                entity_id: None,
                before: None,
                after: Some(after),
            },
        )
        .await?;
    }
    Ok(out)
}

/// The bank of each of `employees` whose salary goes to an account at a bank in the Kingdom, read from the number (T-0280 S5).
/// Missing from the map: every other destination, no number, a bank that is not known from it, and a stored number that cannot be
/// opened. The number never leaves this function and no other number is opened, so the read is not audited. The caller has
/// checked [`crate::EMPLOYEE_READ`].
pub async fn saudi_banks(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, kernel::iban::SaudiBank>, AppError> {
    let rows: Vec<(Uuid, String, Vec<u8>)> = sqlx::query_as(
        "SELECT id, salary_destination, iban_enc FROM employees \
         WHERE tenant_id = $1 AND id = ANY($2) AND iban_enc IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the banks of a payroll list"))?;
    let mut banks = HashMap::new();
    for (id, destination, sealed) in rows {
        if SalaryDestination::parse(&destination) != SalaryDestination::BankAccountKsa {
            continue;
        }
        let number = match IBAN.try_open(keyring, tx, id, Some(&sealed)).await {
            Ok(number) => number,
            Err(Unopened::Unreadable) => {
                tracing::error!(employee_id = %id, "bank left out of a payroll list");
                None
            }
            Err(Unopened::Failed(error)) => return Err(error),
        };
        let bank = number.and_then(|number| kernel::iban::saudi_bank(&number));
        if let Some(bank) = bank {
            banks.insert(id, bank);
        }
    }
    Ok(banks)
}

/// What the bank file needs of a person, as yes or no: never the numbers (T-0202).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BankFacts {
    pub has_iban: bool,
    /// A national id or an iqama number, as [`BankDetails::id_number`].
    pub has_id_number: bool,
    /// Where his salary goes (T-0244 S8).
    pub destination: SalaryDestination,
    /// `destination` has what the bank file needs, as [`BankDetails::account`] is `Some`.
    pub account_complete: bool,
}

/// [`BankFacts`] of `employees` (unknown ids are missing). Nothing is decrypted.
pub async fn bank_facts(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, BankFacts>, AppError> {
    let rows: Vec<(Uuid, bool, bool, String, bool)> = sqlx::query_as(concat!(
        "SELECT e.id, e.iban_enc IS NOT NULL, e.national_id_enc IS NOT NULL OR e.iqama_number_enc IS NOT NULL, \
                e.salary_destination, ",
        account_complete_sql!(),
        " FROM employees e WHERE e.tenant_id = $1 AND e.id = ANY($2)"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read payroll bank facts"))?;
    Ok(rows
        .into_iter()
        .map(
            |(id, has_iban, has_id_number, destination, account_complete)| {
                (
                    id,
                    BankFacts {
                        has_iban,
                        has_id_number,
                        destination: SalaryDestination::parse(&destination),
                        account_complete,
                    },
                )
            },
        )
        .collect())
}

/// A contract with a last day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContractEnd {
    pub contract_id: Uuid,
    pub employee_id: Uuid,
    pub end_date: NaiveDate,
}

/// The contracts of `employees` that end before `day` (T-0202), by last day.
pub async fn contracts_ended_before(
    tx: &mut TenantTx,
    employees: &[Uuid],
    day: NaiveDate,
) -> Result<Vec<ContractEnd>, AppError> {
    let rows: Vec<(Uuid, Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT id, employee_id, end_date FROM contracts \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND end_date < $3 ORDER BY end_date, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(day)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read ended contracts"))?;
    Ok(rows
        .into_iter()
        .map(|(contract_id, employee_id, end_date)| ContractEnd {
            contract_id,
            employee_id,
            end_date,
        })
        .collect())
}

/// The terms of the contract that covers a day (T-0152 S2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContractTerms {
    pub contract_id: Uuid,
    /// A fixed term (else indefinite).
    pub fixed_term: bool,
    pub end_date: Option<NaiveDate>,
}

/// The terms of the contract that covers `day`: the contract [`employees_for_period`] pays for a period of that
/// one day (the latest started on or before it and not ended before it). A contract that starts later, for
/// example a renewal already recorded, is not this one. `None` = no contract covers the day.
pub async fn contract_terms_on(
    tx: &mut TenantTx,
    employee_id: Uuid,
    day: NaiveDate,
) -> Result<Option<ContractTerms>, AppError> {
    let row: Option<(Uuid, String, Option<NaiveDate>)> = sqlx::query_as(
        "SELECT id, contract_type, end_date FROM contracts \
         WHERE tenant_id = $1 AND employee_id = $2 AND start_date <= $3 AND (end_date IS NULL OR end_date >= $3) \
         ORDER BY start_date DESC, created_at DESC LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(day)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read contract terms"))?;
    Ok(
        row.map(|(contract_id, contract_type, end_date)| ContractTerms {
            contract_id,
            fixed_term: crate::contracts::ContractType::from_db(&contract_type)
                == crate::contracts::ContractType::Fixed,
            end_date,
        }),
    )
}

/// What the payroll table shows about a person next to the amounts (T-0198), as recorded today.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayrollRowFacts {
    pub employee_id: Uuid,
    pub employee_code: String,
    pub full_name_ar: String,
    pub full_name_en: String,
    pub org_unit_id: Option<Uuid>,
    /// The position.
    pub job_title_id: Option<Uuid>,
    pub work_location_id: Option<Uuid>,
    /// (Arabic, English) name of the org unit.
    pub org_unit: Option<(String, String)>,
    /// (Arabic, English) title of the position.
    pub job_title: Option<(String, String)>,
    /// ISO 3166-1 alpha-3.
    pub nationality: String,
    pub hire_date: NaiveDate,
    /// The last day of his employment, when it is recorded (T-0278 S10).
    pub end_date: Option<NaiveDate>,
    /// (Arabic, English) name of the business unit (T-0278 S10).
    pub business_unit: Option<(String, String)>,
    pub business_unit_id: Option<Uuid>,
    /// (Arabic, English) name of the work location (T-0278).
    pub work_location: Option<(String, String)>,
    /// The kind of his latest contract that has started by today; `None` without one (T-0278).
    pub employment_kind: Option<EmploymentKind>,
    /// An IBAN is on file. Never the number itself.
    pub has_iban: bool,
    /// Where his salary goes (T-0244 S8).
    pub salary_destination: SalaryDestination,
    /// `salary_destination` has what the bank file needs (never true for CASH).
    pub account_complete: bool,
    /// The wage registered at GOSI is recorded in his file (T-0280 S6b). Never the wage itself.
    pub insurance_registered: bool,
}

/// The row facts of `employees`, by employee code (unknown ids are left out). No permission check: the
/// caller checks its own.
pub async fn row_facts(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<Vec<PayrollRowFacts>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        name_columns!(),
        ", o.name_ar AS unit_ar, o.name_en AS unit_en, p.title_ar, p.title_en, \
                l.name_ar AS location_ar, l.name_en AS location_en, c.employment_kind, \
                e.org_unit_id, e.position_id, e.work_location_id, e.end_date, e.business_unit_id, b.name_ar AS business_ar, b.name_en AS business_en, \
                e.nationality, e.hire_date, e.gosi_registered_wage IS NOT NULL AS insured, e.iban_enc IS NOT NULL AS has_iban, e.salary_destination, ",
        account_complete_sql!(),
        " AS account_complete \
         FROM employees e \
         LEFT JOIN org_units o ON o.tenant_id = e.tenant_id AND o.id = e.org_unit_id \
         LEFT JOIN positions p ON p.tenant_id = e.tenant_id AND p.id = e.position_id \
         LEFT JOIN work_locations l ON l.tenant_id = e.tenant_id AND l.id = e.work_location_id \
         LEFT JOIN business_units b ON b.tenant_id = e.tenant_id AND b.id = e.business_unit_id \
         LEFT JOIN LATERAL ( \
             SELECT employment_kind FROM contracts \
             WHERE tenant_id = e.tenant_id AND employee_id = e.id \
               AND start_date <= (now() AT TIME ZONE 'Asia/Riyadh')::date \
             ORDER BY start_date DESC, created_at DESC LIMIT 1) c ON true \
         WHERE e.tenant_id = $1 AND e.id = ANY($2) ORDER BY e.employee_code"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read payroll row facts"))?;
    rows.iter()
        .map(|row| {
            let pair = |ar: &str, en: &str| -> Result<Option<(String, String)>, sqlx::Error> {
                let (ar, en): (Option<String>, Option<String>) =
                    (row.try_get(ar)?, row.try_get(en)?);
                Ok(ar.zip(en))
            };
            let person = to_ref(row)?;
            let kind: Option<String> = row.try_get("employment_kind")?;
            Ok(PayrollRowFacts {
                employee_id: person.id,
                employee_code: person.employee_code,
                full_name_ar: person.full_name_ar,
                full_name_en: person.full_name_en,
                org_unit_id: row.try_get("org_unit_id")?,
                job_title_id: row.try_get("position_id")?,
                work_location_id: row.try_get("work_location_id")?,
                org_unit: pair("unit_ar", "unit_en")?,
                job_title: pair("title_ar", "title_en")?,
                nationality: row.try_get("nationality")?,
                hire_date: row.try_get("hire_date")?,
                end_date: row.try_get("end_date")?,
                business_unit: pair("business_ar", "business_en")?,
                business_unit_id: row.try_get("business_unit_id")?,
                work_location: pair("location_ar", "location_en")?,
                employment_kind: kind.as_deref().map(EmploymentKind::from_db),
                has_iban: row.try_get("has_iban")?,
                salary_destination: SalaryDestination::parse(
                    &row.try_get::<String, _>("salary_destination")?,
                ),
                account_complete: row.try_get("account_complete")?,
                insurance_registered: row.try_get("insured")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode payroll row facts"))
}

/// Whether the company has every one of these org units, of these work locations, and of these business units (T-0280 S6).
pub async fn places_known(
    tx: &mut TenantTx,
    org_units: &[Uuid],
    work_locations: &[Uuid],
    business_units: &[Uuid],
) -> Result<(bool, bool, bool), AppError> {
    sqlx::query_as(
        "SELECT NOT EXISTS (SELECT 1 FROM unnest($2::uuid[]) AS asked(id) WHERE NOT EXISTS \
                (SELECT 1 FROM org_units o WHERE o.tenant_id = $1 AND o.id = asked.id)), \
            NOT EXISTS (SELECT 1 FROM unnest($3::uuid[]) AS asked(id) WHERE NOT EXISTS \
                (SELECT 1 FROM work_locations l WHERE l.tenant_id = $1 AND l.id = asked.id)), \
            NOT EXISTS (SELECT 1 FROM unnest($4::uuid[]) AS asked(id) WHERE NOT EXISTS \
                (SELECT 1 FROM business_units b WHERE b.tenant_id = $1 AND b.id = asked.id))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(org_units)
    .bind(work_locations)
    .bind(business_units)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed(
        "find org units, work locations and business units",
    ))
}

/// What the payroll reads of a person as kinds and yes / no (T-0244 S8): never a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayFacts {
    pub employee_id: Uuid,
    pub salary_destination: SalaryDestination,
    /// `salary_destination` has what the bank file needs (never true for CASH).
    pub account_complete: bool,
    /// The kind of the contract that pays `on` (the latest one started on or before it and not ended before it);
    /// FULL_TIME when there is none.
    pub employment_kind: EmploymentKind,
    pub birth_date: Option<NaiveDate>,
    /// The whole wage registered at GOSI (halalas), as HR entered it.
    pub gosi_registered_wage: Option<i64>,
    /// The basic part of it (halalas); `None` on a row that holds only the total (from before the split, q788-1).
    pub gosi_registered_basic: Option<i64>,
}

/// [`PayFacts`] of `employees` on day `on` (unknown ids are missing). No permission check: the caller checks its own.
pub async fn pay_facts(
    tx: &mut TenantTx,
    employees: &[Uuid],
    on: NaiveDate,
) -> Result<HashMap<Uuid, PayFacts>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT e.id, e.salary_destination, ",
        account_complete_sql!(),
        " AS account_complete, e.birth_date, e.gosi_registered_wage, e.gosi_registered_basic, c.employment_kind \
         FROM employees e \
         LEFT JOIN LATERAL ( \
             SELECT employment_kind FROM contracts \
             WHERE tenant_id = e.tenant_id AND employee_id = e.id AND start_date <= $3 \
               AND (end_date IS NULL OR end_date >= $3) \
             ORDER BY start_date DESC, created_at DESC LIMIT 1) c ON true \
         WHERE e.tenant_id = $1 AND e.id = ANY($2)"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(on)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read payroll pay facts"))?;
    rows.iter()
        .map(|row| {
            let id: Uuid = row.try_get("id")?;
            let destination: String = row.try_get("salary_destination")?;
            let kind: Option<String> = row.try_get("employment_kind")?;
            Ok((
                id,
                PayFacts {
                    employee_id: id,
                    salary_destination: SalaryDestination::parse(&destination),
                    account_complete: row.try_get("account_complete")?,
                    employment_kind: kind
                        .as_deref()
                        .map(EmploymentKind::from_db)
                        .unwrap_or_default(),
                    birth_date: row.try_get("birth_date")?,
                    gosi_registered_wage: row.try_get("gosi_registered_wage")?,
                    gosi_registered_basic: row.try_get("gosi_registered_basic")?,
                },
            ))
        })
        .collect::<Result<HashMap<_, _>, sqlx::Error>>()
        .map_err(query_failed("decode payroll pay facts"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn masked(destination: SalaryDestination, account: Option<PayAccount>) -> MaskedDetails {
        MaskedDetails::of(&BankDetails {
            destination,
            account,
            id_number: None,
        })
    }

    fn names(details: &MaskedDetails) -> (Option<&str>, Option<&str>, Option<&str>) {
        let bank = details.saudi_bank;
        (
            details.bank_name.as_deref(),
            bank.and_then(|bank| bank.name_ar),
            bank.map(|bank| bank.name_en),
        )
    }

    #[test]
    fn only_a_saudi_iban_names_its_bank() {
        let iban = |number: &str| {
            masked(
                SalaryDestination::BankAccountKsa,
                Some(PayAccount::Iban(number.into())),
            )
        };
        let known = iban("SA0380000000608010167519");
        assert_eq!(
            names(&known),
            (None, Some("مصرف الراجحي"), Some("Al Rajhi Bank"))
        );
        assert_eq!(known.account.as_deref(), Some("********************7519"));
        // A code nobody confirmed, and a number with wrong check digits: the account stands, without a bank.
        for number in ["SA8299000000000000001234", "SA0480000000608010167519"] {
            let other = iban(number);
            assert_eq!(names(&other), (None, None, None), "{number}");
            assert!(other.account.is_some());
        }

        // The digits of a card name no bank, also where they look like a code.
        let card = masked(
            SalaryDestination::PayrollCard,
            Some(PayAccount::PayrollCard("80808080808080801234".into())),
        );
        assert_eq!(names(&card), (None, None, None));
        assert_eq!(card.account.as_deref(), Some("****************1234"));

        // A foreign account keeps what was typed, also when its number is an IBAN of the Kingdom.
        let foreign = |bic: Option<&str>, bank_name: Option<&str>| {
            masked(
                SalaryDestination::ForeignBankAccount,
                Some(PayAccount::Foreign {
                    account: "SA0380000000608010167519".into(),
                    bic: bic.map(Into::into),
                    bank_name: bank_name.map(Into::into),
                }),
            )
        };
        let typed = foreign(Some("TESTGB2L"), Some("Synthetic Bank"));
        assert_eq!(names(&typed), (Some("Synthetic Bank"), None, None));
        let bic = foreign(Some("TESTGB2L"), None);
        assert_eq!(names(&bic), (Some("TESTGB2L"), None, None));

        assert_eq!(
            names(&masked(SalaryDestination::Cash, None)),
            (None, None, None)
        );
    }
}
