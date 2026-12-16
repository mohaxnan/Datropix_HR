//! Read-only people views for the reports module (card T-0129), read inside the caller's tenant
//! transaction (module-boundaries rule 2: other modules never query the people tables). The caller
//! (the `reports` crate) checks its own permission first and passes the [`EmployeeScope`] its grants
//! cover; every function here only returns employees inside that scope.
//!
//! Names, org unit, position, nationality GROUP (Saudi or not) and gender are returned; identity
//! numbers, IBAN, birth date and mobile never are.

use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, FieldError};
use sqlx::Row;
use uuid::Uuid;

use crate::common::query_failed;
use crate::employees::full_name;
use crate::insights::EmployeeScope;

/// The most employees one report covers; more → 422 TOO_MANY_ROWS (narrow the filter).
pub const MAX_REPORT_EMPLOYEES: i64 = 10_000;
/// ISO 3166-1 alpha-3 of Saudi Arabia (`employees.nationality`).
const SAUDI: &str = "SAU";

/// Which employees a report covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RosterFilter {
    /// Employed on at least one day of `from..=to` (hire date ≤ to, no end date or end date ≥ from).
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub legal_entity_id: Option<Uuid>,
    /// The org unit AND every unit below it.
    pub org_unit_id: Option<Uuid>,
}

/// One employee as the reports show him.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RosterEmployee {
    pub id: Uuid,
    pub employee_code: String,
    pub full_name_ar: String,
    pub full_name_en: String,
    pub legal_entity_id: Uuid,
    pub org_unit_id: Option<Uuid>,
    pub org_unit_name_ar: Option<String>,
    pub org_unit_name_en: Option<String>,
    pub position_id: Option<Uuid>,
    pub position_title_ar: Option<String>,
    pub position_title_en: Option<String>,
    /// Nationality is Saudi (the only nationality fact a report carries).
    pub saudi: bool,
    /// `MALE` / `FEMALE`.
    pub gender: String,
    pub hire_date: NaiveDate,
    pub end_date: Option<NaiveDate>,
}

impl RosterEmployee {
    /// Employed on `day` (hire date ≤ day ≤ end date).
    pub fn employed_on(&self, day: NaiveDate) -> bool {
        self.hire_date <= day && self.end_date.is_none_or(|end| day <= end)
    }
}

/// The employees in `scope` that match `filter`, by employee code. 422 TOO_MANY_ROWS above
/// [`MAX_REPORT_EMPLOYEES`].
pub async fn roster(
    tx: &mut TenantTx,
    scope: &EmployeeScope,
    filter: &RosterFilter,
) -> Result<Vec<RosterEmployee>, AppError> {
    let rows = sqlx::query(
        "WITH RECURSIVE units (id) AS ( \
           SELECT id FROM org_units WHERE tenant_id = $1 AND id = $5 \
           UNION \
           SELECT o.id FROM org_units o JOIN units u ON o.parent_id = u.id WHERE o.tenant_id = $1) \
         SELECT e.id, e.employee_code, e.first_name_ar, e.second_name_ar, e.third_name_ar, e.family_name_ar, \
           e.first_name_en, e.second_name_en, e.third_name_en, e.family_name_en, e.legal_entity_id, \
           e.org_unit_id, u.name_ar AS unit_ar, u.name_en AS unit_en, e.position_id, \
           p.title_ar AS position_ar, p.title_en AS position_en, e.nationality = $6 AS saudi, e.gender, \
           e.hire_date, e.end_date \
         FROM employees e \
         LEFT JOIN org_units u ON u.tenant_id = e.tenant_id AND u.id = e.org_unit_id \
         LEFT JOIN positions p ON p.tenant_id = e.tenant_id AND p.id = e.position_id \
         WHERE e.tenant_id = $1 AND e.hire_date <= $3 AND (e.end_date IS NULL OR e.end_date >= $2) \
           AND ($4::uuid IS NULL OR e.legal_entity_id = $4) \
           AND ($5::uuid IS NULL OR e.org_unit_id IN (SELECT id FROM units)) \
           AND ($7::uuid[] IS NULL OR e.id = ANY($7)) \
         ORDER BY e.employee_code LIMIT $8",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.from)
    .bind(filter.to)
    .bind(filter.legal_entity_id)
    .bind(filter.org_unit_id)
    .bind(SAUDI)
    .bind(scope.ids())
    .bind(MAX_REPORT_EMPLOYEES + 1)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list report roster"))?;
    if i64::try_from(rows.len()).unwrap_or(i64::MAX) > MAX_REPORT_EMPLOYEES {
        return Err(AppError::validation(vec![FieldError {
            field: "org_unit_id".to_owned(),
            code: "TOO_MANY_ROWS".to_owned(),
        }]));
    }
    rows.iter()
        .map(to_roster)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read report roster"))
}

/// The (Arabic, English) name of an org unit, for a report's heading (T-0168); `None` = no such unit
/// in this tenant.
pub async fn org_unit_name(
    tx: &mut TenantTx,
    org_unit_id: Uuid,
) -> Result<Option<(String, String)>, AppError> {
    sqlx::query_as("SELECT name_ar, name_en FROM org_units WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(org_unit_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read org unit name"))
}

