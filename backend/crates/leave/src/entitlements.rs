//! The annual leave entitlement per employee (T-0252 S1, migration 0081).
//!
//! - The company keeps a list of entitlements (days a year, optionally an upgrade by service for every holder or for
//!   those an audience admits), at most one default. Never below the law: at least 21 days, and an upgrade from the
//!   fifth year on gives at least 30 (`BELOW_STATUTORY_MINIMUM`).
//! - An employee holds one from a date on. The row keeps the terms of the moment it was written (the upgrade only when
//!   its audience admitted him then), so a later change of the list never rewrites a past balance: it reaches the
//!   employee when HR assigns again or recalculates.
//! - Recalculate (one employee or the whole company): every employee is moved to the current terms of his entitlement
//!   (or of the default when he has none, or when his is switched off), from a date on. The preview lists every
//!   change with the available annual balance before and after; recalculating computes it again and stores it, one audit line
//!   each. An employee for whom the terms would be below the law on that date is listed as refused and not written.
//!
//! The balance reads the rows through [`held_of`]: an employee without one earns as before (the annual type version);
//! every day of a row is raised to the law's 21 / 30 days for the service on that day ([`law::RateSchedule`]).
//! Permissions: `leave.type.manage` over the whole company for the list and for a recalculation of everyone,
//! `leave.type.manage` on the employee to assign or recalculate one, `leave.request.read` on the employee to read his.
//! Nobody assigns or recalculates his own entitlement ([`OWN_ENTITLEMENT`], hardening q651-6).
//!
//! Paid months stay as they were paid (hardening q651-2): an assignment from a day inside a LOCKED pay run of the
//! employee is refused (409 `PAYROLL_LOCKED`), a recalculation starts the day after the last such run, and an employee
//! who is no longer active (his settlement counted the balance) is not changed (409 [`EMPLOYEE_INACTIVE`]). The runs come
//! through the payroll port of [`crate::cancel::PayRuns`], held while a change is written.

use std::collections::HashMap;

use access::Caller;
use approvals::audience::Audience;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, FieldError, Timestamp};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::cancel::{LeaveDays, LeavePayRunStatus, PAYROLL_LOCKED};
use crate::law::{self, BalanceRule, HeldEntitlement, RateSchedule};
use crate::payroll::ANNUAL_TYPE_CODE;
use crate::types::{LeaveType, current_versions};
use crate::{
    LEAVE_MANAGE, LEAVE_READ, Leave, conflict, ensure_setup, field_error, query_failed,
    require_on_employee,
};

pub const ENTITLEMENT_CREATE: Action = Action::new("leave.entitlement.create");
pub const ENTITLEMENT_UPDATE: Action = Action::new("leave.entitlement.update");
pub const ENTITLEMENT_ASSIGN: Action = Action::new("leave.entitlement.assign");
pub const ENTITLEMENT_RECALCULATE: Action = Action::new("leave.entitlement.recalculate");

/// The most days a year an entitlement may give.
pub const MAX_DAYS_PER_YEAR: i32 = 366;
/// The latest anniversary an upgrade may start on.
pub const MAX_UPGRADE_AFTER_YEARS: i32 = 50;
const BELOW_LAW: &str = "BELOW_STATUTORY_MINIMUM";
/// Detail code: the caller's own entitlement (400 on one employee, a refusal in a recalculation of everyone).
pub const OWN_ENTITLEMENT: &str = "OWN_ENTITLEMENT";
/// 409 detail code: the employee is no longer active.
pub const EMPLOYEE_INACTIVE: &str = "EMPLOYEE_INACTIVE";
/// Refusal code: the employee has no entitlement and the annual type version gives him more than the default would,
/// on some day from the start day on, so he keeps it (hardening q651-4).
pub const KEEPS_HIGHER_RATE: &str = "KEEPS_HIGHER_RATE";

/// An upgrade by service: from the `after_years` anniversary of the hire date on, `days_per_year`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LeaveEntitlementUpgrade {
    /// 1–50 years of service.
    pub after_years: i32,
    /// Days a year from then on: more than the entitlement's own, at most 366, and at least 30 when `after_years` is
    /// 5 or more (Art. 109).
    pub days_per_year: i32,
    /// Who of the holders gets it (ids and codes only); null = every holder. Read when an employee's entitlement is
    /// written (assign, recalculate).
    #[serde(default)]
    pub audience: Option<Audience>,
}

/// One entitlement of the company's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveEntitlement {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    /// 21–366.
    pub days_per_year: i32,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub upgrade: Option<LeaveEntitlementUpgrade>,
    /// The entitlement a recalculation gives an employee who has none.
    pub is_default: bool,
    /// false = no longer offered: not assigned any more, and a recalculation moves its holders to the default.
    pub active: bool,
    /// Employees who hold it today.
    pub holder_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveEntitlementList {
    /// By days a year, then by English name.
    pub items: Vec<LeaveEntitlement>,
}

/// A new entitlement, or every field of one being changed.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LeaveEntitlementInput {
    /// 1–100 characters (trimmed).
    pub name_ar: String,
    /// 1–100 characters (trimmed).
    pub name_en: String,
    /// 21–366 (fewer than 21: `BELOW_STATUTORY_MINIMUM`).
    pub days_per_year: i32,
    #[serde(default)]
    pub upgrade: Option<LeaveEntitlementUpgrade>,
    /// true makes it the default (the previous default stops being one). Needs `active`.
    #[serde(default)]
    pub is_default: bool,
    #[serde(default = "yes")]
    pub active: bool,
}

