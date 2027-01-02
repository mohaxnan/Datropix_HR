//! Where the active employees of the company work (T-0283): a list another module lets somebody choose from, with the unit,
//! location, job title, grade and legal entity it can be filtered by. No identity number and no pay.

use db::TenantTx;
use kernel::{AppError, EmployeeRef};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::common::query_failed;
use crate::insights::{name_columns, to_ref};

/// A record of the company and its two names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
}

/// An employee and where he works. `None` = not set in his file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    pub employee: EmployeeRef,
    pub active: bool,
    pub legal_entity: Option<Named>,
    pub org_unit: Option<Named>,
    pub work_location: Option<Named>,
    pub position: Option<Named>,
    pub grade: Option<Named>,
}

/// Every ACTIVE employee, and those of `also` whatever their state; by employee number. No right is checked here.
pub async fn placements(tx: &mut TenantTx, also: &[Uuid]) -> Result<Vec<Placement>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        name_columns!(),
        ", e.status = 'ACTIVE' AS active, \
         n.id AS entity_id, n.name_ar AS entity_ar, n.name_en AS entity_en, \
         o.id AS unit_id, o.name_ar AS unit_ar, o.name_en AS unit_en, \
         l.id AS location_id, l.name_ar AS location_ar, l.name_en AS location_en, \
         p.id AS position_id, p.title_ar AS position_ar, p.title_en AS position_en, \
         g.id AS grade_id, g.name_ar AS grade_ar, g.name_en AS grade_en \
         FROM employees e \
         LEFT JOIN legal_entities n ON n.tenant_id = e.tenant_id AND n.id = e.legal_entity_id \
         LEFT JOIN org_units o ON o.tenant_id = e.tenant_id AND o.id = e.org_unit_id \
         LEFT JOIN work_locations l ON l.tenant_id = e.tenant_id AND l.id = e.work_location_id \
         LEFT JOIN positions p ON p.tenant_id = e.tenant_id AND p.id = e.position_id \
         LEFT JOIN grades g ON g.tenant_id = e.tenant_id AND g.id = e.grade_id \
         WHERE e.tenant_id = $1 AND (e.status = 'ACTIVE' OR e.id = ANY($2)) ORDER BY e.employee_code"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(also)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read where employees work"))?;
    rows.iter()
        .map(|row| {
            Ok(Placement {
                employee: to_ref(row)?,
                active: row.try_get("active")?,
                legal_entity: named(row, ["entity_id", "entity_ar", "entity_en"])?,
                org_unit: named(row, ["unit_id", "unit_ar", "unit_en"])?,
                work_location: named(row, ["location_id", "location_ar", "location_en"])?,
                position: named(row, ["position_id", "position_ar", "position_en"])?,
                grade: named(row, ["grade_id", "grade_ar", "grade_en"])?,
            })
        })
        .collect::<Result<_, sqlx::Error>>()
        .map_err(query_failed("decode where employees work"))
}

fn named(row: &PgRow, [id, ar, en]: [&str; 3]) -> Result<Option<Named>, sqlx::Error> {
    let Some(id) = row.try_get::<Option<Uuid>, _>(id)? else {
        return Ok(None);
    };
    Ok(Some(Named {
        id,
        name_ar: row.try_get(ar)?,
        name_en: row.try_get::<Option<String>, _>(en)?.unwrap_or_default(),
    }))
}

/// The job title (Arabic, English) of each of `ids` that has one, whatever his state. No right is checked here.
pub async fn job_titles_of(
    tx: &mut TenantTx,
    ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, (String, Option<String>)>, AppError> {
    let rows: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT e.id, p.title_ar, p.title_en FROM employees e \
         JOIN positions p ON p.tenant_id = e.tenant_id AND p.id = e.position_id \
         WHERE e.tenant_id = $1 AND e.id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read job titles"))?;
    Ok(rows
        .into_iter()
        .map(|(id, ar, en)| (id, (ar, en)))
        .collect())
}
