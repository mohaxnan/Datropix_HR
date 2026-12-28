//! THE resolver of employee groups (T-0172): every reader of membership (the preview, the members
//! list, the counts, the approvals port) goes through [`resolve`] or [`members_of`]. Membership is
//! never stored: it is computed from today's employee data, so a new joiner or a move enters or
//! leaves a group without any other step. ACTIVE employees only.
//!
//! The reporting line and the values of company choice fields are read only when a condition of
//! the groups being resolved needs them ([`Needs`]).

use std::collections::{HashMap, HashSet};

use approvals::condition::Facts;
use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use serde_json::Value;
use sqlx::Row;
use uuid::Uuid;

use super::rules::{GroupRules, NamedMode, Person, Why, evaluate};
use crate::common::query_failed;

/// What membership is computed from: the kind is not needed (a STATIC group has no rule sets).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Definition {
    pub rules: GroupRules,
    pub named: HashMap<Uuid, NamedMode>,
}

/// The facts beyond the employee row that some definitions read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Needs {
    /// Everybody above each person (UNDER_EMPLOYEE).
    pub reporting_line: bool,
    /// The company fields whose choices are read (CUSTOM_FIELD).
    pub custom_fields: Vec<Uuid>,
}

impl Needs {
    pub(crate) fn of<'a>(definitions: impl IntoIterator<Item = &'a Definition>) -> Needs {
        let mut needs = Needs::default();
        let mut fields = HashSet::new();
        for definition in definitions {
            needs.reporting_line |= definition.rules.reads_reporting_line();
            fields.extend(definition.rules.custom_fields());
        }
        needs.custom_fields = fields.into_iter().collect();
        needs.custom_fields.sort_unstable();
        needs
    }
}

/// The longest reporting line walked; a longer one (or a circle in old data) ends there.
const MAX_LINE: usize = 200;

/// Everybody above `employee` in the reporting line, nearest first. The walk ends at the top, at
/// the first person met twice (a circle in old data) or after [`MAX_LINE`] people; the person is
/// never above himself.
pub(crate) fn managers_above(managers: &HashMap<Uuid, Option<Uuid>>, employee: Uuid) -> Vec<Uuid> {
    let mut line = Vec::new();
    let mut seen = HashSet::from([employee]);
    let mut at = managers.get(&employee).copied().flatten();
    while let Some(current) = at {
        if line.len() >= MAX_LINE || !seen.insert(current) {
            break;
        }
        line.push(current);
        at = managers.get(&current).copied().flatten();
    }
    line
}

/// The stored definitions of `groups` that exist in this tenant (others are left out).
pub(crate) async fn definitions(
    tx: &mut TenantTx,
    groups: &[Uuid],
) -> Result<HashMap<Uuid, Definition>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let rows =
        sqlx::query("SELECT id, rules FROM employee_groups WHERE tenant_id = $1 AND id = ANY($2)")
            .bind(tenant)
            .bind(groups)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read group rules"))?;
    let mut found = HashMap::new();
    for row in rows {
        let id: Uuid = row.try_get("id").map_err(query_failed("read group"))?;
        let rules: serde_json::Value = row.try_get("rules").map_err(query_failed("read group"))?;
        let rules: GroupRules = serde_json::from_value(rules).map_err(|_| {
            tracing::error!("stored employee group rules do not parse");
            AppError::internal()
        })?;
        found.insert(
            id,
            Definition {
                rules,
                named: HashMap::new(),
            },
        );
    }
    let named: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT group_id, employee_id, mode FROM employee_group_people \
         WHERE tenant_id = $1 AND group_id = ANY($2)",
    )
    .bind(tenant)
    .bind(groups)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read group people"))?;
    for (group, employee, mode) in named {
        let mode = NamedMode::from_db(&mode).map_err(query_failed("read group person"))?;
        if let Some(definition) = found.get_mut(&group) {
            definition.named.insert(employee, mode);
        }
    }
    Ok(found)
}

/// (id, legal entity, org unit, work location, position, manager, hire date, contract type,
/// probation end).
type PersonRow = (
    Uuid,
    Uuid,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    NaiveDate,
    Option<String>,
    Option<NaiveDate>,
);

