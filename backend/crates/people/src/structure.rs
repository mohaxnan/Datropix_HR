//! The structure overview (T-0263 slice 1): how many employees, units, work locations and positions
//! the company has, and the gaps in its structure: ACTIVE employees without a working manager,
//! without a unit or without a work location, and units whose own head cannot approve. Each gap
//! opens its list, and HR fills it in place ([`assign`]) for one row or for chosen rows.
//!
//! Reach: the employee numbers and lists hold only the employees the reader may read
//! (`people.employee.read` at any scope, [`insights::scope_of`]; no new reach rule). The numbers of
//! units, work locations and positions and the units without a head are company-wide facts, so
//! only a company-wide reader gets them (null otherwise), as the unit list itself (T-0183).
//!
//! An assignment is the same dated, audited change as on the employee file
//! ([`employment_changes::create`]): company-wide `people.employee.write`, not on the caller's own
//! record, a date and a reason. Each row is its own change; a refused row does not stop the others.
//! The head of a unit is set where it always is (`PUT /v1/people/org-units/{id}/head`).

use std::collections::{HashMap, HashSet};

use audit::RequestMeta;
use kernel::{AppError, CivilDate, EmployeeRef, ErrorCode, PageInfo, PageRequest};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{decode_cursor, encode_cursor, field_error, page_of, query_failed, today};
use crate::employment_changes::{
    self, EmploymentChangeInput, EmploymentChangeStatus, EmploymentField, EmploymentFieldRequest,
};
use crate::insights::{self, name_columns, scope_of, to_ref};
use crate::overview::OverviewName;
use crate::service_dates::ServiceDates;
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

/// The most employees one assignment names.
pub const MAX_ASSIGN_ROWS: usize = 100;

/// The structure in numbers. The employee numbers count ACTIVE employees within the reader's reach.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct StructureOverview {
    /// ACTIVE employees.
    pub employees: i64,
    /// Without a manager, or whose manager is no longer active (as the file's own gap list).
    pub without_manager: i64,
    /// Of `without_manager`, the top of the company: heads of a unit that has no parent unit, who
    /// have no manager by design (q667-4). The gap is complete when both numbers are equal.
    /// Optional in the contract only so that older screens and mocks stay valid; always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub without_manager_top: i64,
    pub without_org_unit: i64,
    /// Without a work location; 0 while the company has no active work location.
    pub without_work_location: i64,
    /// Every unit; null unless the reader reads employees company-wide.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_units: Option<i64>,
    /// Units whose own head cannot approve (`GET /v1/people/org-units/without-head`); null unless
    /// the reader reads employees company-wide.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_units_without_head: Option<i64>,
    /// ACTIVE work locations; null unless the reader reads employees company-wide.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_locations: Option<i64>,
    /// Every position; null unless the reader reads employees company-wide.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub positions: Option<i64>,
    /// True when the reader may read only some employees: the others are left out.
    pub limited: bool,
}

/// One gap of employees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StructureGap {
    /// No manager, or a manager who is no longer active.
    WithoutManager,
    WithoutOrgUnit,
    /// Empty while the company has no active work location.
    WithoutWorkLocation,
}

impl StructureGap {
    const fn db_value(self) -> &'static str {
        match self {
            StructureGap::WithoutManager => "WITHOUT_MANAGER",
            StructureGap::WithoutOrgUnit => "WITHOUT_ORG_UNIT",
            StructureGap::WithoutWorkLocation => "WITHOUT_WORK_LOCATION",
        }
    }
}

/// An ACTIVE employee of a gap and where he is placed today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct StructureGapRow {
    pub employee: EmployeeRef,
    pub hire_date: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit: Option<OverviewName>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub position: Option<OverviewName>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_location: Option<OverviewName>,
    /// The recorded manager; in the WITHOUT_MANAGER gap he is one who is no longer active.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub manager: Option<EmployeeRef>,
    /// He heads a unit that has no parent unit: the top of the company, without a manager by
    /// design (q667-4). Optional in the contract only so that older screens and mocks stay valid;
    /// always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub top_of_company: bool,
}

/// A page of one gap, by employee code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct StructureGapPage {
    pub items: Vec<StructureGapRow>,
    pub page: PageInfo,
    /// True when the reader may read only some employees: the others are left out.
    pub limited: bool,
}

