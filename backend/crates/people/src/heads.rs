//! The head of an org unit (T-0171) or of a work location (T-0236): set / clear, the units without
//! one, and who answers an approval step of a head kind (department head, main department head,
//! branch manager, and the managers of an area, a business unit or an employee group).
//!
//! A head CAN APPROVE when he is an ACTIVE employee with an active user in this company. Leaving
//! (`employees::deactivate`) makes him INACTIVE at once, also when the end date is still ahead, so
//! a person on notice no longer counts. Nothing is removed from the unit then: it is listed by
//! [`without_head`] until HR names another.
//!
//! [`approver_for`]: per kind (`CANDIDATES`), the first head who can approve and is neither
//! the requester nor the subject. The walk up the tree remembers the units it has seen, so a loop in
//! `parent_id` (two edits at the same moment) ends it instead of running forever.

use std::collections::{HashMap, HashSet};

use approvals::HeadOf;
use audit::{Action, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef};
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::common::{Check, query_failed, today, write_failed};
use crate::org_units::{self, OrgUnit};
use crate::{Ctx, EMPLOYEE_WRITE};

pub const ORG_UNIT_SET_HEAD: Action = Action::new("people.org_unit.set_head");

/// Why a unit's own head cannot approve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrgUnitHeadIssue {
    /// No head is set.
    NoHead,
    /// He is not an active employee (a recorded leaving date counts at once).
    Inactive,
    /// He has no active user in this company.
    NoUser,
}

/// The head of an org unit, or the manager of a work location (same shape, T-0236).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OrgUnitHead {
    pub employee: EmployeeRef,
    pub since: CivilDate,
    /// Why he cannot approve now; null = he can.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub issue: Option<OrgUnitHeadIssue>,
}

/// Set (or with a null `employee_id`, clear) the head of an org unit.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct OrgUnitHeadInput {
    /// An ACTIVE employee of this company; null clears the head.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    #[serde(deserialize_with = "present_or_null")]
    pub employee_id: Option<Uuid>,
    /// Head since this day (not in the future, not before his hire date). Omitted = today, or the
    /// recorded day when he is already the head.
    #[serde(default)]
    pub since: Option<CivilDate>,
}

/// The key must be there: an empty body never clears a head by accident.
pub(crate) fn present_or_null<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Uuid>, D::Error> {
    Option::deserialize(deserializer)
}

/// An org unit whose own head cannot approve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OrgUnitWithoutHead {
    pub org_unit_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<String>,
    pub name_ar: String,
    pub name_en: String,
    pub issue: OrgUnitHeadIssue,
    /// Employees directly in this unit (ACTIVE only).
    pub active_employee_count: i64,
    /// The nearest unit above whose head can approve: a DEPARTMENT_HEAD step goes to him. Null =
    /// nobody up the tree, the step's "no approver" rule applies.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub covered_by_org_unit_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OrgUnitWithoutHeadList {
    pub items: Vec<OrgUnitWithoutHead>,
}