const fn yes() -> bool {
    true
}

/// How an employee's entitlement row was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntitlementSource {
    /// HR chose it.
    Assigned,
    /// Written by the recalculate action.
    Recalculated,
}

impl EntitlementSource {
    const fn db_value(self) -> &'static str {
        match self {
            EntitlementSource::Assigned => "ASSIGNED",
            EntitlementSource::Recalculated => "RECALCULATED",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "ASSIGNED" => Some(EntitlementSource::Assigned),
            "RECALCULATED" => Some(EntitlementSource::Recalculated),
            _ => None,
        }
    }
}

/// The entitlement an employee holds from `effective_from` on, with the terms copied when it was written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeEntitlement {
    pub id: Uuid,
    pub entitlement_id: Uuid,
    /// The entitlement's name today.
    pub name_ar: String,
    pub name_en: String,
    pub effective_from: CivilDate,
    pub days_per_year: i32,
    /// The upgrade by service, when it applied to the employee as written.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub upgrade_after_years: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub upgrade_days: Option<i32>,
    pub source: EntitlementSource,
    /// When the row was last written.
    pub written_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeEntitlementList {
    pub employee_id: Uuid,
    /// The annual days a year the employee earns today, the legal floor included; null without an annual leave type
    /// in force.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub days_per_year_today: Option<i32>,
    /// The row in force today; null when none is (he earns by the annual type version).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub current: Option<EmployeeEntitlement>,
    /// Every row, newest date first: the history.
    pub items: Vec<EmployeeEntitlement>,
}

/// Give an employee an entitlement from a date on.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeEntitlementInput {
    /// An active entitlement of the list.
    pub entitlement_id: Uuid,
    /// Not before the hire date, not inside a locked pay run (409 `PAYROLL_LOCKED`). A row of the same date is replaced.
    pub effective_from: CivilDate,
}

/// What to recalculate.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LeaveEntitlementRecalculationInput {
    /// One employee; omit for every active employee of the company.
    #[serde(default)]
    pub employee_id: Option<Uuid>,
    /// The day the new terms start (for an employee hired later: his hire date; for one with a locked pay run on or
    /// after it: the day after that run); default today (Saudi time).
    #[serde(default)]
    pub effective_from: Option<CivilDate>,
    /// The day the balances before and after are compared on; default the later of today and `effective_from`.
    #[serde(default)]
    pub as_of: Option<CivilDate>,
}

/// The terms of an entitlement as an employee holds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntitlementTerms {
    pub entitlement_id: Uuid,
    pub days_per_year: i32,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub upgrade_after_years: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub upgrade_days: Option<i32>,
}

/// One employee whose terms change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveEntitlementChange {
    pub employee_id: Uuid,
    /// The terms in force on the start day; null = none (the annual type version).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub before: Option<EntitlementTerms>,
    pub after: EntitlementTerms,
    /// The entitlement's names (of `after`).
    pub name_ar: String,
    pub name_en: String,
    /// The start day of the new terms.
    pub effective_from: CivilDate,
    /// The available annual balance on `as_of`, hundredths of a day.
    pub available_before_x100: i64,
    pub available_after_x100: i64,
}

/// One employee left as he is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveEntitlementRefusal {
    pub employee_id: Uuid,
    /// `BELOW_STATUTORY_MINIMUM`: the terms give fewer days than the law on the start day. `OWN_ENTITLEMENT`: the
    /// caller's own. `KEEPS_HIGHER_RATE`: no entitlement, and the annual type version gives more than the default.
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveEntitlementRecalculation {
    /// false = a preview, nothing stored.
    pub written: bool,
    pub effective_from: CivilDate,
    pub as_of: CivilDate,
    pub changes: Vec<LeaveEntitlementChange>,
    pub refused: Vec<LeaveEntitlementRefusal>,
    /// Employees whose terms are already current, or who have no entitlement and the company no default.
    pub unchanged_count: i64,
}

// --- the company's list -----------------------------------------------------------------------------

/// Needs `leave.type.manage` (whole company).
pub async fn list(leave: &Leave, caller: &Caller<'_>) -> Result<LeaveEntitlementList, AppError> {
    let today = leave.today();
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, LEAVE_MANAGE).await?;
    let mut items: Vec<LeaveEntitlement> = load_all(&mut tx)
        .await?
        .into_iter()
        .map(|row| row.into_api(0))
        .collect();
    let counts = holder_counts(&mut tx, today).await?;
    for item in &mut items {
        item.holder_count = counts.get(&item.id).copied().unwrap_or_default();
    }
    tx.commit().await?;
    Ok(LeaveEntitlementList { items })
}

