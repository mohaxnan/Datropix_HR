//! What the people tables say on the first page of one person's file (T-0210): where he is placed,
//! what is missing and what ends soon. Read inside the caller's tenant transaction; the caller (the
//! `today` crate) has checked `people.employee.read` for the whole company first.
//!
//! Only whether something is there is told, never an identity number, an IBAN or a private value.

use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef};
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use crate::common::query_failed;
use crate::contracts::ContractType;
use crate::documents::DocumentType;
use crate::employees::EmployeeStatus;
use crate::employment_changes::EmploymentField;
use crate::insights::{self, ContractDateKind, EmployeeScope};

/// What ends within this many days stands on the first page, and what has ended already.
pub const ENDING_WITHIN_DAYS: i32 = 90;

/// Citizens of these countries live and work in Saudi Arabia without an iqama.
pub(crate) const GCC: [&str; 5] = ["ARE", "BHR", "KWT", "OMN", "QAT"];

/// A unit, position, work location or legal entity with its present name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OverviewName {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
}

/// The latest contract, without pay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OverviewContract {
    pub id: Uuid,
    pub contract_type: ContractType,
    pub start_date: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub end_date: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub probation_end_date: Option<CivilDate>,
}

/// The next job change that waits for its date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OverviewNextChange {
    pub id: Uuid,
    pub effective_date: CivilDate,
    pub fields: Vec<EmploymentField>,
}

/// Who the person is and where he is placed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverviewFacts {
    pub employee: EmployeeRef,
    pub status: EmployeeStatus,
    pub hire_date: NaiveDate,
    pub end_date: Option<NaiveDate>,
    pub legal_entity_id: Uuid,
    pub org_unit: Option<OverviewName>,
    pub position: Option<OverviewName>,
    pub work_location: Option<OverviewName>,
    pub manager: Option<EmployeeRef>,
    pub contract: Option<OverviewContract>,
    pub next_change: Option<OverviewNextChange>,
}

/// Something the file should have and does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FileGap {
    /// The national ID of a Saudi.
    NationalId,
    /// The iqama number of a resident (citizens of the other Gulf states need none).
    IqamaNumber,
    /// The identity card or iqama with its expiry date, so nobody is warned before it ends.
    IdentityDocument,
    /// No contract that is valid today or starts later (ACTIVE employees only).
    Contract,
    Iban,
    Mobile,
    BirthDate,
    OrgUnit,
    Position,
    Manager,
    /// The manager has left.
    ManagerInactive,
    /// Only in a company that has work locations.
    WorkLocation,
    /// Only for a reader with `people.personal.read`.
    EmergencyContact,
    /// Only for a reader with `people.personal.read`.
    NationalAddress,
}

/// What ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EndingKind {
    IdentityDocument,
    Qualification,
    ContractEnd,
    ProbationEnd,
}

/// One thing that ends soon or has ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EndingItem {
    pub kind: EndingKind,
    /// The document, qualification or contract.
    pub record_id: Uuid,
    /// Of an IDENTITY_DOCUMENT.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub document_type: Option<DocumentType>,
    /// The subject of a QUALIFICATION, as entered.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub qualification_subject: Option<String>,
    pub date: CivilDate,
    /// Days from today (Asia/Riyadh); negative = already ended.
    pub days_left: i32,
}

