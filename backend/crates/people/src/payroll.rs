//! What the payroll module may know about employees (card T-0121), read inside the caller's
//! tenant transaction (module-boundaries rule 2: payroll never queries the people tables):
//! - [`employees_for_period`]: the employees of one legal entity employed in a period, with the
//!   contract that pays them (the latest contract started on or before the period end and not ended
//!   before its start) — no names, no identity numbers;
//! - [`bank_details`]: IBAN + national id / iqama of employees, decrypted for the WPS bank file
//!   ONLY. The caller must hold the export permission and must never log the values.

use std::collections::HashMap;

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use secrets::Keyring;
use sqlx::Row;
use uuid::Uuid;

use crate::common::query_failed;
use crate::crypto::{IBAN, IQAMA, NATIONAL_ID};
use crate::insights::{name_columns, to_ref};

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
    /// `None` = no contract covers the period.
    pub contract: Option<ContractPay>,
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
    let rows = sqlx::query(
        "SELECT e.id, e.employee_code, e.nationality, e.hire_date, e.end_date, e.legal_entity_id, \
                c.id AS contract_id, c.basic_salary, c.housing_allowance, c.other_allowances, c.weekly_hours \
         FROM employees e \
         LEFT JOIN LATERAL ( \
             SELECT id, basic_salary, housing_allowance, other_allowances, weekly_hours FROM contracts \
             WHERE tenant_id = e.tenant_id AND employee_id = e.id AND start_date <= $4 \
               AND (end_date IS NULL OR end_date >= $3) \
             ORDER BY start_date DESC, created_at DESC LIMIT 1) c ON true \
         WHERE e.tenant_id = $1 AND e.legal_entity_id = $2 AND e.hire_date <= $4 \
           AND (e.end_date IS NULL OR e.end_date >= $3) AND (e.status = 'ACTIVE' OR e.end_date IS NOT NULL) \
           AND ($5::uuid IS NULL OR e.id = $5) \
         ORDER BY e.employee_code",
    )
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
            Ok(PayrollEmployee {
                id: row.try_get("id")?,
                employee_code: row.try_get("employee_code")?,
                nationality: row.try_get("nationality")?,
                hire_date: row.try_get("hire_date")?,
                end_date: row.try_get("end_date")?,
                legal_entity_id: row.try_get("legal_entity_id")?,
                contract,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode payroll employee"))
}

/// Decrypted bank details of one employee (personal data: never log, never store in clear).
#[derive(Clone, PartialEq, Eq)]
pub struct BankDetails {
    pub iban: Option<String>,
    /// National id for Saudis, otherwise the iqama number.
    pub id_number: Option<String>,
}

impl std::fmt::Debug for BankDetails {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BankDetails")
            .field("iban", &self.iban.as_ref().map(|_| "<redacted>"))
            .field("id_number", &self.id_number.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

/// The bank details of `employees` (unknown ids are missing from the map). Opens the encrypted
/// columns with the tenant keyring.
pub async fn bank_details(
    tx: &mut TenantTx,
    keyring: Option<&Keyring>,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, BankDetails>, AppError> {
    let rows = sqlx::query(
        "SELECT id, iban_enc, national_id_enc, iqama_number_enc FROM employees \
         WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read payroll bank details"))?;
    let mut out = HashMap::new();
    for row in &rows {
        let read = |column: &str| -> Result<Option<Vec<u8>>, AppError> {
            row.try_get(column)
                .map_err(query_failed("decode payroll bank details"))
        };
        let id: Uuid = row
            .try_get("id")
            .map_err(query_failed("decode payroll bank details"))?;
        let (iban, national, iqama) = (
            read("iban_enc")?,
            read("national_id_enc")?,
            read("iqama_number_enc")?,
        );
        let iban = IBAN.open_opt(keyring, tx, id, iban.as_deref()).await?;
        let id_number = match NATIONAL_ID
            .open_opt(keyring, tx, id, national.as_deref())
            .await?
        {
            Some(number) => Some(number),
            None => IQAMA.open_opt(keyring, tx, id, iqama.as_deref()).await?,
        };
        out.insert(id, BankDetails { iban, id_number });
    }
    Ok(out)
}

/// What the bank file needs of a person, as yes or no: never the numbers (T-0202).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BankFacts {
    pub has_iban: bool,
    /// A national id or an iqama number, as [`BankDetails::id_number`].
    pub has_id_number: bool,
}

/// [`BankFacts`] of `employees` (unknown ids are missing). Nothing is decrypted.
pub async fn bank_facts(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, BankFacts>, AppError> {
    let rows: Vec<(Uuid, bool, bool)> = sqlx::query_as(
        "SELECT id, iban_enc IS NOT NULL, national_id_enc IS NOT NULL OR iqama_number_enc IS NOT NULL \
         FROM employees WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read payroll bank facts"))?;
    Ok(rows
        .into_iter()
        .map(|(id, has_iban, has_id_number)| {
            (
                id,
                BankFacts {
                    has_iban,
                    has_id_number,
                },
            )
        })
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

/// What the payroll table shows about a person next to the amounts (T-0198), as recorded today.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayrollRowFacts {
    pub employee_id: Uuid,
    pub employee_code: String,
    pub full_name_ar: String,
    pub full_name_en: String,
    /// (Arabic, English) name of the org unit.
    pub org_unit: Option<(String, String)>,
    /// (Arabic, English) title of the position.
    pub job_title: Option<(String, String)>,
    /// ISO 3166-1 alpha-3.
    pub nationality: String,
    pub hire_date: NaiveDate,
    /// An IBAN is on file. Never the number itself.
    pub has_iban: bool,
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
                e.nationality, e.hire_date, e.iban_enc IS NOT NULL AS has_iban \
         FROM employees e \
         LEFT JOIN org_units o ON o.tenant_id = e.tenant_id AND o.id = e.org_unit_id \
         LEFT JOIN positions p ON p.tenant_id = e.tenant_id AND p.id = e.position_id \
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
            Ok(PayrollRowFacts {
                employee_id: person.id,
                employee_code: person.employee_code,
                full_name_ar: person.full_name_ar,
                full_name_en: person.full_name_en,
                org_unit: pair("unit_ar", "unit_en")?,
                job_title: pair("title_ar", "title_en")?,
                nationality: row.try_get("nationality")?,
                hire_date: row.try_get("hire_date")?,
                has_iban: row.try_get("has_iban")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode payroll row facts"))
}