/// The same new value for chosen employees, from a date, with a reason.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct StructureAssignInput {
    pub field: EmploymentField,
    /// The id of the unit, position, manager (employee), work location, business unit or grade.
    pub value: Uuid,
    /// From each employee's hire date to 366 days ahead. Up to today = done at once.
    pub effective_date: CivilDate,
    /// 3–500 characters; shown in each employee's history.
    pub reason: String,
    /// 1–100 different employees.
    pub employee_ids: Vec<Uuid>,
}

/// What became of one employee of an assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StructureAssignOutcome {
    /// The change was entered (`change_status` says whether it is applied or waits for its date).
    Done,
    /// The change was refused; `error_code` (and `error_field`) say why, as the file would.
    Refused,
}

/// One employee of an assignment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct StructureAssignRow {
    pub employee_id: Uuid,
    pub outcome: StructureAssignOutcome,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub change_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub change_status: Option<EmploymentChangeStatus>,
    /// E.g. NOT_FOUND, INACTIVE, OWN_RECORD, NO_CHANGE, BEFORE_HIRE_DATE, MANAGER_CYCLE,
    /// MANAGER_INACTIVE, WORK_LOCATION_ARCHIVED.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub error_code: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub error_field: Option<String>,
}

/// Every employee of an assignment, in the order asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct StructureAssignResult {
    pub items: Vec<StructureAssignRow>,
    pub done: i64,
    pub refused: i64,
}

/// The structure in numbers. Needs `people.employee.read` at any scope (403 without it).
pub async fn overview(ctx: &Ctx<'_>) -> Result<StructureOverview, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let grants = ctx.caller.grants(&mut tx, EMPLOYEE_READ).await?;
    let scope = scope_of(&mut tx, &ctx.caller.principal, &grants).await?;
    let row = sqlx::query(
        "SELECT count(*) AS employees, \
           count(*) FILTER (WHERE m.status IS DISTINCT FROM 'ACTIVE') AS without_manager, \
           count(*) FILTER (WHERE m.status IS DISTINCT FROM 'ACTIVE' AND EXISTS ( \
             SELECT 1 FROM org_units t WHERE t.tenant_id = e.tenant_id \
               AND t.head_employee_id = e.id AND t.parent_id IS NULL)) AS without_manager_top, \
           count(*) FILTER (WHERE e.org_unit_id IS NULL) AS without_org_unit, \
           count(*) FILTER (WHERE e.work_location_id IS NULL AND EXISTS ( \
             SELECT 1 FROM work_locations w WHERE w.tenant_id = e.tenant_id AND w.status = 'ACTIVE')) \
             AS without_work_location \
         FROM employees e \
         LEFT JOIN employees m ON m.tenant_id = e.tenant_id AND m.id = e.manager_id \
         WHERE e.tenant_id = $1 AND e.status = 'ACTIVE' \
           AND ($2::uuid[] IS NULL OR e.id = ANY($2))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(scope.ids())
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("count structure employees"))?;
    let count = |column: &str| -> Result<i64, AppError> {
        row.try_get(column)
            .map_err(query_failed("read structure count"))
    };
    let mut overview = StructureOverview {
        employees: count("employees")?,
        without_manager: count("without_manager")?,
        without_manager_top: count("without_manager_top")?,
        without_org_unit: count("without_org_unit")?,
        without_work_location: count("without_work_location")?,
        org_units: None,
        org_units_without_head: None,
        work_locations: None,
        positions: None,
        limited: !scope.is_all(),
    };
    if scope.is_all() {
        let (units, locations, positions): (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM org_units WHERE tenant_id = $1), \
               (SELECT count(*) FROM work_locations WHERE tenant_id = $1 AND status = 'ACTIVE'), \
               (SELECT count(*) FROM positions WHERE tenant_id = $1)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("count structure records"))?;
        overview.org_units = Some(units);
        overview.work_locations = Some(locations);
        overview.positions = Some(positions);
    }
    tx.commit().await?;
    if scope.is_all() {
        // The same rule as the list of units without a head (NO_HEAD, INACTIVE, NO_USER).
        let without = crate::heads::without_head(ctx).await?.items.len();
        overview.org_units_without_head = Some(i64::try_from(without).unwrap_or(i64::MAX));
    }
    Ok(overview)
}