/// Today's facts of every ACTIVE employee (or just `only`), oldest hire first, with what `needs`
/// asks for.
pub(crate) async fn people(
    tx: &mut TenantTx,
    only: Option<Uuid>,
    needs: &Needs,
) -> Result<Vec<Person>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let rows: Vec<PersonRow> = sqlx::query_as(
        "SELECT e.id, e.legal_entity_id, e.org_unit_id, e.work_location_id, e.position_id, e.manager_id, \
           e.hire_date, c.contract_type, c.probation_end_date \
         FROM employees e \
         LEFT JOIN LATERAL ( \
           SELECT contract_type, probation_end_date FROM contracts \
           WHERE tenant_id = e.tenant_id AND employee_id = e.id \
           ORDER BY start_date DESC, id DESC LIMIT 1) c ON true \
         WHERE e.tenant_id = $1 AND e.status = 'ACTIVE' AND ($2::uuid IS NULL OR e.id = $2) \
         ORDER BY e.hire_date, e.employee_code LIMIT 20000",
    )
    .bind(tenant)
    .bind(only)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read group candidates"))?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let parents = crate::directory::unit_parents(tx).await?;
    let managers = if needs.reporting_line {
        reporting_lines(tx).await?
    } else {
        HashMap::new()
    };
    let ids: Vec<Uuid> = rows.iter().map(|row| row.0).collect();
    let mut choices: HashMap<Uuid, HashMap<Uuid, Vec<String>>> = HashMap::new();
    for field in &needs.custom_fields {
        for (employee, value) in crate::custom_fields::values_of(tx, *field, &ids).await? {
            if let Some(held) = value.option_ids {
                choices.entry(employee).or_default().insert(*field, held);
            }
        }
    }
    let mut people: Vec<Person> = rows
        .into_iter()
        .map(
            |(
                id,
                legal_entity_id,
                unit,
                work_location_id,
                position_id,
                manager_id,
                hire_date,
                contract_type,
                probation_end,
            )| {
                Person {
                    id,
                    legal_entity_id,
                    org_units: crate::directory::units_up(&parents, unit),
                    work_location_id,
                    position_id,
                    manager_id,
                    hire_date,
                    contract_type,
                    probation_end,
                    managers_above: Vec::new(),
                    choices: HashMap::new(),
                }
            },
        )
        .collect();
    for person in &mut people {
        if needs.reporting_line {
            person.managers_above = managers_above(&managers, person.id);
        }
        if let Some(held) = choices.remove(&person.id) {
            person.choices = held;
        }
    }
    Ok(people)
}

/// The `employee.*` facts a path condition reads about one employee on `today` (approvals
/// `fact_catalog::EMPLOYEE_FACTS`, T-0236 slice 6): what a group condition reads of [`Person`], by the
/// same rules (the latest contract; full months since the hire date; in probation until its last day),
/// so "in the group" and "the condition holds" never disagree. Unlike [`people`] the employee may
/// have any status: a request about somebody who has left still finds its path. A fact he does not
/// have is left out. Empty = no such employee in this tenant.
pub(crate) async fn condition_facts(
    tx: &mut TenantTx,
    employee: Uuid,
    today: NaiveDate,
) -> Result<Facts, AppError> {
    let row: Option<PersonRow> = sqlx::query_as(
        "SELECT e.id, e.legal_entity_id, e.org_unit_id, e.work_location_id, e.position_id, e.manager_id, \
           e.hire_date, c.contract_type, c.probation_end_date \
         FROM employees e \
         LEFT JOIN LATERAL ( \
           SELECT contract_type, probation_end_date FROM contracts \
           WHERE tenant_id = e.tenant_id AND employee_id = e.id \
           ORDER BY start_date DESC, id DESC LIMIT 1) c ON true \
         WHERE e.tenant_id = $1 AND e.id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read condition facts"))?;
    let mut facts = Facts::new();
    let Some((_, entity, unit, location, position, manager, hired, contract_type, probation_end)) =
        row
    else {
        return Ok(facts);
    };
    let ids = [
        ("legal_entity_id", Some(entity)),
        ("org_unit_id", unit),
        ("work_location_id", location),
        ("position_id", position),
        ("manager_id", manager),
    ];
    for (key, id) in ids {
        if let Some(id) = id {
            facts.insert(key.to_owned(), Value::String(id.to_string()));
        }
    }
    if let Some(contract_type) = contract_type {
        facts.insert("contract_type".to_owned(), Value::String(contract_type));
    }
    facts.insert(
        "service_months".to_owned(),
        Value::from(approvals::audience::full_months(hired, today)),
    );
    facts.insert(
        "in_probation".to_owned(),
        Value::Bool(probation_end.is_some_and(|end| today <= end)),
    );
    // The list facts (always there, possibly empty, so "has none of" holds for somebody without a
    // unit or a manager): the unit with the units above it, and the whole reporting line above him.
    let parents = crate::directory::unit_parents(tx).await?;
    let ids =
        |ids: Vec<Uuid>| Value::Array(ids.iter().map(|id| Value::String(id.to_string())).collect());
    facts.insert(
        "org_unit_ids".to_owned(),
        ids(crate::directory::units_up(&parents, unit)),
    );
    facts.insert(
        "manager_ids_above".to_owned(),
        ids(line_above(tx, employee).await?),
    );
    Ok(facts)
}