/// Needs `people.employee.write` for the whole company, also to name oneself: a head is an approver,
/// so a grant for a team, a unit or a legal entity is refused (T-0183). 404 unknown unit; 400 `employee_id` NOT_FOUND (also another
/// company's employee) / INACTIVE, `since` IN_THE_FUTURE / BEFORE_HIRE_DATE / NOT_ALLOWED (a date
/// without a head). Audited when something changes.
pub async fn set(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &OrgUnitHeadInput,
) -> Result<OrgUnit, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    // Two edits at once: the second waits, so its audit row starts from the first one's result.
    let locked: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM org_units WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(query_failed("lock org unit"))?;
    if locked.is_none() {
        return Err(AppError::not_found());
    }
    let before = org_units::find(&mut tx, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let since = checked_since(
        &mut tx,
        before.head.as_ref(),
        input.employee_id,
        input.since,
    )
    .await?;
    sqlx::query(
        "UPDATE org_units SET head_employee_id = $3, head_since = $4 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.employee_id)
    .bind(since)
    .execute(&mut *tx)
    .await
    .map_err(write_failed(
        "store org unit head",
        &[("head_employee", "employee_id")],
    ))?;
    let after = org_units::find(&mut tx, id)
        .await?
        .ok_or_else(AppError::internal)?;
    org_units::record_change(&mut tx, ctx, meta, ORG_UNIT_SET_HEAD, &before, &after).await?;
    tx.commit().await?;
    Ok(after)
}

/// The date to store for a new head `employee_id` (`None` = the head is cleared), or the field
/// errors. `recorded` = the head stored now (an org unit or a work location).
pub(crate) async fn checked_since(
    tx: &mut TenantTx,
    recorded: Option<&OrgUnitHead>,
    employee_id: Option<Uuid>,
    since: Option<CivilDate>,
) -> Result<Option<NaiveDate>, AppError> {
    let mut check = Check::default();
    let Some(employee_id) = employee_id else {
        if since.is_some() {
            check.fail("since", "NOT_ALLOWED");
        }
        check.finish()?;
        return Ok(None);
    };
    let employee = crate::directory::employee_facts(tx, employee_id).await?;
    let today = today(tx).await?;
    let recorded = recorded
        .filter(|head| head.employee.id == employee_id)
        .map(|head| head.since);
    let since = since.or(recorded).map_or(today, |since| since.as_naive());
    match employee {
        None => check.fail("employee_id", "NOT_FOUND"),
        Some(employee) if !employee.active => check.fail("employee_id", "INACTIVE"),
        Some(employee) => {
            if since > today {
                check.fail("since", "IN_THE_FUTURE");
            } else if since < employee.hire_date {
                check.fail("since", "BEFORE_HIRE_DATE");
            }
        }
    }
    check.finish()?;
    Ok(Some(since))
}

/// The units whose own head cannot approve, by English name. Needs `people.employee.read`.
pub async fn without_head(ctx: &Ctx<'_>) -> Result<OrgUnitWithoutHeadList, AppError> {
    Ok(OrgUnitWithoutHeadList {
        items: uncovered(org_units::list(ctx).await?.items),
    })
}

fn uncovered(units: Vec<OrgUnit>) -> Vec<OrgUnitWithoutHead> {
    let tree: HashMap<Uuid, (Option<Uuid>, bool)> = units
        .iter()
        .map(|unit| (unit.id, (unit.parent_id, issue_of(unit).is_none())))
        .collect();
    units
        .into_iter()
        .filter_map(|unit| {
            let issue = issue_of(&unit)?;
            Some(OrgUnitWithoutHead {
                covered_by_org_unit_id: covering_unit(&tree, unit.id),
                org_unit_id: unit.id,
                code: unit.code,
                name_ar: unit.name_ar,
                name_en: unit.name_en,
                issue,
                active_employee_count: unit.active_employee_count,
            })
        })
        .collect()
}

fn issue_of(unit: &OrgUnit) -> Option<OrgUnitHeadIssue> {
    match &unit.head {
        Some(head) => head.issue,
        None => Some(OrgUnitHeadIssue::NoHead),
    }
}

/// The nearest unit above `unit` whose head can approve. `tree` = unit → (parent, head can approve).
fn covering_unit(tree: &HashMap<Uuid, (Option<Uuid>, bool)>, unit: Uuid) -> Option<Uuid> {
    let mut seen = HashSet::from([unit]);
    let mut at = tree.get(&unit)?.0;
    while let Some(current) = at {
        if !seen.insert(current) {
            return None;
        }
        let (parent, can_approve) = tree.get(&current)?;
        if *can_approve {
            return Some(current);
        }
        at = *parent;
    }
    None
}

/// (unit, head employee, since, ACTIVE, own membership).
type HeadRow = (Uuid, Uuid, NaiveDate, bool, Option<Uuid>);

/// A table whose rows may have a head (`head_employee_id`, `head_since`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Headed {
    OrgUnit = 0,
    /// T-0236 (migration 0067).
    WorkLocation = 1,
}

/// The heads of the rows $2 of a table (tenant $1), indexed by `Headed as usize`. Static text only
/// (isolation rule I-SQL-10).
const HEADS_OF: [&str; 2] = [
    "SELECT u.id, e.id, u.head_since, e.status = 'ACTIVE', e.membership_id \
     FROM org_units u JOIN employees e ON e.tenant_id = u.tenant_id AND e.id = u.head_employee_id \
     WHERE u.tenant_id = $1 AND u.id = ANY($2)",
    "SELECT l.id, e.id, l.head_since, e.status = 'ACTIVE', e.membership_id \
     FROM work_locations l JOIN employees e ON e.tenant_id = l.tenant_id AND e.id = l.head_employee_id \
     WHERE l.tenant_id = $1 AND l.id = ANY($2)",
];

/// Fills `head` of these units (read without it).
pub(crate) async fn attach(tx: &mut TenantTx, units: &mut [OrgUnit]) -> Result<(), AppError> {
    let ids: Vec<Uuid> = units.iter().map(|unit| unit.id).collect();
    let mut heads = read_heads(tx, Headed::OrgUnit, &ids).await?;
    for unit in units {
        unit.head = heads.remove(&unit.id);
    }
    Ok(())
}

