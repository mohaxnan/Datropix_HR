//! Read-only people views for the Today board (card T-0119), read inside the caller's tenant
//! transaction (module-boundaries rule 2: other modules never query the people tables). The caller
//! (the `today` crate) checks its own permission first and passes the [`EmployeeScope`] its grants
//! cover; every function here only returns employees inside that scope, ACTIVE ones only.
//!
//! Names are returned for display; identity numbers never are.

use std::collections::HashMap;

use access::{Area, DataScope, Grants, Principal};
use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate};
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use crate::common::query_failed;
use crate::documents::{DocumentType, ExpiringDocument, to_expiring};
use crate::employees::full_name;
use crate::entities::EntityHistory;

/// The most rows one list returns (the board shows the first ones; counts are exact).
pub const MAX_ROWS: i64 = 1000;
/// The manager chain is followed at most this deep for a TEAM scope.
const MAX_TEAM_DEPTH: i32 = 10;

/// The employees a caller may see on the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmployeeScope {
    /// Company-wide grant.
    All,
    /// Exactly these employees (possibly none).
    Only(Vec<Uuid>),
}

impl EmployeeScope {
    /// `None` = no filter (bind as `$n::uuid[] IS NULL OR id = ANY($n)`).
    pub fn ids(&self) -> Option<Vec<Uuid>> {
        match self {
            EmployeeScope::All => None,
            EmployeeScope::Only(ids) => Some(ids.clone()),
        }
    }

    pub fn is_all(&self) -> bool {
        matches!(self, EmployeeScope::All)
    }

    pub fn covers(&self, employee_id: Uuid) -> bool {
        match self {
            EmployeeScope::All => true,
            EmployeeScope::Only(ids) => ids.contains(&employee_id),
        }
    }
}

/// An employee as a board row shows him (moved to the kernel in T-0140: approvals, access and
/// audit return it too).
pub use kernel::EmployeeRef;

/// Which contract date a [`ContractDate`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ContractDateKind {
    ContractEnd,
    ProbationEnd,
}

/// The end of a fixed-term contract or of a probation period, of the employee's LATEST contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ContractDate {
    pub contract_id: Uuid,
    pub employee: EmployeeRef,
    pub kind: ContractDateKind,
    pub date: CivilDate,
    /// Days from today (Asia/Riyadh); negative = already passed.
    pub days_left: i32,
}

/// An employee with a date (hire date, birthday this year).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PersonDate {
    pub employee: EmployeeRef,
    pub date: CivilDate,
}

/// (org unit or `None` = no unit, Arabic name, English name, count).
pub type OrgUnitCount = (Option<Uuid>, Option<String>, Option<String>, i64);

/// ACTIVE employees per legal entity and per org unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadcountRows {
    pub total: i64,
    pub by_legal_entity: Vec<(Uuid, i64)>,
    /// (org unit or `None` = no unit, Arabic name, English name, count).
    pub by_org_unit: Vec<OrgUnitCount>,
}

macro_rules! name_columns {
    () => {
        "e.id AS employee_id, e.employee_code, e.first_name_ar, e.second_name_ar, e.third_name_ar, \
         e.family_name_ar, e.first_name_en, e.second_name_en, e.third_name_en, e.family_name_en"
    };
}
pub(crate) use name_columns;