/// Needs `leave.type.manage` (whole company). Audited.
pub async fn create(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &LeaveEntitlementInput,
) -> Result<LeaveEntitlement, AppError> {
    validate(input)?;
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, LEAVE_MANAGE).await?;
    let audience = checked_audience(leave, &mut tx, caller, input).await?;
    if input.is_default {
        clear_default(&mut tx, None).await?;
    }
    let upgrade = input.upgrade.as_ref();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO leave_entitlements (tenant_id, name_ar, name_en, days_per_year, upgrade_after_years, \
         upgrade_days, upgrade_audience, is_default, active) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.name_ar.trim())
    .bind(input.name_en.trim())
    .bind(input.days_per_year)
    .bind(upgrade.map(|one| one.after_years))
    .bind(upgrade.map(|one| one.days_per_year))
    .bind(audience)
    .bind(input.is_default)
    .bind(input.active)
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("create leave entitlement"))?;
    let created = load_one(&mut tx, id)
        .await?
        .ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ENTITLEMENT_CREATE,
            entity_type: "leave_entitlement",
            entity_id: Some(id),
            before: None,
            after: Some(created.audit_value()),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(created.into_api(0))
}

/// Needs `leave.type.manage` (whole company). Every field is replaced; 404 for an unknown id. A change reaches no
/// employee until HR assigns or recalculates. Audited with the old and the new value.
pub async fn update(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    entitlement_id: Uuid,
    input: &LeaveEntitlementInput,
) -> Result<LeaveEntitlement, AppError> {
    validate(input)?;
    let today = leave.today();
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, LEAVE_MANAGE).await?;
    let before = load_one_for_update(&mut tx, entitlement_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let audience = checked_audience(leave, &mut tx, caller, input).await?;
    if input.is_default {
        clear_default(&mut tx, Some(entitlement_id)).await?;
    }
    let upgrade = input.upgrade.as_ref();
    sqlx::query(
        "UPDATE leave_entitlements SET name_ar = $3, name_en = $4, days_per_year = $5, upgrade_after_years = $6, \
         upgrade_days = $7, upgrade_audience = $8, is_default = $9, active = $10 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entitlement_id)
    .bind(input.name_ar.trim())
    .bind(input.name_en.trim())
    .bind(input.days_per_year)
    .bind(upgrade.map(|one| one.after_years))
    .bind(upgrade.map(|one| one.days_per_year))
    .bind(audience)
    .bind(input.is_default)
    .bind(input.active)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("update leave entitlement"))?;
    let after = load_one(&mut tx, entitlement_id)
        .await?
        .ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ENTITLEMENT_UPDATE,
            entity_type: "leave_entitlement",
            entity_id: Some(entitlement_id),
            before: Some(before.audit_value()),
            after: Some(after.audit_value()),
        },
    )
    .await?;
    let holders = holder_counts(&mut tx, today)
        .await?
        .get(&entitlement_id)
        .copied()
        .unwrap_or_default();
    tx.commit().await?;
    Ok(after.into_api(holders))
}

// --- one employee -----------------------------------------------------------------------------------

/// Needs `leave.request.read` on the employee.
pub async fn of_employee(
    leave: &Leave,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<EmployeeEntitlementList, AppError> {
    let today = leave.today();
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = require_on_employee(&mut tx, caller, LEAVE_READ, employee_id).await?;
    ensure_setup(&mut tx).await?;
    let list = employee_list(&mut tx, &employee, today).await?;
    tx.commit().await?;
    Ok(list)
}

/// Needs `leave.type.manage` on the employee. The entitlement must be active; the date not before the hire date; the
/// terms not below the law on that date (`entitlement_id` `BELOW_STATUTORY_MINIMUM`). Audited (the replaced row of
/// the same date as `before`).
pub async fn assign(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &EmployeeEntitlementInput,
) -> Result<EmployeeEntitlementList, AppError> {
    let today = leave.today();
    let from = input.effective_from.as_naive();
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = require_on_employee(&mut tx, caller, LEAVE_MANAGE, employee_id).await?;
    refuse_own_or_inactive(&mut tx, caller, &employee).await?;
    ensure_setup(&mut tx).await?;
    if from < employee.hire_date {
        return Err(crate::invalid("effective_from", "BEFORE_HIRE_DATE"));
    }
    let entities =
        people::entities::entity_histories(&mut tx, std::slice::from_ref(&employee)).await?;
    if paid_through(leave, &mut tx, &employee, &entities, from, today, true)
        .await?
        .is_some()
    {
        return Err(conflict(
            "A day from this date on is in a locked pay run.",
            "effective_from",
            PAYROLL_LOCKED,
        ));
    }
    let entitlement = load_one(&mut tx, input.entitlement_id)
        .await?
        .ok_or_else(|| crate::invalid("entitlement_id", "NOT_FOUND"))?;
    if !entitlement.active {
        return Err(crate::invalid("entitlement_id", "INACTIVE"));
    }
    let mut readers = Readers::default();
    let terms = terms_for(
        leave,
        &mut tx,
        caller,
        &mut readers,
        &entitlement,
        &employee,
        today,
    )
    .await?;
    if terms.held(from).below_floor_on(employee.hire_date, from) {
        return Err(crate::invalid("entitlement_id", BELOW_LAW));
    }
    let replaced = write_row(
        &mut tx,
        employee_id,
        from,
        &terms,
        EntitlementSource::Assigned,
    )
    .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ENTITLEMENT_ASSIGN,
            entity_type: "employee",
            entity_id: Some(employee_id),
            before: replaced.map(|old| old.audit_value(from)),
            after: Some(terms.audit_value(from)),
        },
    )
    .await?;
    let list = employee_list(&mut tx, &employee, today).await?;
    tx.commit().await?;
    Ok(list)
}