/// The ACTIVE employees of one gap within the reader's reach, by employee code. Needs
/// `people.employee.read` at any scope (403 without it).
pub async fn gap(
    ctx: &Ctx<'_>,
    gap: StructureGap,
    page: &PageRequest,
) -> Result<StructureGapPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let grants = ctx.caller.grants(&mut tx, EMPLOYEE_READ).await?;
    let scope = scope_of(&mut tx, &ctx.caller.principal, &grants).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        name_columns!(),
        ", e.hire_date, e.manager_id, \
           e.org_unit_id, u.name_ar AS org_unit_ar, u.name_en AS org_unit_en, \
           e.position_id, p.title_ar AS position_ar, p.title_en AS position_en, \
           e.work_location_id, w.name_ar AS work_location_ar, w.name_en AS work_location_en, \
           EXISTS (SELECT 1 FROM org_units t WHERE t.tenant_id = e.tenant_id \
             AND t.head_employee_id = e.id AND t.parent_id IS NULL) AS top_of_company \
         FROM employees e \
         LEFT JOIN employees m ON m.tenant_id = e.tenant_id AND m.id = e.manager_id \
         LEFT JOIN org_units u ON u.tenant_id = e.tenant_id AND u.id = e.org_unit_id \
         LEFT JOIN positions p ON p.tenant_id = e.tenant_id AND p.id = e.position_id \
         LEFT JOIN work_locations w ON w.tenant_id = e.tenant_id AND w.id = e.work_location_id \
         WHERE e.tenant_id = $1 AND e.status = 'ACTIVE' \
           AND ($2::uuid[] IS NULL OR e.id = ANY($2)) \
           AND CASE $3::text \
             WHEN 'WITHOUT_MANAGER' THEN m.status IS DISTINCT FROM 'ACTIVE' \
             WHEN 'WITHOUT_ORG_UNIT' THEN e.org_unit_id IS NULL \
             WHEN 'WITHOUT_WORK_LOCATION' THEN e.work_location_id IS NULL AND EXISTS ( \
               SELECT 1 FROM work_locations a WHERE a.tenant_id = e.tenant_id AND a.status = 'ACTIVE') \
             ELSE false END \
           AND ($4::text IS NULL OR (e.employee_code, e.id) > ($4, $5)) \
         ORDER BY e.employee_code, e.id LIMIT $6"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(scope.ids())
    .bind(gap.db_value())
    .bind(after.as_ref().map(|(code, _)| code.as_str()))
    .bind(after.as_ref().map(|(_, id)| *id))
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list structure gap"))?;
    let manager_ids: Vec<Uuid> = rows
        .iter()
        .map(|row| row.try_get::<Option<Uuid>, _>("manager_id"))
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read structure gap manager"))?
        .into_iter()
        .flatten()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let managers: HashMap<Uuid, EmployeeRef> = insights::employee_refs(&mut tx, &manager_ids)
        .await?
        .into_iter()
        .map(|manager| (manager.id, manager))
        .collect();
    tx.commit().await?;
    let items = rows
        .iter()
        .map(|row| to_gap_row(row, &managers))
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read structure gap row"))?;
    let (items, page) = page_of(items, page.limit, |last| {
        encode_cursor(&last.employee.employee_code, last.employee.id)
    })?;
    Ok(StructureGapPage {
        items,
        page,
        limited: !scope.is_all(),
    })
}

fn to_gap_row(
    row: &sqlx::postgres::PgRow,
    managers: &HashMap<Uuid, EmployeeRef>,
) -> Result<StructureGapRow, sqlx::Error> {
    let manager_id: Option<Uuid> = row.try_get("manager_id")?;
    Ok(StructureGapRow {
        employee: to_ref(row)?,
        hire_date: CivilDate::from_naive(row.try_get("hire_date")?),
        org_unit: named(row, "org_unit_id", "org_unit_ar", "org_unit_en")?,
        position: named(row, "position_id", "position_ar", "position_en")?,
        work_location: named(
            row,
            "work_location_id",
            "work_location_ar",
            "work_location_en",
        )?,
        manager: manager_id.and_then(|id| managers.get(&id).cloned()),
        top_of_company: row.try_get("top_of_company")?,
    })
}