/// The employees covered by `grants` (of the caller's permission): LEGAL_ENTITY → its employees,
/// ORG_UNIT → the unit and every unit below it, TEAM → the employees under the caller's own
/// employee record (manager chain, 10 levels), SELF → the caller's own employee.
pub async fn scope_of(
    tx: &mut TenantTx,
    principal: &Principal,
    grants: &Grants,
) -> Result<EmployeeScope, AppError> {
    if grants.has_all() {
        return Ok(EmployeeScope::All);
    }
    let scopes = grants.scopes();
    let entities: Vec<Uuid> = scopes.iter().filter_map(|s| s.legal_entity_id()).collect();
    let units: Vec<Uuid> = scopes.iter().filter_map(|s| s.org_unit_id()).collect();
    let team = scopes.contains(&DataScope::Team);
    let own = scopes.contains(&DataScope::OwnSelf);
    // T-0145: a TEAM / SELF grant reach on a LEGAL_ENTITY / ORG_UNIT assignment = the overlap.
    let (mut team_entities, mut team_units, mut own_entities, mut own_units) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for scope in scopes {
        match *scope {
            DataScope::TeamIn(Area::LegalEntity(id)) => team_entities.push(id),
            DataScope::TeamIn(Area::OrgUnit(id)) => team_units.push(id),
            DataScope::OwnSelfIn(Area::LegalEntity(id)) => own_entities.push(id),
            DataScope::OwnSelfIn(Area::OrgUnit(id)) => own_units.push(id),
            _ => {}
        }
    }
    let any_team = team || !team_entities.is_empty() || !team_units.is_empty();
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "WITH RECURSIVE units (id) AS ( \
           SELECT id FROM org_units WHERE tenant_id = $1 AND id = ANY($3) \
           UNION \
           SELECT o.id FROM org_units o JOIN units u ON o.parent_id = u.id WHERE o.tenant_id = $1), \
         team_units (id) AS ( \
           SELECT id FROM org_units WHERE tenant_id = $1 AND id = ANY($9) \
           UNION \
           SELECT o.id FROM org_units o JOIN team_units u ON o.parent_id = u.id WHERE o.tenant_id = $1), \
         own_units (id) AS ( \
           SELECT id FROM org_units WHERE tenant_id = $1 AND id = ANY($11) \
           UNION \
           SELECT o.id FROM org_units o JOIN own_units u ON o.parent_id = u.id WHERE o.tenant_id = $1), \
         me AS (SELECT id FROM employees WHERE tenant_id = $1 AND membership_id = $4), \
         team (id, depth) AS ( \
           SELECT e.id, 1 FROM employees e JOIN me ON e.manager_id = me.id WHERE e.tenant_id = $1 AND $12 \
           UNION ALL \
           SELECT e.id, t.depth + 1 FROM employees e JOIN team t ON e.manager_id = t.id \
           WHERE e.tenant_id = $1 AND t.depth < $7) \
         SELECT id FROM employees WHERE tenant_id = $1 \
           AND (legal_entity_id = ANY($2) OR org_unit_id IN (SELECT id FROM units) \
                OR ($5 AND id IN (SELECT id FROM team)) OR ($6 AND membership_id = $4) \
                OR (id IN (SELECT id FROM team) \
                    AND (legal_entity_id = ANY($8) OR org_unit_id IN (SELECT id FROM team_units))) \
                OR (membership_id = $4 \
                    AND (legal_entity_id = ANY($10) OR org_unit_id IN (SELECT id FROM own_units)))) \
         ORDER BY id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&entities)
    .bind(&units)
    .bind(principal.membership_id)
    .bind(team)
    .bind(own)
    .bind(MAX_TEAM_DEPTH)
    .bind(&team_entities)
    .bind(&team_units)
    .bind(&own_entities)
    .bind(&own_units)
    .bind(any_team)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("resolve board scope"))?;
    Ok(EmployeeScope::Only(ids))
}