// --- recalculate ------------------------------------------------------------------------------------

/// The changes a recalculation would write, nothing stored. Permissions as [`recalculate`].
pub async fn preview(
    leave: &Leave,
    caller: &Caller<'_>,
    input: &LeaveEntitlementRecalculationInput,
) -> Result<LeaveEntitlementRecalculation, AppError> {
    run(leave, caller, None, input).await
}

/// Writes what [`preview`] shows (computed again in this transaction), one audit line per employee. One employee:
/// `leave.type.manage` on him; everyone: `leave.type.manage` over the whole company.
pub async fn recalculate(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &LeaveEntitlementRecalculationInput,
) -> Result<LeaveEntitlementRecalculation, AppError> {
    run(leave, caller, Some(meta), input).await
}

async fn run(
    leave: &Leave,
    caller: &Caller<'_>,
    write: Option<&RequestMeta>,
    input: &LeaveEntitlementRecalculationInput,
) -> Result<LeaveEntitlementRecalculation, AppError> {
    let today = leave.today();
    let effective_from = input.effective_from.map_or(today, |date| date.as_naive());
    let as_of = input
        .as_of
        .map_or_else(|| today.max(effective_from), |date| date.as_naive());
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employees = match input.employee_id {
        Some(id) => {
            let employee = require_on_employee(&mut tx, caller, LEAVE_MANAGE, id).await?;
            refuse_own_or_inactive(&mut tx, caller, &employee).await?;
            vec![employee]
        }
        None => {
            caller.require(&mut tx, LEAVE_MANAGE).await?;
            people::directory::active_employees(&mut tx).await?
        }
    };
    let own =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id).await?;
    ensure_setup(&mut tx).await?;
    let entitlements: HashMap<Uuid, Stored> = load_all(&mut tx)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let default = entitlements.values().find(|row| row.is_default).cloned();
    let ids: Vec<Uuid> = employees.iter().map(|one| one.id).collect();
    let mut held = rows_of(&mut tx, &ids).await?;
    let entities = people::entities::entity_histories(&mut tx, &employees).await?;
    let annual = current_versions(&mut tx, as_of)
        .await?
        .into_iter()
        .find(|one| one.code == ANNUAL_TYPE_CODE && one.balance_rule == BalanceRule::Accrual);
    let mut readers = Readers::default();
    let mut planned: Vec<Planned<'_>> = Vec::new();
    let mut refused = Vec::new();
    let mut unchanged = 0i64;
    for employee in employees {
        if own == Some(employee.id) {
            refused.push(LeaveEntitlementRefusal {
                employee_id: employee.id,
                code: OWN_ENTITLEMENT.to_owned(),
            });
            continue;
        }
        let mut from = effective_from.max(employee.hire_date);
        if let Some(paid) = paid_through(
            leave,
            &mut tx,
            &employee,
            &entities,
            from,
            today,
            write.is_some(),
        )
        .await?
        {
            from = paid.succ_opt().ok_or_else(AppError::internal)?;
        }
        let has_rows = held.get(&employee.id).is_some_and(|rows| !rows.is_empty());
        let current = held
            .get(&employee.id)
            .and_then(|rows| rows.iter().rev().find(|row| row.from <= from))
            .map(|row| row.terms);
        let target = current
            .and_then(|terms| entitlements.get(&terms.entitlement_id))
            .filter(|row| row.active)
            .or(default.as_ref());
        let Some(target) = target else {
            unchanged += 1;
            continue;
        };
        let terms = terms_for(
            leave,
            &mut tx,
            caller,
            &mut readers,
            target,
            &employee,
            today,
        )
        .await?;
        if current == Some(terms) {
            unchanged += 1;
        } else if !has_rows && type_gives_more(annual.as_ref(), &employee, &terms, from) {
            refused.push(LeaveEntitlementRefusal {
                employee_id: employee.id,
                code: KEEPS_HIGHER_RATE.to_owned(),
            });
        } else if terms.held(from).below_floor_on(employee.hire_date, from) {
            refused.push(LeaveEntitlementRefusal {
                employee_id: employee.id,
                code: BELOW_LAW.to_owned(),
            });
        } else {
            planned.push(Planned {
                employee,
                from,
                current,
                terms,
                target,
            });
        }
    }
    let changed: Vec<EmployeeFacts> = planned.iter().map(|one| one.employee.clone()).collect();
    let before = available(&mut tx, &changed, annual.as_ref(), as_of, &held).await?;
    for one in &planned {
        let rows = held.entry(one.employee.id).or_default();
        rows.retain(|row| row.from != one.from);
        rows.push(Row {
            from: one.from,
            terms: one.terms,
        });
        rows.sort_by_key(|row| row.from);
    }
    let after = available(&mut tx, &changed, annual.as_ref(), as_of, &held).await?;
    let mut changes = Vec::with_capacity(planned.len());
    for Planned {
        employee,
        from,
        current,
        terms,
        target,
    } in &planned
    {
        if let Some(meta) = write {
            write_row(
                &mut tx,
                employee.id,
                *from,
                terms,
                EntitlementSource::Recalculated,
            )
            .await?;
            audit::record(
                &mut tx,
                &Actor::from_principal(&caller.principal),
                meta,
                AuditEvent {
                    action: ENTITLEMENT_RECALCULATE,
                    entity_type: "employee",
                    entity_id: Some(employee.id),
                    before: current.map(|old| old.audit_value(*from)),
                    after: Some(terms.audit_value(*from)),
                },
            )
            .await?;
        }
        changes.push(LeaveEntitlementChange {
            employee_id: employee.id,
            before: current.map(Terms::api),
            after: terms.api(),
            name_ar: target.name_ar.clone(),
            name_en: target.name_en.clone(),
            effective_from: CivilDate::from_naive(*from),
            available_before_x100: before.get(&employee.id).copied().unwrap_or_default(),
            available_after_x100: after.get(&employee.id).copied().unwrap_or_default(),
        });
    }
    tx.commit().await?;
    Ok(LeaveEntitlementRecalculation {
        written: write.is_some(),
        effective_from: CivilDate::from_naive(effective_from),
        as_of: CivilDate::from_naive(as_of),
        changes,
        refused,
        unchanged_count: unchanged,
    })
}