/// Everybody above `employee` in the reporting line, nearest first, as [`managers_above`] walks it
/// (at most [`MAX_LINE`] people; a circle in old data ends at the first person met twice), read for
/// this one line only.
async fn line_above(tx: &mut TenantTx, employee: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "WITH RECURSIVE line (id, depth, seen) AS ( \
           SELECT e.manager_id, 1, ARRAY[e.id] FROM employees e \
           WHERE e.tenant_id = $1 AND e.id = $2 AND e.manager_id IS NOT NULL \
           UNION ALL \
           SELECT m.manager_id, line.depth + 1, line.seen || m.id \
           FROM line JOIN employees m ON m.tenant_id = $1 AND m.id = line.id \
           WHERE m.manager_id IS NOT NULL AND NOT (m.id = ANY(line.seen)) AND line.depth < $3) \
         SELECT id FROM line WHERE NOT (id = ANY(seen)) ORDER BY depth",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(i32::try_from(MAX_LINE).unwrap_or(i32::MAX))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the reporting line"))
}

/// The direct manager of every employee of the company, former ones too (a line may pass through
/// somebody who has left).
async fn reporting_lines(tx: &mut TenantTx) -> Result<HashMap<Uuid, Option<Uuid>>, AppError> {
    Ok(sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
        "SELECT id, manager_id FROM employees WHERE tenant_id = $1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read reporting lines"))?
    .into_iter()
    .collect())
}

/// The members of one definition among `people`, with why, in the order of `people`.
pub(crate) fn members_of(
    definition: &Definition,
    people: &[Person],
    today: NaiveDate,
) -> Vec<(Uuid, Why)> {
    people
        .iter()
        .filter_map(|person| {
            evaluate(&definition.rules, &definition.named, person, today)
                .map(|why| (person.id, why))
        })
        .collect()
}

/// The members (with why) of each of `groups` that exists, on `today`; `only` = just that
/// employee (or nobody). One read of the people for all the groups.
pub async fn resolve(
    tx: &mut TenantTx,
    groups: &[Uuid],
    only: Option<Uuid>,
    today: NaiveDate,
) -> Result<HashMap<Uuid, Vec<(Uuid, Why)>>, AppError> {
    let definitions = definitions(tx, groups).await?;
    if definitions.is_empty() {
        return Ok(HashMap::new());
    }
    let people = people(tx, only, &Needs::of(definitions.values())).await?;
    Ok(definitions
        .iter()
        .map(|(group, definition)| (*group, members_of(definition, &people, today)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reporting_line_is_walked_to_the_top_and_a_circle_ends_it() {
        let (top, middle, low, alone) = (
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
        );
        let mut managers = HashMap::from([
            (top, None),
            (middle, Some(top)),
            (low, Some(middle)),
            (alone, None),
        ]);
        assert_eq!(managers_above(&managers, low), vec![middle, top]);
        assert_eq!(managers_above(&managers, top), Vec::<Uuid>::new());
        assert_eq!(managers_above(&managers, alone), Vec::<Uuid>::new());
        // Unknown person: nobody above.
        assert!(managers_above(&managers, Uuid::now_v7()).is_empty());
        // Old data with a circle top -> low -> middle -> top: each walk ends, nobody is above himself.
        managers.insert(top, Some(low));
        assert_eq!(managers_above(&managers, low), vec![middle, top]);
        assert_eq!(managers_above(&managers, top), vec![low, middle]);
        // A circle that does not pass through the person.
        managers.insert(alone, Some(low));
        assert_eq!(managers_above(&managers, alone), vec![low, middle, top]);
    }
}
