//! The people chart (T-0263 slice 2): ACTIVE employees along the reporting line, opened level by
//! level. A level is one query: the employees of that level with, per person, the number of his
//! own ACTIVE direct reports, so a node opens on demand and a large company is never loaded whole.
//!
//! Reach: the people on the chart are only the employees the reader may read
//! (`people.employee.read` at any scope, [`insights::scope_of`]; no new reach rule). The top level
//! of a reader is the people in his reach whose manager is not (or who have no working manager);
//! the direct-report counts count only people in his reach. A person out of reach (or not ACTIVE,
//! or unknown, or another company's) answers 404.
//!
//! The path ABOVE a person is shown as names only ([`EmployeeRef`]: id, employee code and the
//! Arabic / English name, as a manager is shown on the gap rows), also where it leaves the
//! reader's reach. This is on purpose (q667-8): a manager's name is not private within the company
//! (the gap rows and the directory show it the same way), and without it a narrow reader could
//! not place his people. Nothing else of a person above is returned.
//!
//! "The top of the company" ([`ChartNode::top_of_company`]) is the head of a unit that has no
//! parent unit: he has no manager by design.

use std::collections::HashMap;

use kernel::{AppError, EmployeeRef, PageInfo, PageRequest};
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use crate::common::{decode_cursor, encode_cursor, page_of, query_failed};
use crate::insights::{self, EmployeeScope, name_columns, scope_of, to_ref};
use crate::overview::OverviewName;
use crate::structure::named;
use crate::{Ctx, EMPLOYEE_READ};

/// The path above a person is followed at most this many managers up.
pub const MAX_PATH: i32 = 50;

/// A person on the chart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ChartNode {
    pub employee: EmployeeRef,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub position: Option<OverviewName>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit: Option<OverviewName>,
    /// His ACTIVE direct reports within the reader's reach (`GET .../reports` lists them).
    pub direct_reports: i64,
    /// He heads a unit that has no parent unit: the top of the company, without a manager by design.
    pub top_of_company: bool,
}

/// One level of the chart, by employee code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ChartLevel {
    pub items: Vec<ChartNode>,
    pub page: PageInfo,
    /// True when the reader may read only some employees: the others are left out.
    pub limited: bool,
}

/// One person, to start the chart from him (or to jump to him from a search).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ChartPerson {
    pub node: ChartNode,
    /// His ACTIVE managers from the top down to his direct manager, names only, also those out of
    /// the reader's reach. Stops at a manager who is no longer active; empty at the top.
    pub above: Vec<EmployeeRef>,
    /// True when the reader may read only some employees: the others are left out.
    pub limited: bool,
}

/// Which level to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    /// The reader's top level.
    Top,
    /// The direct reports of this employee.
    Under(Uuid),
    /// Only this employee.
    One(Uuid),
}

/// The reader's top level: the people in his reach whose manager is not in his reach or is no
/// longer active (for a company-wide reader: the people without a working manager). Needs
/// `people.employee.read` at any scope (403 without it).
pub async fn top(ctx: &Ctx<'_>, page: &PageRequest) -> Result<ChartLevel, AppError> {
    level(ctx, Level::Top, page).await
}

/// The ACTIVE direct reports of `employee_id` within the reader's reach. 404 when `employee_id` is
/// not an ACTIVE employee within his reach.
pub async fn reports(
    ctx: &Ctx<'_>,
    employee_id: Uuid,
    page: &PageRequest,
) -> Result<ChartLevel, AppError> {
    level(ctx, Level::Under(employee_id), page).await
}

/// One person with the path above him. 404 when he is not an ACTIVE employee within the reader's
/// reach.
pub async fn person(ctx: &Ctx<'_>, employee_id: Uuid) -> Result<ChartPerson, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let grants = ctx.caller.grants(&mut tx, EMPLOYEE_READ).await?;
    let scope = scope_of(&mut tx, &ctx.caller.principal, &grants).await?;
    let one = PageRequest::new(Some(1), None)?;
    let node = nodes(&mut tx, &scope, Level::One(employee_id), &one)
        .await?
        .into_iter()
        .next()
        .ok_or_else(AppError::not_found)?;
    let chain: Vec<(Uuid, i32)> = sqlx::query_as(
        "WITH RECURSIVE up (id, manager_id, depth) AS ( \
           SELECT e.id, e.manager_id, 0 FROM employees e WHERE e.tenant_id = $1 AND e.id = $2 \
           UNION ALL \
           SELECT m.id, m.manager_id, up.depth + 1 FROM employees m JOIN up ON m.id = up.manager_id \
           WHERE m.tenant_id = $1 AND m.status = 'ACTIVE' AND up.depth < $3) \
         SELECT id, depth FROM up WHERE depth > 0 ORDER BY depth",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(MAX_PATH)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("follow chart path"))?;
    let chain = cut_at_loop(employee_id, chain.into_iter().map(|(id, _)| id));
    let mut refs: HashMap<Uuid, EmployeeRef> = insights::employee_refs(&mut tx, &chain)
        .await?
        .into_iter()
        .map(|person| (person.id, person))
        .collect();
    tx.commit().await?;
    let above = chain
        .iter()
        .rev()
        .filter_map(|id| refs.remove(id))
        .collect();
    Ok(ChartPerson {
        node,
        above,
        limited: !scope.is_all(),
    })
}

