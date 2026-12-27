//! SYNTHETIC demo data for the local demo (scripts/demo-up): org units, positions and 40 employees
//! with contracts and identity documents (some expiring soon). Every name and number is invented:
//! identity numbers are sequential test values, IBANs are `SA00…` (invalid check digits on purpose).
//! Runs through the same insert code as the API (encryption included), without a permission check
//! or audit (it is a seed, not a user action). Idempotent: does nothing when the tenant already has
//! employees.

use chrono::{Days, Months, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, RecordedDate};
use secrets::Keyring;
use uuid::Uuid;

use crate::common::query_failed;
use crate::contracts::{self, ContractInput, ContractType};
use crate::documents::{self, DocumentType};
use crate::employees::{self, Gender, Validated};

/// How many employees the demo seed creates.
pub const DEMO_EMPLOYEES: usize = 40;
/// The most employees [`seed_tenant_with`] creates (T-0156: the CI bench runs with 400).
pub const MAX_DEMO_EMPLOYEES: usize = 2_000;

const MALE: [(&str, &str); 10] = [
    ("أحمد", "Ahmed"),
    ("محمد", "Mohammed"),
    ("خالد", "Khalid"),
    ("فهد", "Fahad"),
    ("سعود", "Saud"),
    ("عبدالله", "Abdullah"),
    ("ناصر", "Nasser"),
    ("ياسر", "Yasser"),
    ("عمر", "Omar"),
    ("سلمان", "Salman"),
];
const FEMALE: [(&str, &str); 8] = [
    ("نورة", "Noura"),
    ("سارة", "Sarah"),
    ("ريم", "Reem"),
    ("هند", "Hind"),
    ("لمى", "Lama"),
    ("أمل", "Amal"),
    ("دانة", "Dana"),
    ("منى", "Mona"),
];
const FAMILY: [(&str, &str); 12] = [
    ("التجريبي", "Altajribi"),
    ("المثالي", "Almithali"),
    ("النموذجي", "Alnamudhaji"),
    ("الافتراضي", "Aliftiradi"),
    ("الوهمي", "Alwahmi"),
    ("الاختباري", "Alikhtibari"),
    ("العيني", "Alayni"),
    ("المصطنع", "Almustana"),
    ("الرمزي", "Alramzi"),
    ("التمثيلي", "Altamthili"),
    ("الشكلي", "Alshakli"),
    ("التصوري", "Altasawwuri"),
];
/// (code, name ar, name en, parent index)
const UNITS: [(&str, &str, &str, Option<usize>); 6] = [
    ("HQ", "الإدارة العامة", "General Management", None),
    ("HR", "الموارد البشرية", "Human Resources", Some(0)),
    ("FIN", "المالية", "Finance", Some(0)),
    ("OPS", "العمليات", "Operations", Some(0)),
    ("IT", "تقنية المعلومات", "Information Technology", Some(0)),
    ("SALES", "المبيعات", "Sales", Some(3)),
];
/// (title ar, title en, SSCO-shaped code, basic salary in riyals)
const POSITIONS: [(&str, &str, &str, i64); 8] = [
    ("مدير عام", "General Manager", "1120", 30_000),
    ("أخصائي موارد بشرية", "HR Specialist", "2423", 12_000),
    ("محاسب", "Accountant", "2411", 11_000),
    ("مهندس برمجيات", "Software Engineer", "2512", 16_000),
    ("مندوب مبيعات", "Sales Representative", "3322", 8_000),
    ("مشرف عمليات", "Operations Supervisor", "3122", 10_000),
    ("مساعد إداري", "Administrative Assistant", "3343", 6_500),
    ("فني دعم", "Support Technician", "3512", 7_000),
];
const NATIONALITIES: [&str; 6] = ["EGY", "IND", "PAK", "JOR", "PHL", "SDN"];

/// [`seed_synthetic`] in one transaction of `tenant`, over all its legal entities, as of today
/// (Asia/Riyadh).
pub async fn seed_tenant(
    database: &db::Database,
    keyring: &Keyring,
    tenant: &kernel::TenantContext,
) -> Result<usize, AppError> {
    seed_tenant_with(database, keyring, tenant, DEMO_EMPLOYEES).await
}