/// One employee a recalculation moves: from `from` on, `terms` of `target` instead of `current`.
struct Planned<'a> {
    employee: EmployeeFacts,
    from: NaiveDate,
    current: Option<Terms>,
    terms: Terms,
    target: &'a Stored,
}

/// The available annual balance on `as_of` of every employee, with the entitlement rows `held`.
async fn available(
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    annual: Option<&LeaveType>,
    as_of: NaiveDate,
    held: &HashMap<Uuid, Vec<Row>>,
) -> Result<HashMap<Uuid, i64>, AppError> {
    let Some(annual) = annual else {
        return Ok(HashMap::new());
    };
    let held: HashMap<Uuid, Vec<HeldEntitlement>> = held
        .iter()
        .map(|(id, rows)| {
            (
                *id,
                rows.iter().map(|row| row.terms.held(row.from)).collect(),
            )
        })
        .collect();
    let balances =
        crate::balances::balances_with(tx, employees, std::slice::from_ref(annual), as_of, &held)
            .await?;
    Ok(balances
        .into_iter()
        .map(|(id, items)| (id, items.first().map_or(0, |one| one.available_x100)))
        .collect())
}

// --- what the balance reads -------------------------------------------------------------------------

/// The entitlement rows of `employee_ids`, oldest first per employee (the balance's input, [`law::RateSchedule`]).
pub(crate) async fn held_of(
    tx: &mut TenantTx,
    employee_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<HeldEntitlement>>, AppError> {
    Ok(rows_of(tx, employee_ids)
        .await?
        .into_iter()
        .map(|(id, rows)| {
            (
                id,
                rows.iter().map(|row| row.terms.held(row.from)).collect(),
            )
        })
        .collect())
}

// --- inside -----------------------------------------------------------------------------------------

/// One entitlement as stored.
#[derive(Debug, Clone)]
struct Stored {
    id: Uuid,
    name_ar: String,
    name_en: String,
    days_per_year: i32,
    upgrade_after_years: Option<i32>,
    upgrade_days: Option<i32>,
    upgrade_audience: Option<Audience>,
    is_default: bool,
    active: bool,
}

impl Stored {
    fn upgrade(&self) -> Option<LeaveEntitlementUpgrade> {
        match (self.upgrade_after_years, self.upgrade_days) {
            (Some(after_years), Some(days_per_year)) => Some(LeaveEntitlementUpgrade {
                after_years,
                days_per_year,
                audience: self.upgrade_audience.clone(),
            }),
            _ => None,
        }
    }

    fn into_api(self, holder_count: i64) -> LeaveEntitlement {
        LeaveEntitlement {
            upgrade: self.upgrade(),
            id: self.id,
            name_ar: self.name_ar,
            name_en: self.name_en,
            days_per_year: self.days_per_year,
            is_default: self.is_default,
            active: self.active,
            holder_count,
        }
    }

    /// Ids and codes only (the audience names no person but by id).
    fn audit_value(&self) -> serde_json::Value {
        json!({
            "name_ar": self.name_ar, "name_en": self.name_en, "days_per_year": self.days_per_year,
            "upgrade": self.upgrade(), "is_default": self.is_default, "active": self.active,
        })
    }
}

/// The terms an employee holds (copied into his row).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Terms {
    entitlement_id: Uuid,
    days_per_year: i32,
    upgrade: Option<(i32, i32)>,
}

impl Terms {
    fn held(&self, from: NaiveDate) -> HeldEntitlement {
        HeldEntitlement {
            from,
            days_per_year: self.days_per_year,
            upgrade: self.upgrade,
        }
    }

    fn api(self) -> EntitlementTerms {
        EntitlementTerms {
            entitlement_id: self.entitlement_id,
            days_per_year: self.days_per_year,
            upgrade_after_years: self.upgrade.map(|(years, _)| years),
            upgrade_days: self.upgrade.map(|(_, days)| days),
        }
    }

    fn audit_value(&self, from: NaiveDate) -> serde_json::Value {
        json!({
            "entitlement_id": self.entitlement_id, "effective_from": from, "days_per_year": self.days_per_year,
            "upgrade_after_years": self.upgrade.map(|(years, _)| years),
            "upgrade_days": self.upgrade.map(|(_, days)| days),
        })
    }
}