pub(crate) fn named(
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

/// Gives each of `employee_ids` the same new value from a date, each as its own dated change
/// ([`employment_changes::create`]: checked, applied or scheduled, audited). Needs
/// `people.employee.write` for the whole company (403 before anything). 400 `employee_ids`
/// REQUIRED / TOO_MANY / DUPLICATE, `reason`, `effective_date` TOO_FAR_AHEAD and `value`
/// INVALID_REFERENCE for the whole request; anything else is answered per employee. `follows`
/// hears of moves to a work location in another time zone (as [`employment_changes::create`]).
pub async fn assign(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &StructureAssignInput,
    follows: &dyn ServiceDates,
) -> Result<StructureAssignResult, AppError> {
    let change = EmploymentChangeInput {
        effective_date: input.effective_date,
        reason: input.reason.clone(),
        changes: vec![EmploymentFieldRequest {
            field: input.field,
            value: Some(input.value),
        }],
    };
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let mut problems = Vec::new();
    if input.employee_ids.is_empty() {
        problems.push(field_error("employee_ids", "REQUIRED"));
    } else if input.employee_ids.len() > MAX_ASSIGN_ROWS {
        problems.push(field_error("employee_ids", "TOO_MANY"));
    } else if input.employee_ids.iter().collect::<HashSet<_>>().len() != input.employee_ids.len() {
        problems.push(field_error("employee_ids", "DUPLICATE"));
    }
    let today = today(&mut tx).await?;
    for checked in [
        employment_changes::validate(&change, today).map(|_| ()),
        employment_changes::check_references(&mut tx, &change.changes).await,
    ] {
        match checked {
            Ok(()) => {}
            Err(error) if error.code == ErrorCode::ValidationFailed => {
                problems.extend(error.details);
            }
            Err(error) => return Err(error),
        }
    }
    tx.commit().await?;
    if !problems.is_empty() {
        return Err(AppError::validation(
            problems.into_iter().map(own_field).collect(),
        ));
    }

    let mut items = Vec::with_capacity(input.employee_ids.len());
    for employee_id in &input.employee_ids {
        let row = match employment_changes::create(ctx, meta, *employee_id, &change, follows).await
        {
            Ok(done) => StructureAssignRow {
                employee_id: *employee_id,
                outcome: StructureAssignOutcome::Done,
                change_id: Some(done.id),
                change_status: Some(done.status),
                error_code: None,
                error_field: None,
            },
            Err(error) if per_row(error.code) => {
                let detail = error.details.into_iter().next().map(own_field);
                StructureAssignRow {
                    employee_id: *employee_id,
                    outcome: StructureAssignOutcome::Refused,
                    change_id: None,
                    change_status: None,
                    error_code: Some(
                        detail
                            .as_ref()
                            .map_or_else(|| code_text(error.code), |d| d.code.clone()),
                    ),
                    error_field: detail.map(|d| d.field),
                }
            }
            Err(error) => return Err(error),
        };
        items.push(row);
    }
    let done = items
        .iter()
        .filter(|row| row.outcome == StructureAssignOutcome::Done)
        .count();
    let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    Ok(StructureAssignResult {
        done: count(done),
        refused: count(items.len().saturating_sub(done)),
        items,
    })
}

/// A refusal about one employee; anything else (403, a server fault) ends the whole request.
const fn per_row(code: ErrorCode) -> bool {
    matches!(
        code,
        ErrorCode::ValidationFailed | ErrorCode::NotFound | ErrorCode::Conflict
    )
}

fn code_text(code: ErrorCode) -> String {
    match code {
        ErrorCode::NotFound => "NOT_FOUND",
        ErrorCode::Conflict => "CONFLICT",
        _ => "VALIDATION_FAILED",
    }
    .to_owned()
}

/// The field of the file's change body, named as this body names it.
fn own_field(mut error: kernel::FieldError) -> kernel::FieldError {
    if error.field.starts_with("changes") {
        error.field = "value".to_owned();
    }
    error
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_of_the_change_is_named_as_this_body_names_it() {
        let named = own_field(field_error("changes[0].value", "NO_CHANGE"));
        assert_eq!(
            (named.field.as_str(), named.code.as_str()),
            ("value", "NO_CHANGE")
        );
        let kept = own_field(field_error("effective_date", "BEFORE_HIRE_DATE"));
        assert_eq!(kept.field, "effective_date");
    }

    #[test]
    fn only_refusals_about_one_employee_stay_on_his_row() {
        assert!(per_row(ErrorCode::NotFound));
        assert!(per_row(ErrorCode::Conflict));
        assert!(per_row(ErrorCode::ValidationFailed));
        assert!(!per_row(ErrorCode::Forbidden));
        assert!(!per_row(ErrorCode::Internal));
    }

    #[test]
    fn gap_codes_are_the_wire_names() {
        for gap in [
            StructureGap::WithoutManager,
            StructureGap::WithoutOrgUnit,
            StructureGap::WithoutWorkLocation,
        ] {
            let wire = serde_json::to_value(gap).unwrap_or_default();
            assert_eq!(wire.as_str(), Some(gap.db_value()));
        }
    }
}