/// Documents of ACTIVE employees in scope that expire on or before `today + within_days`
/// (already expired ones included), soonest first, optionally of one type.
pub async fn expiring_documents(
    tx: &mut TenantTx,
    scope: &EmployeeScope,
    today: NaiveDate,
    within_days: i32,
    document_type: Option<DocumentType>,
) -> Result<Vec<ExpiringDocument>, AppError> {
    let rows = sqlx::query(
        "SELECT d.id, d.employee_id, d.document_type, d.expiry_date, d.expiry_date_hijri, \
           e.employee_code, e.first_name_ar, e.second_name_ar, e.third_name_ar, e.family_name_ar, \
           e.first_name_en, e.second_name_en, e.third_name_en, e.family_name_en \
         FROM identity_documents d \
         JOIN employees e ON e.tenant_id = d.tenant_id AND e.id = d.employee_id \
         WHERE d.tenant_id = $1 AND e.status = 'ACTIVE' AND d.expiry_date IS NOT NULL \
           AND d.expiry_date <= $2::date + $3::integer \
           AND ($4::uuid[] IS NULL OR e.id = ANY($4)) \
           AND ($5::text IS NULL OR d.document_type = $5) \
         ORDER BY d.expiry_date, d.id LIMIT $6",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(today)
    .bind(within_days)
    .bind(scope.ids())
    .bind(document_type.map(DocumentType::db_value))
    .bind(MAX_ROWS)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list expiring documents"))?;
    rows.iter()
        .map(|row| to_expiring(row, today))
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read expiring document"))
}

/// Contract ends and probation ends between `from` and `to` (inclusive) of the LATEST contract
/// of each ACTIVE employee in scope, soonest first.
pub async fn contract_dates(
    tx: &mut TenantTx,
    scope: &EmployeeScope,
    today: NaiveDate,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<ContractDate>, AppError> {
    let rows = sqlx::query(concat!(
        "WITH latest AS ( \
           SELECT c.id, c.employee_id, c.end_date, c.probation_end_date FROM contracts c \
           WHERE c.tenant_id = $1 AND NOT EXISTS (SELECT 1 FROM contracts n \
             WHERE n.tenant_id = c.tenant_id AND n.employee_id = c.employee_id \
               AND (n.start_date, n.id) > (c.start_date, c.id))), \
         dates AS ( \
           SELECT id, employee_id, 'CONTRACT_END' AS kind, end_date AS due FROM latest WHERE end_date IS NOT NULL \
           UNION ALL \
           SELECT id, employee_id, 'PROBATION_END', probation_end_date FROM latest \
           WHERE probation_end_date IS NOT NULL) \
         SELECT d.id AS contract_id, d.kind, d.due, ",
        name_columns!(),
        " FROM dates d JOIN employees e ON e.tenant_id = $1 AND e.id = d.employee_id \
         WHERE e.status = 'ACTIVE' AND d.due BETWEEN $2 AND $3 \
           AND ($4::uuid[] IS NULL OR e.id = ANY($4)) \
         ORDER BY d.due, d.id, d.kind LIMIT $5"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(to)
    .bind(scope.ids())
    .bind(MAX_ROWS)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list contract dates"))?;
    rows.iter()
        .map(|row| {
            let kind: String = row.try_get("kind")?;
            let due: NaiveDate = row.try_get("due")?;
            Ok(ContractDate {
                contract_id: row.try_get("contract_id")?,
                employee: to_ref(row)?,
                kind: if kind == "CONTRACT_END" {
                    ContractDateKind::ContractEnd
                } else {
                    ContractDateKind::ProbationEnd
                },
                date: CivilDate::from_naive(due),
                days_left: days_between(today, due),
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("read contract date"))
}

/// ACTIVE employees in scope hired between `from` and `to` (inclusive), by hire date.
pub async fn new_hires(
    tx: &mut TenantTx,
    scope: &EmployeeScope,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<PersonDate>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT e.hire_date AS day, ",
        name_columns!(),
        " FROM employees e WHERE e.tenant_id = $1 AND e.status = 'ACTIVE' \
           AND e.hire_date BETWEEN $2 AND $3 AND ($4::uuid[] IS NULL OR e.id = ANY($4)) \
         ORDER BY e.hire_date, e.employee_code LIMIT $5"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(to)
    .bind(scope.ids())
    .bind(MAX_ROWS)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list new hires"))?;
    rows.iter()
        .map(|row| {
            Ok(PersonDate {
                employee: to_ref(row)?,
                date: CivilDate::from_naive(row.try_get("day")?),
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("read new hire"))
}

/// ACTIVE employees in scope whose birthday falls between `from` and `to` (inclusive, at most a
/// year apart), by that day. A 29 February birthday is on 28 February in other years.
pub async fn birthdays(
    tx: &mut TenantTx,
    scope: &EmployeeScope,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<PersonDate>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT e.birth_date, ",
        name_columns!(),
        " FROM employees e WHERE e.tenant_id = $1 AND e.status = 'ACTIVE' AND e.birth_date IS NOT NULL \
           AND ($2::uuid[] IS NULL OR e.id = ANY($2))"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(scope.ids())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list birthdays"))?;
    let mut out = Vec::new();
    for row in &rows {
        let born: NaiveDate = row
            .try_get("birth_date")
            .map_err(query_failed("read birthday"))?;
        if let Some(day) = birthday_between(born, from, to) {
            out.push(PersonDate {
                employee: to_ref(row).map_err(query_failed("read birthday"))?,
                date: CivilDate::from_naive(day),
            });
        }
    }
    out.sort_by(|a, b| {
        (a.date, &a.employee.employee_code).cmp(&(b.date, &b.employee.employee_code))
    });
    Ok(out)
}

/// ACTIVE employees in scope per legal entity and per org unit (largest first).
pub async fn headcount(
    tx: &mut TenantTx,
    scope: &EmployeeScope,
) -> Result<HeadcountRows, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let by_legal_entity: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT legal_entity_id, count(*) FROM employees \
         WHERE tenant_id = $1 AND status = 'ACTIVE' AND ($2::uuid[] IS NULL OR id = ANY($2)) \
         GROUP BY legal_entity_id ORDER BY count(*) DESC, legal_entity_id",
    )
    .bind(tenant)
    .bind(scope.ids())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count by legal entity"))?;
    let by_org_unit: Vec<OrgUnitCount> = sqlx::query_as(
        "SELECT e.org_unit_id, u.name_ar, u.name_en, count(*) FROM employees e \
         LEFT JOIN org_units u ON u.tenant_id = e.tenant_id AND u.id = e.org_unit_id \
         WHERE e.tenant_id = $1 AND e.status = 'ACTIVE' AND ($2::uuid[] IS NULL OR e.id = ANY($2)) \
         GROUP BY e.org_unit_id, u.name_ar, u.name_en ORDER BY count(*) DESC, e.org_unit_id",
    )
    .bind(tenant)
    .bind(scope.ids())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count by org unit"))?;
    Ok(HeadcountRows {
        total: by_legal_entity.iter().map(|(_, count)| count).sum(),
        by_legal_entity,
        by_org_unit,
    })
}

/// The display refs of `ids` (unknown ids are left out), by employee code.
pub async fn employee_refs(tx: &mut TenantTx, ids: &[Uuid]) -> Result<Vec<EmployeeRef>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        name_columns!(),
        " FROM employees e WHERE e.tenant_id = $1 AND e.id = ANY($2) ORDER BY e.employee_code"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read employee refs"))?;
    rows.iter()
        .map(to_ref)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read employee ref"))
}

/// Who is looked for, and in which order. Everything set must hold.
#[derive(Debug, Clone, Copy, Default)]
pub struct PeopleFilter<'a> {
    /// Part of the employee number or of the Arabic or English name.
    pub q: Option<&'a str>,
    pub legal_entity_id: Option<Uuid>,
    /// The unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
    pub work_location_id: Option<Uuid>,
    pub position_id: Option<Uuid>,
    pub nationality: Option<&'a str>,
    pub business_unit_id: Option<Uuid>,
    pub order: PeopleOrder,
}

/// The order of [`ids_among`]. Ties fall back to the employee number.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PeopleOrder {
    /// The employee number.
    #[default]
    Number,
    /// The full Arabic name, as the employee list orders it.
    NameAr,
    NameEn,
}

impl PeopleOrder {
    const fn code(self) -> &'static str {
        match self {
            PeopleOrder::Number => "NUMBER",
            PeopleOrder::NameAr => "NAME_AR",
            PeopleOrder::NameEn => "NAME_EN",
        }
    }
}

/// Those of `among` (any status) whom the filter finds, in its order. No permission check: the caller only uses the ids to
/// filter and order rows the reader may already see.
pub async fn ids_among(
    tx: &mut TenantTx,
    among: &[Uuid],
    filter: &PeopleFilter<'_>,
) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT e.id FROM employees e WHERE e.tenant_id = $1 AND e.id = ANY($2) \
           AND ($3::text IS NULL OR e.employee_code ILIKE $3 \
             OR concat_ws(' ', e.first_name_ar, e.second_name_ar, e.third_name_ar, e.family_name_ar) ILIKE $3 \
             OR concat_ws(' ', e.first_name_en, e.second_name_en, e.third_name_en, e.family_name_en) ILIKE $3) \
           AND ($4::uuid IS NULL OR e.legal_entity_id = $4) \
           AND ($5::uuid IS NULL OR e.org_unit_id IN ( \
             WITH RECURSIVE sub (id) AS ( \
               SELECT id FROM org_units WHERE tenant_id = $1 AND id = $5 \
               UNION ALL \
               SELECT o.id FROM org_units o JOIN sub ON o.parent_id = sub.id WHERE o.tenant_id = $1) \
             SELECT id FROM sub)) \
           AND ($6::uuid IS NULL OR e.work_location_id = $6) \
           AND ($7::uuid IS NULL OR e.position_id = $7) \
           AND ($8::text IS NULL OR e.nationality = $8) \
           AND ($9::uuid IS NULL OR e.business_unit_id = $9) \
         ORDER BY CASE $10::text \
             WHEN 'NAME_AR' THEN concat_ws(' ', e.first_name_ar, e.second_name_ar, e.third_name_ar, e.family_name_ar) \
             WHEN 'NAME_EN' THEN concat_ws(' ', e.first_name_en, e.second_name_en, e.third_name_en, e.family_name_en) \
           END, e.employee_code, e.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(among)
    .bind(filter.q.map(contains))
    .bind(filter.legal_entity_id)
    .bind(filter.org_unit_id)
    .bind(filter.work_location_id)
    .bind(filter.position_id)
    .bind(filter.nationality)
    .bind(filter.business_unit_id)
    .bind(filter.order.code())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("filter employees"))
}

/// The legal entities of an employee over time, and his business unit now or when he left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmployeePlace {
    pub legal_entities: EntityHistory,
    pub business_unit: Option<PlaceUnit>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceUnit {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
}

/// The place of each of `ids` (any status). No permission check, as [`ids_among`].
pub async fn places_of(
    tx: &mut TenantTx,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, EmployeePlace>, AppError> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, legal_entity_id FROM employees WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the legal entities of employees"))?;
    let units: Vec<(Uuid, Uuid, String, String)> = sqlx::query_as(
        "SELECT e.id, b.id, b.name_ar, b.name_en FROM employees e \
         JOIN business_units b ON b.tenant_id = e.tenant_id AND b.id = e.business_unit_id \
         WHERE e.tenant_id = $1 AND e.id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the business units of employees"))?;
    let mut units: HashMap<Uuid, PlaceUnit> = units
        .into_iter()
        .map(|(person, id, name_ar, name_en)| {
            let unit = PlaceUnit {
                id,
                name_ar,
                name_en,
            };
            (person, unit)
        })
        .collect();
    let histories = crate::entities::histories_of(tx, &rows).await?;
    Ok(histories
        .into_iter()
        .map(|(person, legal_entities)| {
            let business_unit = units.remove(&person);
            let place = EmployeePlace {
                legal_entities,
                business_unit,
            };
            (person, place)
        })
        .collect())
}

/// The LIKE pattern of "contains `text`", its own wildcards taken literally.
fn contains(text: &str) -> String {
    let escaped: String = text
        .chars()
        .flat_map(|c| match c {
            '%' | '_' | '\\' => vec!['\\', c],
            other => vec![other],
        })
        .collect();
    format!("%{escaped}%")
}

/// The ids of employees (any status) whose code or any Arabic / English name part contains `text`
/// (case-insensitive), at most `limit` (card T-0148: the tasks search by the employee concerned).
/// No permission check: the caller only uses the ids to filter rows the reader may already see.
pub async fn ids_matching_name(
    tx: &mut TenantTx,
    text: &str,
    limit: i64,
) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT id FROM employees WHERE tenant_id = $1 AND ( \
           employee_code ILIKE $2 \
           OR concat_ws(' ', first_name_ar, second_name_ar, third_name_ar, family_name_ar) ILIKE $2 \
           OR concat_ws(' ', first_name_en, second_name_en, third_name_en, family_name_en) ILIKE $2) \
         ORDER BY employee_code LIMIT $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(contains(text))
    .bind(limit)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("search employee names"))
}