/// One row of an employee.
#[derive(Debug, Clone, Copy)]
struct Row {
    from: NaiveDate,
    terms: Terms,
}

/// The audiences whose readers were already checked in this call (one check per entitlement).
#[derive(Default)]
struct Readers(Vec<Uuid>);

/// The terms `entitlement` gives `employee` today: the upgrade only when its audience admits him. Before a verdict the
/// caller must be allowed to read the audience's groups (hardening s631-1: the verdict would tell a membership).
async fn terms_for(
    leave: &Leave,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    readers: &mut Readers,
    entitlement: &Stored,
    employee: &EmployeeFacts,
    today: NaiveDate,
) -> Result<Terms, AppError> {
    let upgrade = match (entitlement.upgrade_after_years, entitlement.upgrade_days) {
        (Some(years), Some(days)) => {
            let admitted = match &entitlement.upgrade_audience {
                None => true,
                Some(audience) => {
                    if !readers.0.contains(&entitlement.id) {
                        crate::audience::require_reader(leave, tx, caller, audience).await?;
                        readers.0.push(entitlement.id);
                    }
                    crate::audience::admits(leave, tx, audience, employee.id, today).await?
                }
            };
            admitted.then_some((years, days))
        }
        _ => None,
    };
    Ok(Terms {
        entitlement_id: entitlement.id,
        days_per_year: entitlement.days_per_year,
        upgrade,
    })
}

/// 400 [`OWN_ENTITLEMENT`] for the caller's own employee (as T-0221 `OWN_LEAVE`), then 409 [`EMPLOYEE_INACTIVE`].
async fn refuse_own_or_inactive(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee: &EmployeeFacts,
) -> Result<(), AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    if own == Some(employee.id) {
        return Err(crate::invalid("employee_id", OWN_ENTITLEMENT));
    }
    if !employee.active {
        return Err(conflict(
            "The employee is no longer active.",
            "employee_id",
            EMPLOYEE_INACTIVE,
        ));
    }
    Ok(())
}

/// The last day of the latest LOCKED pay run of `employee` with a day from `from` to `today` (or `from` when later),
/// in his legal entities of those days; None when there is none. `hold` keeps the runs from moving until the
/// transaction ends (409 `PAYROLL_BUSY` while one is being processed). Without payroll nobody can say which months
/// are paid, so nothing is changed.
async fn paid_through(
    leave: &Leave,
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    entities: &HashMap<Uuid, people::entities::EntityHistory>,
    from: NaiveDate,
    today: NaiveDate,
    hold: bool,
) -> Result<Option<NaiveDate>, AppError> {
    let runs = leave.pay_runs.as_ref().ok_or_else(|| {
        tracing::error!("leave is not connected to payroll");
        AppError::internal()
    })?;
    let to = today.max(from);
    let legal_entities: Vec<Uuid> = entities.get(&employee.id).map_or_else(
        || std::iter::once(employee.legal_entity_id).collect(),
        |history| history.between(from, to).into_iter().collect(),
    );
    let days = LeaveDays {
        employee_id: employee.id,
        legal_entities: &legal_entities,
        from,
        to,
    };
    Ok(runs
        .with_days_of(tx, days, hold)
        .await?
        .iter()
        .filter(|run| run.status == LeavePayRunStatus::Locked)
        .map(|run| run.period_end.as_naive())
        .filter(|end| *end >= from)
        .max())
}

/// Would `terms` from `from` on give an employee without any entitlement fewer days a year, on some day, than the
/// annual type version he earns by now (hardening q651-4)? No annual type: no.
fn type_gives_more(
    annual: Option<&LeaveType>,
    employee: &EmployeeFacts,
    terms: &Terms,
    from: NaiveDate,
) -> bool {
    annual.is_some_and(|annual| {
        let accrual = crate::balances::accrual_of(annual);
        let by_type = RateSchedule::of_accrual(employee.hire_date, accrual);
        let by_terms =
            RateSchedule::of_entitlements(employee.hire_date, accrual, &[terms.held(from)]);
        by_terms.below_on_or_after(&by_type, from)
    })
}