/// `None` = no such employee in this tenant.
pub async fn facts(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Option<OverviewFacts>, AppError> {
    let row = sqlx::query(
        "SELECT e.status, e.hire_date, e.end_date, e.legal_entity_id, e.manager_id, \
           e.org_unit_id, u.name_ar AS org_unit_ar, u.name_en AS org_unit_en, \
           e.position_id, p.title_ar AS position_ar, p.title_en AS position_en, \
           e.work_location_id, w.name_ar AS work_location_ar, w.name_en AS work_location_en, \
           c.id AS contract_id, c.contract_type, c.start_date AS contract_start, \
           c.end_date AS contract_end, c.probation_end_date \
         FROM employees e \
         LEFT JOIN org_units u ON u.tenant_id = e.tenant_id AND u.id = e.org_unit_id \
         LEFT JOIN positions p ON p.tenant_id = e.tenant_id AND p.id = e.position_id \
         LEFT JOIN work_locations w ON w.tenant_id = e.tenant_id AND w.id = e.work_location_id \
         LEFT JOIN LATERAL ( \
           SELECT id, contract_type, start_date, end_date, probation_end_date FROM contracts \
           WHERE tenant_id = e.tenant_id AND employee_id = e.id \
           ORDER BY start_date DESC, id DESC LIMIT 1) c ON true \
         WHERE e.tenant_id = $1 AND e.id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read overview facts"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let manager_id: Option<Uuid> = row
        .try_get("manager_id")
        .map_err(query_failed("decode overview facts"))?;
    let wanted: Vec<Uuid> = std::iter::once(employee_id).chain(manager_id).collect();
    let people = insights::employee_refs(tx, &wanted).await?;
    let person = |id: Uuid| people.iter().find(|person| person.id == id).cloned();
    let employee = person(employee_id).ok_or_else(AppError::internal)?;
    let manager = manager_id.and_then(person);
    let next_change = next_change(tx, employee_id).await?;
    let read = || -> Result<OverviewFacts, sqlx::Error> {
        let status: String = row.try_get("status")?;
        Ok(OverviewFacts {
            employee,
            status: EmployeeStatus::from_db(&status),
            hire_date: row.try_get("hire_date")?,
            end_date: row.try_get("end_date")?,
            legal_entity_id: row.try_get("legal_entity_id")?,
            org_unit: named(&row, "org_unit_id", "org_unit_ar", "org_unit_en")?,
            position: named(&row, "position_id", "position_ar", "position_en")?,
            work_location: named(
                &row,
                "work_location_id",
                "work_location_ar",
                "work_location_en",
            )?,
            manager,
            contract: contract(&row)?,
            next_change,
        })
    };
    read()
        .map(Some)
        .map_err(query_failed("decode overview facts"))
}

fn named(
    row: &sqlx::postgres::PgRow,
    id: &str,
    name_ar: &str,
    name_en: &str,
) -> Result<Option<OverviewName>, sqlx::Error> {
    let id: Option<Uuid> = row.try_get(id)?;
    id.map(|id| {
        Ok(OverviewName {
            id,
            name_ar: row.try_get(name_ar)?,
            name_en: row.try_get(name_en)?,
        })
    })
    .transpose()
}

fn contract(row: &sqlx::postgres::PgRow) -> Result<Option<OverviewContract>, sqlx::Error> {
    let id: Option<Uuid> = row.try_get("contract_id")?;
    let Some(id) = id else {
        return Ok(None);
    };
    let contract_type: String = row.try_get("contract_type")?;
    let end_date: Option<NaiveDate> = row.try_get("contract_end")?;
    let probation_end_date: Option<NaiveDate> = row.try_get("probation_end_date")?;
    Ok(Some(OverviewContract {
        id,
        contract_type: ContractType::from_db(&contract_type),
        start_date: CivilDate::from_naive(row.try_get("contract_start")?),
        end_date: end_date.map(CivilDate::from_naive),
        probation_end_date: probation_end_date.map(CivilDate::from_naive),
    }))
}

async fn next_change(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Option<OverviewNextChange>, AppError> {
    let row: Option<(Uuid, NaiveDate, Vec<String>)> = sqlx::query_as(
        "SELECT id, effective_date, fields FROM employment_changes \
         WHERE tenant_id = $1 AND employee_id = $2 AND status = 'SCHEDULED' \
         ORDER BY effective_date, created_at, id LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read next employment change"))?;
    let Some((id, effective_date, fields)) = row else {
        return Ok(None);
    };
    let fields = fields
        .iter()
        .map(|field| EmploymentField::from_db(field))
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode next employment change"))?;
    Ok(Some(OverviewNextChange {
        id,
        effective_date: CivilDate::from_naive(effective_date),
        fields,
    }))
}

// --- what is missing --------------------------------------------------------------------------------

/// Which parts of the file are there.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Present {
    nationality: String,
    active: bool,
    national_id: bool,
    iqama_number: bool,
    identity_document: bool,
    contract: bool,
    iban: bool,
    mobile: bool,
    birth_date: bool,
    org_unit: bool,
    position: bool,
    /// `None` = no manager; `false` = he has left.
    manager_active: Option<bool>,
    work_location: bool,
    company_has_locations: bool,
}

/// What the file of `employee_id` lacks on `today`, most important first. The private parts are
/// looked at only with `personal` (the reader holds `people.personal.read`).
pub async fn gaps(
    tx: &mut TenantTx,
    employee_id: Uuid,
    today: NaiveDate,
    personal: bool,
) -> Result<Vec<FileGap>, AppError> {
    let row = sqlx::query(
        "SELECT e.nationality, e.status = 'ACTIVE' AS active, \
           e.national_id_enc IS NOT NULL AS national_id, e.iqama_number_enc IS NOT NULL AS iqama_number, \
           EXISTS (SELECT 1 FROM identity_documents d WHERE d.tenant_id = e.tenant_id AND d.employee_id = e.id \
             AND d.document_type = CASE WHEN e.nationality = 'SAU' THEN 'NATIONAL_ID' ELSE 'IQAMA' END \
             AND d.expiry_date IS NOT NULL) AS identity_document, \
           EXISTS (SELECT 1 FROM contracts c WHERE c.tenant_id = e.tenant_id AND c.employee_id = e.id \
             AND (c.end_date IS NULL OR c.end_date >= $3)) AS contract, \
           e.iban_enc IS NOT NULL AS iban, e.mobile IS NOT NULL AS mobile, \
           e.birth_date IS NOT NULL AS birth_date, e.org_unit_id IS NOT NULL AS org_unit, \
           e.position_id IS NOT NULL AS position, m.status = 'ACTIVE' AS manager_active, \
           e.work_location_id IS NOT NULL AS work_location, \
           EXISTS (SELECT 1 FROM work_locations w WHERE w.tenant_id = e.tenant_id AND w.status = 'ACTIVE') \
             AS company_has_locations \
         FROM employees e \
         LEFT JOIN employees m ON m.tenant_id = e.tenant_id AND m.id = e.manager_id \
         WHERE e.tenant_id = $1 AND e.id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(today)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read file gaps"))?
    .ok_or_else(AppError::not_found)?;
    let read = || -> Result<Present, sqlx::Error> {
        Ok(Present {
            nationality: row.try_get("nationality")?,
            active: row.try_get("active")?,
            national_id: row.try_get("national_id")?,
            iqama_number: row.try_get("iqama_number")?,
            identity_document: row.try_get("identity_document")?,
            contract: row.try_get("contract")?,
            iban: row.try_get("iban")?,
            mobile: row.try_get("mobile")?,
            birth_date: row.try_get("birth_date")?,
            org_unit: row.try_get("org_unit")?,
            position: row.try_get("position")?,
            manager_active: row.try_get("manager_active")?,
            work_location: row.try_get("work_location")?,
            company_has_locations: row.try_get("company_has_locations")?,
        })
    };
    let mut gaps = gaps_of(&read().map_err(query_failed("decode file gaps"))?);
    if personal {
        let (contact, address): (bool, bool) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM employee_emergency_contacts WHERE tenant_id = $1 AND employee_id = $2), \
               EXISTS (SELECT 1 FROM employee_private_details WHERE tenant_id = $1 AND employee_id = $2 \
                 AND national_address_enc IS NOT NULL)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("read private file gaps"))?;
        if !contact {
            gaps.push(FileGap::EmergencyContact);
        }
        if !address {
            gaps.push(FileGap::NationalAddress);
        }
    }
    Ok(gaps)
}