/// The managers from the nearest up, cut before the first one met twice (a loop is refused when a
/// manager is assigned, but the path never trusts that).
fn cut_at_loop(start: Uuid, chain: impl IntoIterator<Item = Uuid>) -> Vec<Uuid> {
    let mut seen = std::collections::HashSet::from([start]);
    chain
        .into_iter()
        .take_while(|id| seen.insert(*id))
        .collect()
}

async fn level(ctx: &Ctx<'_>, level: Level, page: &PageRequest) -> Result<ChartLevel, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let grants = ctx.caller.grants(&mut tx, EMPLOYEE_READ).await?;
    let scope = scope_of(&mut tx, &ctx.caller.principal, &grants).await?;
    if let Level::Under(manager) = level {
        let one = PageRequest::new(Some(1), None)?;
        if nodes(&mut tx, &scope, Level::One(manager), &one)
            .await?
            .is_empty()
        {
            return Err(AppError::not_found());
        }
    }
    let items = nodes(&mut tx, &scope, level, page).await?;
    tx.commit().await?;
    let (items, page) = page_of(items, page.limit, |last| {
        encode_cursor(&last.employee.employee_code, last.employee.id)
    })?;
    Ok(ChartLevel {
        items,
        page,
        limited: !scope.is_all(),
    })
}

/// One query: the ACTIVE employees of `level` within `scope`, by employee code (one more than the
/// page, for [`page_of`]), each with his direct reports in scope and the top-of-company mark.
async fn nodes(
    tx: &mut db::TenantTx,
    scope: &EmployeeScope,
    level: Level,
    page: &PageRequest,
) -> Result<Vec<ChartNode>, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let (kind, id) = match level {
        Level::Top => ("TOP", None),
        Level::Under(id) => ("UNDER", Some(id)),
        Level::One(id) => ("ONE", Some(id)),
    };
    let rows = sqlx::query(concat!(
        "SELECT ",
        name_columns!(),
        ", e.org_unit_id, u.name_ar AS org_unit_ar, u.name_en AS org_unit_en, \
           e.position_id, p.title_ar AS position_ar, p.title_en AS position_en, \
           (SELECT count(*) FROM employees r WHERE r.tenant_id = e.tenant_id AND r.manager_id = e.id \
              AND r.status = 'ACTIVE' AND ($2::uuid[] IS NULL OR r.id = ANY($2))) AS direct_reports, \
           EXISTS (SELECT 1 FROM org_units t WHERE t.tenant_id = e.tenant_id \
              AND t.head_employee_id = e.id AND t.parent_id IS NULL) AS top_of_company \
         FROM employees e \
         LEFT JOIN employees m ON m.tenant_id = e.tenant_id AND m.id = e.manager_id \
         LEFT JOIN org_units u ON u.tenant_id = e.tenant_id AND u.id = e.org_unit_id \
         LEFT JOIN positions p ON p.tenant_id = e.tenant_id AND p.id = e.position_id \
         WHERE e.tenant_id = $1 AND e.status = 'ACTIVE' \
           AND ($2::uuid[] IS NULL OR e.id = ANY($2)) \
           AND CASE $3::text \
             WHEN 'TOP' THEN m.status IS DISTINCT FROM 'ACTIVE' \
               OR ($2::uuid[] IS NOT NULL AND m.id <> ALL($2)) \
             WHEN 'UNDER' THEN e.manager_id = $4 \
             WHEN 'ONE' THEN e.id = $4 \
             ELSE false END \
           AND ($5::text IS NULL OR (e.employee_code, e.id) > ($5, $6)) \
         ORDER BY e.employee_code, e.id LIMIT $7"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(scope.ids())
    .bind(kind)
    .bind(id)
    .bind(after.as_ref().map(|(code, _)| code.as_str()))
    .bind(after.as_ref().map(|(_, id)| *id))
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list chart level"))?;
    rows.iter()
        .map(to_node)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read chart node"))
}

fn to_node(row: &sqlx::postgres::PgRow) -> Result<ChartNode, sqlx::Error> {
    Ok(ChartNode {
        employee: to_ref(row)?,
        position: named(row, "position_id", "position_ar", "position_en")?,
        org_unit: named(row, "org_unit_id", "org_unit_ar", "org_unit_en")?,
        direct_reports: row.try_get("direct_reports")?,
        top_of_company: row.try_get("top_of_company")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_stops_before_a_loop() {
        let [me, a, b] = [Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7()];
        assert_eq!(cut_at_loop(me, [a, b]), vec![a, b]);
        assert_eq!(cut_at_loop(me, [a, b, a, b]), vec![a, b]);
        assert_eq!(cut_at_loop(me, [a, me, a]), vec![a]);
        assert!(cut_at_loop(me, []).is_empty());
    }
}