/// The heads of these rows of `table`, with why each cannot approve; a row without a head is left out.
pub(crate) async fn read_heads(
    tx: &mut TenantTx,
    table: Headed,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, OrgUnitHead>, AppError> {
    let rows: Vec<HeadRow> = sqlx::query_as(HEADS_OF[table as usize])
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read heads"))?;
    if rows.is_empty() {
        return Ok(HashMap::new());
    }
    let memberships: Vec<Uuid> = rows.iter().filter_map(|row| row.4).collect();
    let users = approvals::org::active_members(tx, &memberships).await?;
    let employee_ids: Vec<Uuid> = rows.iter().map(|row| row.1).collect();
    let names: HashMap<Uuid, EmployeeRef> = crate::insights::employee_refs(tx, &employee_ids)
        .await?
        .into_iter()
        .map(|employee| (employee.id, employee))
        .collect();
    let mut heads: HashMap<Uuid, OrgUnitHead> = HashMap::new();
    for (unit, employee, since, active, membership) in rows {
        let issue = if !active {
            Some(OrgUnitHeadIssue::Inactive)
        } else if membership.is_some_and(|membership| users.contains(&membership)) {
            None
        } else {
            Some(OrgUnitHeadIssue::NoUser)
        };
        let employee = names
            .get(&employee)
            .cloned()
            .ok_or_else(AppError::internal)?;
        heads.insert(
            unit,
            OrgUnitHead {
                employee,
                since: CivilDate::from_naive(since),
                issue,
            },
        );
    }
    Ok(heads)
}

/// The org unit of the employee and every unit above it (`depth` 1 = his own, `parent_id` NULL =
/// the top). The walk remembers the units it has seen, so a loop in `parent_id` ends it.
macro_rules! units_up {
    () => {
        "WITH RECURSIVE up AS ( \
           SELECT o.id, o.parent_id, o.head_employee_id, 1 AS depth, ARRAY[o.id] AS seen \
           FROM employees s JOIN org_units o ON o.tenant_id = s.tenant_id AND o.id = s.org_unit_id \
           WHERE s.tenant_id = $1 AND s.id = $2 \
           UNION ALL \
           SELECT o.id, o.parent_id, o.head_employee_id, up.depth + 1, up.seen || o.id \
           FROM up JOIN org_units o ON o.tenant_id = $1 AND o.id = up.parent_id \
           WHERE o.id <> ALL(up.seen)) "
    };
}

/// A head `e` who may answer: ACTIVE, with a membership that is not excluded ($3).
macro_rules! can_answer {
    () => {
        "e.status = 'ACTIVE' AND e.membership_id IS NOT NULL AND e.membership_id <> ALL($3)"
    };
}

/// The heads who may answer a step of each kind for employee $2 (tenant $1), nearest first. THE
/// lookup per kind (T-0236): a new kind of [`HeadOf`] = one row here (a unit test checks every
/// kind has exactly one). Static text only (isolation rule I-SQL-10).
const CANDIDATES: [(HeadOf, &str); 6] = [
    // His unit, else the nearest unit above.
    (
        HeadOf::Department,
        concat!(
            units_up!(),
            "SELECT e.membership_id FROM up \
             JOIN employees e ON e.tenant_id = $1 AND e.id = up.head_employee_id WHERE ",
            can_answer!(),
            " ORDER BY up.depth"
        ),
    ),
    // Only the top unit of his tree (none when the walk meets a loop before the top).
    (
        HeadOf::MainDepartment,
        concat!(
            units_up!(),
            "SELECT e.membership_id FROM up \
             JOIN employees e ON e.tenant_id = $1 AND e.id = up.head_employee_id \
             WHERE up.parent_id IS NULL AND ",
            can_answer!()
        ),
    ),
    // Only the head of his work location (also an archived one: he still works there).
    (
        HeadOf::Branch,
        concat!(
            "SELECT e.membership_id FROM employees s \
             JOIN work_locations l ON l.tenant_id = s.tenant_id AND l.id = s.work_location_id \
             JOIN employees e ON e.tenant_id = l.tenant_id AND e.id = l.head_employee_id \
             WHERE s.tenant_id = $1 AND s.id = $2 AND ",
            can_answer!()
        ),
    ),
    // Only the manager of the area of his work location (also a switched-off one: it is still his).
    (
        HeadOf::Area,
        concat!(
            "SELECT e.membership_id FROM employees s \
             JOIN work_locations l ON l.tenant_id = s.tenant_id AND l.id = s.work_location_id \
             JOIN areas a ON a.tenant_id = l.tenant_id AND a.id = l.area_id \
             JOIN employees e ON e.tenant_id = a.tenant_id AND e.id = a.manager_employee_id \
             WHERE s.tenant_id = $1 AND s.id = $2 AND ",
            can_answer!()
        ),
    ),
    // Only the manager of his business unit.
    (
        HeadOf::BusinessUnit,
        concat!(
            "SELECT e.membership_id FROM employees s \
             JOIN business_units b ON b.tenant_id = s.tenant_id AND b.id = s.business_unit_id \
             JOIN employees e ON e.tenant_id = b.tenant_id AND e.id = b.manager_employee_id \
             WHERE s.tenant_id = $1 AND s.id = $2 AND ",
            can_answer!()
        ),
    ),
    // The main managers of the groups $4 he is a member of today ([`groups_of`]: membership is never
    // stored), oldest group first.
    (
        HeadOf::Group,
        concat!(
            "SELECT e.membership_id FROM employee_groups g \
             JOIN employees e ON e.tenant_id = g.tenant_id AND e.id = g.manager_employee_id \
             WHERE g.tenant_id = $1 AND g.id = ANY($4) AND $2::uuid IS NOT NULL AND ",
            can_answer!(),
            " ORDER BY g.created_at, g.id"
        ),
    ),
];

/// The employee groups with a main manager that this employee is a member of today.
async fn groups_of(tx: &mut TenantTx, employee_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    let managed: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM employee_groups WHERE tenant_id = $1 AND manager_employee_id IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list managed groups"))?;
    let today = today(tx).await?;
    let members = crate::groups::resolve::resolve(tx, &managed, Some(employee_id), today).await?;
    Ok(members
        .into_iter()
        .filter(|(_, members)| !members.is_empty())
        .map(|(group, _)| group)
        .collect())
}

/// The membership that answers a head step of kind `of` for this employee: the first candidate
/// ([`CANDIDATES`]) with an active user. `None`: not an employee, no unit / location / area / group,
/// or no such head. `excluded` (requester, subject) never answers.
pub(crate) async fn approver_for(
    tx: &mut TenantTx,
    of: HeadOf,
    employee_id: Uuid,
    excluded: &[Uuid],
) -> Result<Option<Uuid>, AppError> {
    let at = CANDIDATES
        .iter()
        .position(|(kind, _)| *kind == of)
        .ok_or_else(AppError::internal)?;
    let mut query = sqlx::query_scalar(CANDIDATES[at].1)
        .bind(*tx.tenant().tenant_id.as_uuid())
        .bind(employee_id)
        .bind(excluded);
    if of == HeadOf::Group {
        query = query.bind(groups_of(tx, employee_id).await?);
    }
    let heads: Vec<Uuid> = query
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("find head"))?;
    if heads.is_empty() {
        return Ok(None);
    }
    let users = approvals::org::active_members(tx, &heads).await?;
    Ok(heads.into_iter().find(|head| users.contains(head)))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_nearest_unit_above_covers_and_a_loop_ends() {
        let [root, middle, leaf, a, b] = [(); 5].map(|()| Uuid::now_v7());
        let tree = HashMap::from([
            (root, (None, true)),
            (middle, (Some(root), false)),
            (leaf, (Some(middle), false)),
            // a and b are each other's parent.
            (a, (Some(b), false)),
            (b, (Some(a), false)),
        ]);
        assert_eq!(covering_unit(&tree, leaf), Some(root));
        assert_eq!(covering_unit(&tree, middle), Some(root));
        assert_eq!(covering_unit(&tree, root), None);
        assert_eq!(covering_unit(&tree, a), None);
    }

    #[test]
    fn every_head_kind_has_exactly_one_lookup() {
        for of in HeadOf::ALL {
            let rows = CANDIDATES.iter().filter(|(kind, _)| *kind == of).count();
            assert_eq!(rows, 1, "{of:?}");
        }
        assert_eq!(CANDIDATES.len(), HeadOf::ALL.len());
        assert!(HEADS_OF[Headed::OrgUnit as usize].contains("FROM org_units"));
        assert!(HEADS_OF[Headed::WorkLocation as usize].contains("FROM work_locations"));
    }

    #[test]
    fn an_empty_body_does_not_clear_the_head() {
        assert!(serde_json::from_value::<OrgUnitHeadInput>(json!({})).is_err());
        let clear: OrgUnitHeadInput =
            serde_json::from_value(json!({ "employee_id": null })).unwrap();
        assert_eq!(clear.employee_id, None);
        assert!(clear.since.is_none());
    }

    #[test]
    fn issue_codes_match_the_contract() {
        for (issue, code) in [
            (OrgUnitHeadIssue::NoHead, "NO_HEAD"),
            (OrgUnitHeadIssue::Inactive, "INACTIVE"),
            (OrgUnitHeadIssue::NoUser, "NO_USER"),
        ] {
            assert_eq!(serde_json::to_value(issue).unwrap(), json!(code));
        }
    }
}