/// Does the scope hold an employee of this legal entity? Company-wide: always, also for an unknown id.
pub async fn reaches_entity(
    tx: &mut TenantTx,
    scope: &EmployeeScope,
    legal_entity_id: Uuid,
) -> Result<bool, AppError> {
    let Some(ids) = scope.ids() else {
        return Ok(true);
    };
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM employees \
           WHERE tenant_id = $1 AND id = ANY($2) AND legal_entity_id = $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .bind(legal_entity_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check the reach of a legal entity"))
}

/// Does the scope hold an employee of this org unit or any unit below it? Company-wide: always, also
/// for an unknown id.
pub async fn reaches_unit(
    tx: &mut TenantTx,
    scope: &EmployeeScope,
    org_unit_id: Uuid,
) -> Result<bool, AppError> {
    let Some(ids) = scope.ids() else {
        return Ok(true);
    };
    sqlx::query_scalar(
        "WITH RECURSIVE units (id) AS ( \
           SELECT id FROM org_units WHERE tenant_id = $1 AND id = $3 \
           UNION \
           SELECT o.id FROM org_units o JOIN units u ON o.parent_id = u.id WHERE o.tenant_id = $1) \
         SELECT EXISTS (SELECT 1 FROM employees \
           WHERE tenant_id = $1 AND id = ANY($2) AND org_unit_id IN (SELECT id FROM units))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .bind(org_unit_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check the reach of an org unit"))
}

/// Keeps the scope's employees that are in `ids` (the roster of a report as a scope).
pub fn scope_of_ids(ids: impl IntoIterator<Item = Uuid>) -> EmployeeScope {
    let mut ids: Vec<Uuid> = ids.into_iter().collect();
    ids.sort_unstable();
    ids.dedup();
    EmployeeScope::Only(ids)
}

/// The intersection of two scopes.
pub fn intersect(a: &EmployeeScope, b: &EmployeeScope) -> EmployeeScope {
    match (a, b) {
        (EmployeeScope::All, other) | (other, EmployeeScope::All) => other.clone(),
        (EmployeeScope::Only(left), EmployeeScope::Only(_)) => {
            scope_of_ids(left.iter().copied().filter(|id| b.covers(*id)))
        }
    }
}

fn to_roster(row: &sqlx::postgres::PgRow) -> Result<RosterEmployee, sqlx::Error> {
    let name = |columns: [&str; 4]| -> Result<String, sqlx::Error> {
        let mut parts: Vec<Option<String>> = Vec::with_capacity(4);
        for column in columns {
            parts.push(row.try_get(column)?);
        }
        Ok(full_name([
            parts[0].as_deref(),
            parts[1].as_deref(),
            parts[2].as_deref(),
            parts[3].as_deref(),
        ]))
    };
    Ok(RosterEmployee {
        id: row.try_get("id")?,
        employee_code: row.try_get("employee_code")?,
        full_name_ar: name([
            "first_name_ar",
            "second_name_ar",
            "third_name_ar",
            "family_name_ar",
        ])?,
        full_name_en: name([
            "first_name_en",
            "second_name_en",
            "third_name_en",
            "family_name_en",
        ])?,
        legal_entity_id: row.try_get("legal_entity_id")?,
        org_unit_id: row.try_get("org_unit_id")?,
        org_unit_name_ar: row.try_get("unit_ar")?,
        org_unit_name_en: row.try_get("unit_en")?,
        position_id: row.try_get("position_id")?,
        position_title_ar: row.try_get("position_ar")?,
        position_title_en: row.try_get("position_en")?,
        saudi: row.try_get("saudi")?,
        gender: row.try_get("gender")?,
        hire_date: row.try_get("hire_date")?,
        end_date: row.try_get("end_date")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    #[test]
    fn scopes_intersect() {
        let all = EmployeeScope::All;
        let some = scope_of_ids([id(3), id(1), id(2), id(1)]);
        assert_eq!(some, EmployeeScope::Only(vec![id(1), id(2), id(3)]));
        assert_eq!(intersect(&all, &all), EmployeeScope::All);
        assert_eq!(intersect(&all, &some), some);
        assert_eq!(intersect(&some, &all), some);
        let other = scope_of_ids([id(2), id(3), id(4)]);
        assert_eq!(
            intersect(&some, &other),
            EmployeeScope::Only(vec![id(2), id(3)])
        );
        assert_eq!(
            intersect(&some, &EmployeeScope::Only(vec![])),
            EmployeeScope::Only(vec![])
        );
    }

    #[test]
    fn employment_days() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 6, d).unwrap();
        let employee = RosterEmployee {
            id: id(1),
            employee_code: "E1".into(),
            full_name_ar: String::new(),
            full_name_en: String::new(),
            legal_entity_id: id(9),
            org_unit_id: None,
            org_unit_name_ar: None,
            org_unit_name_en: None,
            position_id: None,
            position_title_ar: None,
            position_title_en: None,
            saudi: true,
            gender: "MALE".into(),
            hire_date: day(10),
            end_date: Some(day(20)),
        };
        assert!(!employee.employed_on(day(9)));
        assert!(employee.employed_on(day(10)) && employee.employed_on(day(20)));
        assert!(!employee.employed_on(day(21)));
    }
}