/// The display refs of the people behind `refs` (card T-0140): each reference is an employee id
/// or a membership id of this company (approvals subjects are either); keyed by the reference
/// given. References without an employee record are left out. No permission check: the caller
/// shows them only next to a record the reader may already see.
pub async fn refs_by_employee_or_membership(
    tx: &mut TenantTx,
    refs: &[Uuid],
) -> Result<HashMap<Uuid, EmployeeRef>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT e.membership_id, ",
        name_columns!(),
        " FROM employees e WHERE e.tenant_id = $1 AND (e.id = ANY($2) OR e.membership_id = ANY($2))"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(refs)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read employee refs by reference"))?;
    let mut out = HashMap::new();
    for row in &rows {
        let employee = to_ref(row).map_err(query_failed("read employee ref"))?;
        let membership: Option<Uuid> = row
            .try_get("membership_id")
            .map_err(query_failed("read employee ref"))?;
        if let Some(membership) = membership.filter(|m| refs.contains(m)) {
            out.insert(membership, employee.clone());
        }
        if refs.contains(&employee.id) {
            out.insert(employee.id, employee);
        }
    }
    Ok(out)
}

/// The display refs of the employees linked to `user_ids` in this company (audit actors, T-0140),
/// keyed by user id. Users without an employee record are left out. No permission check.
pub async fn refs_by_user(
    tx: &mut TenantTx,
    user_ids: &[Uuid],
) -> Result<HashMap<Uuid, EmployeeRef>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT m.user_id, ",
        name_columns!(),
        " FROM employees e JOIN user_memberships m ON m.tenant_id = e.tenant_id AND m.id = e.membership_id \
         WHERE e.tenant_id = $1 AND m.user_id = ANY($2)"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(user_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read employee refs by user"))?;
    let mut out = HashMap::new();
    for row in &rows {
        let employee = to_ref(row).map_err(query_failed("read employee ref"))?;
        let user: Uuid = row
            .try_get("user_id")
            .map_err(query_failed("read employee ref"))?;
        out.insert(user, employee);
    }
    Ok(out)
}