/// Field checks of an entitlement, every problem at once.
fn validate(input: &LeaveEntitlementInput) -> Result<(), AppError> {
    let mut problems: Vec<FieldError> = Vec::new();
    for (field, value) in [("name_ar", &input.name_ar), ("name_en", &input.name_en)] {
        let length = value.trim().chars().count();
        if !(1..=100).contains(&length) {
            problems.push(field_error(field, "INVALID_VALUE"));
        }
    }
    let floor = law::annual_floor();
    if input.days_per_year < floor.per_year {
        problems.push(field_error("days_per_year", BELOW_LAW));
    } else if input.days_per_year > MAX_DAYS_PER_YEAR {
        problems.push(field_error("days_per_year", "OUT_OF_RANGE"));
    }
    if let Some(upgrade) = &input.upgrade {
        if !(1..=MAX_UPGRADE_AFTER_YEARS).contains(&upgrade.after_years) {
            problems.push(field_error("upgrade.after_years", "OUT_OF_RANGE"));
        }
        if upgrade.days_per_year > MAX_DAYS_PER_YEAR {
            problems.push(field_error("upgrade.days_per_year", "OUT_OF_RANGE"));
        } else if upgrade.after_years >= floor.threshold_years
            && upgrade.days_per_year < floor.per_year_after
        {
            problems.push(field_error("upgrade.days_per_year", BELOW_LAW));
        } else if upgrade.days_per_year <= input.days_per_year {
            problems.push(field_error(
                "upgrade.days_per_year",
                "NOT_MORE_THAN_DAYS_PER_YEAR",
            ));
        }
    }
    if input.is_default && !input.active {
        problems.push(field_error("is_default", "INACTIVE"));
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// The upgrade audience to store: checked (shape, roles, groups locked, the caller may read the groups), fields under
/// `upgrade.`; an audience that admits everyone is stored as none.
async fn checked_audience(
    leave: &Leave,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    input: &LeaveEntitlementInput,
) -> Result<Option<serde_json::Value>, AppError> {
    let Some(audience) = input
        .upgrade
        .as_ref()
        .and_then(|upgrade| upgrade.audience.as_ref())
        .filter(|audience| !audience.is_everyone())
    else {
        return Ok(None);
    };
    crate::audience::check(leave, tx, caller, audience)
        .await
        .map_err(|mut error| {
            for detail in &mut error.details {
                detail.field = format!("upgrade.{}", detail.field);
            }
            error
        })?;
    serde_json::to_value(audience)
        .map(Some)
        .map_err(|_| AppError::internal())
}

/// Takes the default off every entitlement but `keep`.
async fn clear_default(tx: &mut TenantTx, keep: Option<Uuid>) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE leave_entitlements SET is_default = false \
         WHERE tenant_id = $1 AND is_default AND ($2::uuid IS NULL OR id <> $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(keep)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("clear the default leave entitlement"))?;
    Ok(())
}

/// A concurrent default (the unique index) is a 409, a CHECK a 400; anything else as usual.
fn write_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        if let sqlx::Error::Database(db_error) = &error {
            match db_error.code().as_deref() {
                Some("23505") => {
                    return conflict(
                        "Another default entitlement was set meanwhile",
                        "is_default",
                        "CONFLICT",
                    );
                }
                Some("23514") => return crate::invalid("days_per_year", "OUT_OF_RANGE"),
                _ => {}
            }
        }
        query_failed(what)(error)
    }
}

/// The columns [`stored`] reads, in its order.
macro_rules! stored_columns {
    () => {
        "id, name_ar, name_en, days_per_year, upgrade_after_years, upgrade_days, upgrade_audience, is_default, active"
    };
}

/// One row of `leave_entitlements` in [`stored_columns`] order.
type StoredRow = (
    Uuid,
    String,
    String,
    i32,
    Option<i32>,
    Option<i32>,
    Option<serde_json::Value>,
    bool,
    bool,
);

fn stored(row: StoredRow) -> Result<Stored, AppError> {
    let (
        id,
        name_ar,
        name_en,
        days_per_year,
        upgrade_after_years,
        upgrade_days,
        audience,
        is_default,
        active,
    ) = row;
    let upgrade_audience = audience
        .map(serde_json::from_value)
        .transpose()
        .map_err(|_| AppError::internal())?;
    Ok(Stored {
        id,
        name_ar,
        name_en,
        days_per_year,
        upgrade_after_years,
        upgrade_days,
        upgrade_audience,
        is_default,
        active,
    })
}

async fn load_all(tx: &mut TenantTx) -> Result<Vec<Stored>, AppError> {
    let rows: Vec<StoredRow> = sqlx::query_as(concat!(
        "SELECT ",
        stored_columns!(),
        " FROM leave_entitlements WHERE tenant_id = $1 ORDER BY days_per_year, name_en, id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list leave entitlements"))?;
    rows.into_iter().map(stored).collect()
}

async fn load_one(tx: &mut TenantTx, id: Uuid) -> Result<Option<Stored>, AppError> {
    let row: Option<StoredRow> = sqlx::query_as(concat!(
        "SELECT ",
        stored_columns!(),
        " FROM leave_entitlements WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read leave entitlement"))?;
    row.map(stored).transpose()
}

async fn load_one_for_update(tx: &mut TenantTx, id: Uuid) -> Result<Option<Stored>, AppError> {
    let row: Option<StoredRow> = sqlx::query_as(concat!(
        "SELECT ",
        stored_columns!(),
        " FROM leave_entitlements WHERE tenant_id = $1 AND id = $2 FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock leave entitlement"))?;
    row.map(stored).transpose()
}

/// Per entitlement: the employees whose row in force on `today` names it.
async fn holder_counts(
    tx: &mut TenantTx,
    today: NaiveDate,
) -> Result<HashMap<Uuid, i64>, AppError> {
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT entitlement_id, count(*) FROM ( \
             SELECT DISTINCT ON (employee_id) employee_id, entitlement_id FROM leave_employee_entitlements \
             WHERE tenant_id = $1 AND effective_from <= $2 ORDER BY employee_id, effective_from DESC) current \
         GROUP BY entitlement_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(today)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count leave entitlement holders"))?;
    Ok(rows.into_iter().collect())
}

/// (employee, date, entitlement, days a year, upgrade after years, upgrade days) of one row.
type HeldRow = (Uuid, NaiveDate, Uuid, i32, Option<i32>, Option<i32>);

