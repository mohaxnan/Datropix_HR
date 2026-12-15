//! The head of an org unit (T-0171): set / clear, the units without one, and who answers an approval
//! step «department head».
//!
//! A head CAN APPROVE when he is an ACTIVE employee with an active user in this company. Leaving
//! (`employees::deactivate`) makes him INACTIVE at once, also when the end date is still ahead, so
//! a person on notice no longer counts. Nothing is removed from the unit then: it is listed by
//! [`without_head`] until HR names another.
//!
//! [`approver_for`]: the employee's own unit, then each unit above it, the first head who can
//! approve and is neither the requester nor the subject. The walk remembers the units it has seen,
//! so a loop in `parent_id` (two edits at the same moment) ends it instead of running forever.

use std::collections::{HashMap, HashSet};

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

/// The head of an org unit.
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
fn present_or_null<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Uuid>, D::Error> {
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
    let since = checked_since(&mut tx, &before, input).await?;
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

/// The date to store for `input` (`None` = the head is cleared), or the field errors.
async fn checked_since(
    tx: &mut TenantTx,
    before: &OrgUnit,
    input: &OrgUnitHeadInput,
) -> Result<Option<NaiveDate>, AppError> {
    let mut check = Check::default();
    let Some(employee_id) = input.employee_id else {
        if input.since.is_some() {
            check.fail("since", "NOT_ALLOWED");
        }
        check.finish()?;
        return Ok(None);
    };
    let employee = crate::directory::employee_facts(tx, employee_id).await?;
    let today = today(tx).await?;
    let recorded = before
        .head
        .as_ref()
        .filter(|head| head.employee.id == employee_id)
        .map(|head| head.since);
    let since = input
        .since
        .or(recorded)
        .map_or(today, |since| since.as_naive());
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

/// Fills `head` of these units (read without it).
pub(crate) async fn attach(tx: &mut TenantTx, units: &mut [OrgUnit]) -> Result<(), AppError> {
    let ids: Vec<Uuid> = units.iter().map(|unit| unit.id).collect();
    let rows: Vec<HeadRow> = sqlx::query_as(
        "SELECT u.id, e.id, u.head_since, e.status = 'ACTIVE', e.membership_id \
         FROM org_units u JOIN employees e ON e.tenant_id = u.tenant_id AND e.id = u.head_employee_id \
         WHERE u.tenant_id = $1 AND u.id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read org unit heads"))?;
    if rows.is_empty() {
        return Ok(());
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
    for unit in units {
        unit.head = heads.remove(&unit.id);
    }
    Ok(())
}

/// The membership that answers a DEPARTMENT_HEAD step for this employee (see the module docs).
/// `None`: not an employee, no unit, or no such head up the tree. `excluded` never answers.
pub(crate) async fn approver_for(
    tx: &mut TenantTx,
    employee_id: Uuid,
    excluded: &[Uuid],
) -> Result<Option<Uuid>, AppError> {
    let heads: Vec<Uuid> = sqlx::query_scalar(
        "WITH RECURSIVE up AS ( \
           SELECT o.id, o.parent_id, o.head_employee_id, 1 AS depth, ARRAY[o.id] AS seen \
           FROM employees s JOIN org_units o ON o.tenant_id = s.tenant_id AND o.id = s.org_unit_id \
           WHERE s.tenant_id = $1 AND s.id = $2 \
           UNION ALL \
           SELECT o.id, o.parent_id, o.head_employee_id, up.depth + 1, up.seen || o.id \
           FROM up JOIN org_units o ON o.tenant_id = $1 AND o.id = up.parent_id \
           WHERE o.id <> ALL(up.seen)) \
         SELECT e.membership_id FROM up \
         JOIN employees e ON e.tenant_id = $1 AND e.id = up.head_employee_id \
         WHERE e.status = 'ACTIVE' AND e.membership_id IS NOT NULL AND e.membership_id <> ALL($3) \
         ORDER BY up.depth",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(excluded)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find department head"))?;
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
