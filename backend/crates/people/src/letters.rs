//! What the letters module may know about an employee (card T-0123), read inside the caller's
//! tenant transaction (module-boundaries rule 2: letters never queries the people tables): names,
//! code, nationality, gender, employment dates, job title and the pay of the contract in force.
//! No identity numbers, no IBAN (the letter job runs in the worker, which holds no keyring).

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use sqlx::Row;
use uuid::Uuid;

use crate::common::query_failed;
use crate::employees::full_name;
use crate::pay_changes::{join_pay_on, pay_columns};
use crate::payroll::ContractPay;

/// One employee as an HR letter prints him.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LetterFacts {
    pub id: Uuid,
    pub employee_code: String,
    pub full_name_ar: String,
    pub full_name_en: String,
    /// ISO 3166-1 alpha-3.
    pub nationality: String,
    /// `MALE` / `FEMALE`.
    pub gender: String,
    pub active: bool,
    pub hire_date: NaiveDate,
    pub end_date: Option<NaiveDate>,
    pub legal_entity_id: Uuid,
    pub job_title_ar: Option<String>,
    pub job_title_en: Option<String>,
    /// `FIXED` / `INDEFINITE` of the contract in force.
    pub contract_type: Option<String>,
    /// The contract in force on the letter date (else the latest one started before it).
    pub contract: Option<ContractPay>,
}

/// The facts of `employee_id` on `on` (`None` = no such employee in this tenant). The contract and its pay are the ones
/// of his last working day when that is earlier: a raise recorded for a day after it was never earned (q970-1). No
/// permission check: the caller checks its own.
pub async fn letter_facts(
    tx: &mut TenantTx,
    employee_id: Uuid,
    on: NaiveDate,
) -> Result<Option<LetterFacts>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT e.id, e.employee_code, e.first_name_ar, e.second_name_ar, e.third_name_ar, e.family_name_ar, \
                e.first_name_en, e.second_name_en, e.third_name_en, e.family_name_en, e.nationality, e.gender, \
                e.status, e.hire_date, e.end_date, e.legal_entity_id, p.title_ar, p.title_en, \
                c.id AS contract_id, c.contract_type, c.weekly_hours, ",
        pay_columns!("c", "pay"),
        " \
         FROM employees e \
         LEFT JOIN positions p ON p.tenant_id = e.tenant_id AND p.id = e.position_id \
         LEFT JOIN LATERAL ( \
             SELECT id, contract_type, end_date, basic_salary, housing_allowance, other_allowances, weekly_hours FROM contracts \
             WHERE tenant_id = e.tenant_id AND employee_id = e.id AND start_date <= LEAST(e.end_date, $3) \
             ORDER BY start_date DESC, created_at DESC LIMIT 1) c ON true ",
        join_pay_on!(
            "e.tenant_id",
            "c.id",
            "LEAST(e.end_date, c.end_date, $3)",
            "pay"
        ),
        " WHERE e.tenant_id = $1 AND e.id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(on)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read letter facts"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let decode = || -> Result<LetterFacts, sqlx::Error> {
        let text = |column: &str| -> Result<Option<String>, sqlx::Error> { row.try_get(column) };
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
        let status: String = row.try_get("status")?;
        Ok(LetterFacts {
            id: row.try_get("id")?,
            employee_code: row.try_get("employee_code")?,
            full_name_ar: full_name([
                text("first_name_ar")?.as_deref(),
                text("second_name_ar")?.as_deref(),
                text("third_name_ar")?.as_deref(),
                text("family_name_ar")?.as_deref(),
            ]),
            full_name_en: full_name([
                text("first_name_en")?.as_deref(),
                text("second_name_en")?.as_deref(),
                text("third_name_en")?.as_deref(),
                text("family_name_en")?.as_deref(),
            ]),
            nationality: row.try_get("nationality")?,
            gender: row.try_get("gender")?,
            active: status == "ACTIVE",
            hire_date: row.try_get("hire_date")?,
            end_date: row.try_get("end_date")?,
            legal_entity_id: row.try_get("legal_entity_id")?,
            job_title_ar: text("title_ar")?,
            job_title_en: text("title_en")?,
            contract_type: text("contract_type")?,
            contract,
        })
    };
    decode()
        .map(Some)
        .map_err(query_failed("decode letter facts"))
}
