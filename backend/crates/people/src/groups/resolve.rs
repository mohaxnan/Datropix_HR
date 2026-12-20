//! THE resolver of employee groups (T-0172): every reader of membership (the preview, the members
//! list, the counts, the approvals port) goes through [`resolve`] or [`members_of`]. Membership is
//! never stored: it is computed from today's employee data, so a new joiner or a move enters or
//! leaves a group without any other step. ACTIVE employees only.

use std::collections::HashMap;

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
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

/// Today's facts of every ACTIVE employee (or just `only`), oldest hire first.
pub(crate) async fn people(tx: &mut TenantTx, only: Option<Uuid>) -> Result<Vec<Person>, AppError> {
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
    Ok(rows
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
                }
            },
        )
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
    let people = people(tx, only).await?;
    Ok(definitions
        .iter()
        .map(|(group, definition)| (*group, members_of(definition, &people, today)))
        .collect())
}