/// The caller's own reporting line (card T-0140, UAT finding L7): the ACTIVE employees under his
/// employee record in the manager chain (10 levels), by employee code. Nobody else is ever
/// returned, so no permission is needed; empty without an employee record or reports.
pub async fn my_team(
    tx: &mut TenantTx,
    principal: &Principal,
) -> Result<Vec<EmployeeRef>, AppError> {
    let scope = scope_of(tx, principal, &Grants::new(vec![DataScope::Team])).await?;
    let ids = scope.ids().unwrap_or_default();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(concat!(
        "SELECT ",
        name_columns!(),
        " FROM employees e WHERE e.tenant_id = $1 AND e.id = ANY($2) AND e.status = 'ACTIVE' \
         ORDER BY e.employee_code"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read my team"))?;
    rows.iter()
        .map(to_ref)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read team member"))
}

/// The day of the birthday between `from` and `to` (inclusive), if any.
pub fn birthday_between(born: NaiveDate, from: NaiveDate, to: NaiveDate) -> Option<NaiveDate> {
    (from.year()..=to.year())
        .filter_map(|year| {
            NaiveDate::from_ymd_opt(year, born.month(), born.day())
                .or_else(|| NaiveDate::from_ymd_opt(year, 2, 28))
        })
        .find(|day| *day >= from && *day <= to)
}

fn days_between(today: NaiveDate, day: NaiveDate) -> i32 {
    i32::try_from((day - today).num_days()).unwrap_or(i32::MAX)
}

pub(crate) fn to_ref(row: &sqlx::postgres::PgRow) -> Result<EmployeeRef, sqlx::Error> {
    let names = |columns: [&str; 4]| -> Result<String, sqlx::Error> {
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
    Ok(EmployeeRef {
        id: row.try_get("employee_id")?,
        employee_code: row.try_get("employee_code")?,
        full_name_ar: names([
            "first_name_ar",
            "second_name_ar",
            "third_name_ar",
            "family_name_ar",
        ])?,
        full_name_en: names([
            "first_name_en",
            "second_name_en",
            "third_name_en",
            "family_name_en",
        ])?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn birthdays_in_a_window() {
        let born = date(1990, 12, 14);
        assert_eq!(
            birthday_between(born, date(2026, 12, 13), date(2026, 12, 19)),
            Some(date(2026, 12, 14))
        );
        assert_eq!(
            birthday_between(born, date(2026, 12, 15), date(2026, 12, 21)),
            None
        );
        // A week across the new year.
        let new_year = date(1985, 1, 2);
        assert_eq!(
            birthday_between(new_year, date(2026, 12, 27), date(2027, 1, 2)),
            Some(date(2027, 1, 2))
        );
        // 29 February → 28 February in a common year.
        let leap = date(2000, 2, 29);
        assert_eq!(
            birthday_between(leap, date(2027, 2, 28), date(2027, 3, 6)),
            Some(date(2027, 2, 28))
        );
        assert_eq!(
            birthday_between(leap, date(2028, 2, 27), date(2028, 3, 4)),
            Some(date(2028, 2, 29))
        );
    }

    #[test]
    fn scope_filter() {
        let id = Uuid::now_v7();
        assert!(EmployeeScope::All.covers(id));
        assert_eq!(EmployeeScope::All.ids(), None);
        let only = EmployeeScope::Only(vec![id]);
        assert!(only.covers(id) && !only.covers(Uuid::now_v7()));
        assert_eq!(only.ids(), Some(vec![id]));
        assert!(!EmployeeScope::Only(Vec::new()).is_all());
    }
}