/// The rows of `employee_ids`, oldest first per employee.
async fn rows_of(
    tx: &mut TenantTx,
    employee_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Row>>, AppError> {
    let mut out: HashMap<Uuid, Vec<Row>> = HashMap::new();
    if employee_ids.is_empty() {
        return Ok(out);
    }
    let rows: Vec<HeldRow> = sqlx::query_as(
        "SELECT employee_id, effective_from, entitlement_id, days_per_year, upgrade_after_years, upgrade_days \
         FROM leave_employee_entitlements WHERE tenant_id = $1 AND employee_id = ANY($2) \
         ORDER BY employee_id, effective_from",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read employee leave entitlements"))?;
    for (employee, from, entitlement_id, days_per_year, after, days) in rows {
        out.entry(employee).or_default().push(Row {
            from,
            terms: Terms {
                entitlement_id,
                days_per_year,
                upgrade: after.zip(days),
            },
        });
    }
    Ok(out)
}

/// Writes the row of `from` (a row of the same date is replaced) and returns the terms it replaced.
async fn write_row(
    tx: &mut TenantTx,
    employee_id: Uuid,
    from: NaiveDate,
    terms: &Terms,
    source: EntitlementSource,
) -> Result<Option<Terms>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let old: Option<(Uuid, i32, Option<i32>, Option<i32>)> = sqlx::query_as(
        "SELECT entitlement_id, days_per_year, upgrade_after_years, upgrade_days FROM leave_employee_entitlements \
         WHERE tenant_id = $1 AND employee_id = $2 AND effective_from = $3 FOR UPDATE",
    )
    .bind(tenant)
    .bind(employee_id)
    .bind(from)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read employee leave entitlement"))?;
    sqlx::query(
        "INSERT INTO leave_employee_entitlements (tenant_id, employee_id, entitlement_id, effective_from, \
         days_per_year, upgrade_after_years, upgrade_days, source) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         ON CONFLICT (tenant_id, employee_id, effective_from) DO UPDATE SET entitlement_id = EXCLUDED.entitlement_id, \
         days_per_year = EXCLUDED.days_per_year, upgrade_after_years = EXCLUDED.upgrade_after_years, \
         upgrade_days = EXCLUDED.upgrade_days, source = EXCLUDED.source",
    )
    .bind(tenant)
    .bind(employee_id)
    .bind(terms.entitlement_id)
    .bind(from)
    .bind(terms.days_per_year)
    .bind(terms.upgrade.map(|(years, _)| years))
    .bind(terms.upgrade.map(|(_, days)| days))
    .bind(source.db_value())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("write employee leave entitlement"))?;
    Ok(
        old.map(|(entitlement_id, days_per_year, after, days)| Terms {
            entitlement_id,
            days_per_year,
            upgrade: after.zip(days),
        }),
    )
}

/// One row of an employee with the entitlement's names, as [`employee_list`] reads it.
type EmployeeRow = (
    Uuid,
    Uuid,
    String,
    String,
    NaiveDate,
    i32,
    Option<i32>,
    Option<i32>,
    String,
    DateTime<Utc>,
);

/// The history of one employee, the row in force today and the days a year he earns today.
async fn employee_list(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    today: NaiveDate,
) -> Result<EmployeeEntitlementList, AppError> {
    let rows: Vec<EmployeeRow> = sqlx::query_as(
        "SELECT r.id, r.entitlement_id, e.name_ar, e.name_en, r.effective_from, r.days_per_year, \
                    r.upgrade_after_years, r.upgrade_days, r.source, r.updated_at \
             FROM leave_employee_entitlements r \
             JOIN leave_entitlements e ON e.tenant_id = r.tenant_id AND e.id = r.entitlement_id \
             WHERE r.tenant_id = $1 AND r.employee_id = $2 ORDER BY r.effective_from DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list employee leave entitlements"))?;
    let mut items = Vec::with_capacity(rows.len());
    for (
        id,
        entitlement_id,
        name_ar,
        name_en,
        from,
        days,
        after,
        upgrade_days,
        source,
        written_at,
    ) in rows
    {
        items.push(EmployeeEntitlement {
            id,
            entitlement_id,
            name_ar,
            name_en,
            effective_from: CivilDate::from_naive(from),
            days_per_year: days,
            upgrade_after_years: after,
            upgrade_days,
            source: EntitlementSource::from_db(&source).ok_or_else(AppError::internal)?,
            written_at: Timestamp::from_datetime(written_at),
        });
    }
    let current = items
        .iter()
        .find(|row| row.effective_from.as_naive() <= today)
        .cloned();
    let annual = current_versions(tx, today)
        .await?
        .into_iter()
        .find(|one| one.code == ANNUAL_TYPE_CODE && one.balance_rule == BalanceRule::Accrual);
    let days_per_year_today = annual.map(|annual| {
        let held: Vec<HeldEntitlement> = items
            .iter()
            .map(|row| HeldEntitlement {
                from: row.effective_from.as_naive(),
                days_per_year: row.days_per_year,
                upgrade: row.upgrade_after_years.zip(row.upgrade_days),
            })
            .collect();
        law::RateSchedule::of_entitlements(
            employee.hire_date,
            crate::balances::accrual_of(&annual),
            &held,
        )
        .rate_on(today.max(employee.hire_date))
    });
    Ok(EmployeeEntitlementList {
        employee_id: employee.id,
        days_per_year_today,
        current,
        items,
    })
}