fn gaps_of(file: &Present) -> Vec<FileGap> {
    let saudi = file.nationality == "SAU";
    let resident = !saudi && !GCC.contains(&file.nationality.as_str());
    [
        (FileGap::NationalId, saudi && !file.national_id),
        (FileGap::IqamaNumber, resident && !file.iqama_number),
        (
            FileGap::IdentityDocument,
            (saudi || resident) && !file.identity_document,
        ),
        (FileGap::Contract, file.active && !file.contract),
        (FileGap::Iban, !file.iban),
        (FileGap::Mobile, !file.mobile),
        (FileGap::BirthDate, !file.birth_date),
        (FileGap::OrgUnit, !file.org_unit),
        (FileGap::Position, !file.position),
        (FileGap::Manager, file.manager_active.is_none()),
        (FileGap::ManagerInactive, file.manager_active == Some(false)),
        (
            FileGap::WorkLocation,
            file.company_has_locations && !file.work_location,
        ),
    ]
    .into_iter()
    .filter(|(_, missing)| *missing)
    .map(|(gap, _)| gap)
    .collect()
}

// --- what ends --------------------------------------------------------------------------------------

/// What of an ACTIVE employee ends within [`ENDING_WITHIN_DAYS`] days of `today` or has ended,
/// soonest first; nothing for one who has left. A document or qualification with a newer one of its
/// kind no longer counts, and neither does a probation that is over.
pub async fn ending(
    tx: &mut TenantTx,
    employee_id: Uuid,
    today: NaiveDate,
) -> Result<Vec<EndingItem>, AppError> {
    let until = today + chrono::Duration::days(i64::from(ENDING_WITHIN_DAYS));
    let rows: Vec<(Uuid, Option<String>, Option<String>, NaiveDate)> = sqlx::query_as(
        "SELECT d.id, d.document_type, NULL::text, d.expiry_date FROM identity_documents d \
         JOIN employees e ON e.tenant_id = d.tenant_id AND e.id = d.employee_id AND e.status = 'ACTIVE' \
         WHERE d.tenant_id = $1 AND d.employee_id = $2 AND d.expiry_date <= $3 \
           AND (d.document_type = 'OTHER' OR NOT EXISTS (SELECT 1 FROM identity_documents n \
             WHERE n.tenant_id = d.tenant_id AND n.employee_id = d.employee_id \
               AND n.document_type = d.document_type AND (n.expiry_date, n.id) > (d.expiry_date, d.id))) \
         UNION ALL \
         SELECT q.id, NULL::text, q.subject, q.expires_on FROM employee_qualifications q \
         JOIN employees e ON e.tenant_id = q.tenant_id AND e.id = q.employee_id AND e.status = 'ACTIVE' \
         WHERE q.tenant_id = $1 AND q.employee_id = $2 AND q.expires_on <= $3 \
           AND NOT EXISTS (SELECT 1 FROM employee_qualifications n \
             WHERE n.tenant_id = q.tenant_id AND n.employee_id = q.employee_id \
               AND n.subject = q.subject AND (n.expires_on, n.id) > (q.expires_on, q.id))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(until)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what ends"))?;
    let mut items = rows
        .into_iter()
        .map(|(record_id, document_type, qualification_subject, date)| {
            Ok(EndingItem {
                kind: if document_type.is_some() {
                    EndingKind::IdentityDocument
                } else {
                    EndingKind::Qualification
                },
                record_id,
                document_type: document_type
                    .as_deref()
                    .map(DocumentType::from_db)
                    .transpose()?,
                qualification_subject,
                date: CivilDate::from_naive(date),
                days_left: days_between(today, date),
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode what ends"))?;
    let scope = EmployeeScope::Only(vec![employee_id]);
    let contracts =
        insights::contract_dates(tx, &scope, today, NaiveDate::default(), until).await?;
    items.extend(
        contracts
            .into_iter()
            .filter(|date| date.kind == ContractDateKind::ContractEnd || date.days_left >= 0)
            .map(|date| EndingItem {
                kind: match date.kind {
                    ContractDateKind::ContractEnd => EndingKind::ContractEnd,
                    ContractDateKind::ProbationEnd => EndingKind::ProbationEnd,
                },
                record_id: date.contract_id,
                document_type: None,
                qualification_subject: None,
                date: date.date,
                days_left: date.days_left,
            }),
    );
    items.sort_by_key(|item| (item.date, item.record_id));
    Ok(items)
}

fn days_between(today: NaiveDate, day: NaiveDate) -> i32 {
    i32::try_from((day - today).num_days()).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn complete(nationality: &str) -> Present {
        Present {
            nationality: nationality.to_owned(),
            active: true,
            national_id: true,
            iqama_number: true,
            identity_document: true,
            contract: true,
            iban: true,
            mobile: true,
            birth_date: true,
            org_unit: true,
            position: true,
            manager_active: Some(true),
            work_location: true,
            company_has_locations: true,
        }
    }

    #[test]
    fn a_complete_file_lacks_nothing() {
        for nationality in ["SAU", "EGY", "KWT"] {
            assert!(gaps_of(&complete(nationality)).is_empty(), "{nationality}");
        }
    }

    #[test]
    fn the_identity_number_follows_the_nationality() {
        let without = |nationality: &str| {
            gaps_of(&Present {
                national_id: false,
                iqama_number: false,
                identity_document: false,
                ..complete(nationality)
            })
        };
        assert_eq!(
            without("SAU"),
            [FileGap::NationalId, FileGap::IdentityDocument]
        );
        assert_eq!(
            without("EGY"),
            [FileGap::IqamaNumber, FileGap::IdentityDocument]
        );
        assert!(without("KWT").is_empty());
    }

    #[test]
    fn a_rule_that_does_not_fit_the_person_is_not_a_gap() {
        let left = Present {
            active: false,
            contract: false,
            work_location: false,
            company_has_locations: false,
            manager_active: Some(false),
            ..complete("SAU")
        };
        assert_eq!(gaps_of(&left), [FileGap::ManagerInactive]);
        let no_manager = Present {
            manager_active: None,
            ..complete("SAU")
        };
        assert_eq!(gaps_of(&no_manager), [FileGap::Manager]);
    }
}