/// [`seed_tenant`] with `count` employees (1..=[`MAX_DEMO_EMPLOYEES`]; T-0156: the CI bench seeds
/// 400 to show how the reads grow with headcount). The first 40 are exactly those of the demo.
pub async fn seed_tenant_with(
    database: &db::Database,
    keyring: &Keyring,
    tenant: &kernel::TenantContext,
    count: usize,
) -> Result<usize, AppError> {
    let mut tx = database.begin_tenant(tenant).await?;
    let legal_entities: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM legal_entities WHERE tenant_id = $1 ORDER BY created_at, id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read legal entities"))?;
    let today = crate::common::today(&mut tx).await?;
    let created = seed_count(&mut tx, keyring, &legal_entities, today, count).await?;
    tx.commit().await?;
    Ok(created)
}

/// Seeds the demo into the transaction's tenant. Returns the number of employees created (0 when
/// the tenant already had employees). `legal_entities` must hold at least one id of the tenant.
pub async fn seed_synthetic(
    tx: &mut TenantTx,
    keyring: &Keyring,
    legal_entities: &[Uuid],
    today: NaiveDate,
) -> Result<usize, AppError> {
    seed_count(tx, keyring, legal_entities, today, DEMO_EMPLOYEES).await
}

async fn seed_count(
    tx: &mut TenantTx,
    keyring: &Keyring,
    legal_entities: &[Uuid],
    today: NaiveDate,
    count: usize,
) -> Result<usize, AppError> {
    if count == 0 || count > MAX_DEMO_EMPLOYEES {
        return Err(AppError::internal());
    }
    let existing: i64 = sqlx::query_scalar("SELECT count(*) FROM employees WHERE tenant_id = $1")
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("count employees"))?;
    if existing > 0 || legal_entities.is_empty() {
        return Ok(0);
    }

    let mut units: Vec<Uuid> = Vec::with_capacity(UNITS.len());
    for (code, name_ar, name_en, parent) in UNITS {
        let parent_id = parent.and_then(|index| units.get(index).copied());
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO org_units (tenant_id, code, name_ar, name_en, parent_id) VALUES ($1, $2, $3, $4, $5) \
             RETURNING id",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(code)
        .bind(name_ar)
        .bind(name_en)
        .bind(parent_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("seed org unit"))?;
        units.push(id);
    }
    let mut positions: Vec<Uuid> = Vec::with_capacity(POSITIONS.len());
    for (title_ar, title_en, ssco, _) in POSITIONS {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO positions (tenant_id, title_ar, title_en, ssco_code) VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(title_ar)
        .bind(title_en)
        .bind(ssco)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("seed position"))?;
        positions.push(id);
    }

    let mut managers: Vec<Uuid> = Vec::new();
    for index in 0..count {
        let number = u32::try_from(index + 1).unwrap_or(1);
        let female = index % 3 == 2;
        let (first_ar, first_en) = if female {
            FEMALE[index % FEMALE.len()]
        } else {
            MALE[index % MALE.len()]
        };
        let (second_ar, second_en) = MALE[(index + 3) % MALE.len()];
        let (family_ar, family_en) = FAMILY[index % FAMILY.len()];
        let saudi = index % 4 != 3;
        let position_index = if index == 0 {
            0
        } else {
            1 + index % (POSITIONS.len() - 1)
        };
        let unit_index = match position_index {
            0 => 0,
            1 => 1,
            2 => 2,
            3 | 7 => 4,
            4 => 5,
            _ => 3,
        };
        let hire_date = today
            .checked_sub_months(Months::new(3 + (number * 7) % 96))
            .unwrap_or(today);
        let birth = today
            .checked_sub_months(Months::new(12 * (24 + number % 30)))
            .unwrap_or(today);
        let input = Validated {
            employee_code: format!("EMP-{number:04}"),
            first_name_ar: first_ar.to_owned(),
            second_name_ar: Some(second_ar.to_owned()),
            third_name_ar: None,
            family_name_ar: family_ar.to_owned(),
            first_name_en: first_en.to_owned(),
            second_name_en: Some(second_en.to_owned()),
            third_name_en: None,
            family_name_en: family_en.to_owned(),
            national_id: saudi.then(|| format!("1{number:09}")),
            iqama_number: (!saudi).then(|| format!("2{number:09}")),
            passport_number: (!saudi).then(|| format!("X{number:07}")),
            iban: Some(format!("SA{number:022}")),
            nationality: if saudi {
                "SAU".to_owned()
            } else {
                NATIONALITIES[index % NATIONALITIES.len()].to_owned()
            },
            gender: if female { Gender::Female } else { Gender::Male },
            birth_date: Some(birth),
            birth_date_hijri: None,
            mobile: Some(format!("+9665{number:08}")),
            hire_date,
            legal_entity_id: legal_entities[index % legal_entities.len()],
            org_unit_id: units.get(unit_index).copied(),
            position_id: positions.get(position_index).copied(),
            manager_id: if index == 0 {
                None
            } else {
                managers.first().copied()
            },
            business_unit_id: None,
            grade_id: None,
        };
        let employee = employees::insert(tx, Some(keyring), &input).await?;
        crate::events::append(
            tx,
            employee.id,
            crate::events::EmploymentEventType::Hire,
            hire_date,
            &[],
        )
        .await?;
        if index == 0 {
            managers.push(employee.id);
        }

        let basic = POSITIONS[position_index].3 * 100;
        let fixed = !saudi;
        let contract = ContractInput {
            contract_type: if fixed {
                ContractType::Fixed
            } else {
                ContractType::Indefinite
            },
            start_date: CivilDate::from_naive(hire_date),
            // T-0140 (UAT L15): a fixed term long enough (whole 2-year terms) to still cover
            // today — a demo employee who is still employed always has a contract in force.
            end_date: fixed.then(|| CivilDate::from_naive(fixed_term_end(hire_date, today))),
            probation_end_date: Some(CivilDate::from_naive(
                hire_date
                    .checked_add_days(Days::new(90))
                    .unwrap_or(hire_date),
            )),
            weekly_hours: 48,
            basic_salary: Money::from_halalas(basic),
            housing_allowance: Money::from_halalas(basic / 4),
            other_allowances: Money::from_halalas(basic / 10),
            employment_kind: None,
            work_days_per_week: None,
            eos_applies: None,
        };
        contracts::validate(&contract)?;
        contracts::insert(tx, employee.id, &contract).await?;

        // Every 5th employee's ID document expires within the next 60 days; others in 1–3 years.
        let expiry = if index % 5 == 0 {
            today
                .checked_add_days(Days::new(5 + u64::from(number)))
                .unwrap_or(today)
        } else {
            today
                .checked_add_months(Months::new(12 + number % 24))
                .unwrap_or(today)
        };
        let issue = expiry.checked_sub_months(Months::new(60)).unwrap_or(expiry);
        let (document_type, document_number) = if saudi {
            (DocumentType::NationalId, format!("1{number:09}"))
        } else {
            (DocumentType::Iqama, format!("2{number:09}"))
        };
        let document = documents::IdentityDocumentInput {
            document_type,
            number: document_number,
            issue_date: Some(RecordedDate::gregorian(CivilDate::from_naive(issue))),
            expiry_date: Some(RecordedDate::gregorian(CivilDate::from_naive(expiry))),
            issue_place: Some("الرياض".to_owned()),
        };
        let document = documents::validate(&document)?;
        documents::insert(tx, Some(keyring), employee.id, &document).await?;
    }
    Ok(count)
}

/// The end of a demo fixed-term contract: whole 2-year terms from the hire date, the first end
/// that is not before `today`.
fn fixed_term_end(hire_date: NaiveDate, today: NaiveDate) -> NaiveDate {
    let mut months = 24u32;
    loop {
        match hire_date.checked_add_months(Months::new(months)) {
            Some(end) if end >= today => return end,
            Some(_) => months += 24,
            None => return hire_date,
        }
    }
}

#[cfg(test)]
mod fixed_term_tests {
    use super::*;

    #[test]
    fn a_demo_fixed_term_still_covers_today() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        // EMP-0004 of the UAT: hired 31 months ago; the old 24-month term ended 7 months ago.
        let hire = NaiveDate::from_ymd_opt(2024, 5, 13).unwrap();
        assert_eq!(
            fixed_term_end(hire, today),
            NaiveDate::from_ymd_opt(2028, 5, 13).unwrap()
        );
        let recent = NaiveDate::from_ymd_opt(2026, 9, 13).unwrap();
        assert_eq!(
            fixed_term_end(recent, today),
            NaiveDate::from_ymd_opt(2028, 9, 13).unwrap()
        );
    }
}
