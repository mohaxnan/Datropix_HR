//! Who came to an open run since its last calculation (T-0280): "newly added employees" of its page.
//!
//! There is no rule of its own about who is paid: whom a calculation would make a payslip for now is
//! [`crate::pay_groups::crew`], whom the last one did is its payslips.

use std::collections::HashSet;

use access::Caller;
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Timestamp};
use serde::Serialize;
use uuid::Uuid;

use crate::group_rights::{GroupRight, groups_with, on_run};
use crate::payslips::PayslipMovedFrom;
use crate::runs::{PayrollRun, RunStatus, load};
use crate::{Payroll, query_failed};

/// Somebody the last calculation of a run does not have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollRunAddedPerson {
    pub employee: EmployeeRef,
    pub hire_date: CivilDate,
    /// The pay group that paid him last, when it was another one; null when none did. Its fields are null for a reader who may
    /// not see that group.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub moved_from_group: Option<PayslipMovedFrom>,
}

/// Who came to a run since its last calculation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollRunAddedPeople {
    pub run_id: Uuid,
    /// Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub run_status: RunStatus,
    /// The last calculation, or the opening of a run that was never calculated.
    pub since: Timestamp,
    /// By employee code. The next calculation pays them. A run that is REVIEWED or APPROVED is calculated again only when it
    /// comes back (returned, withdrawn or opened again); until then it does not pay them. Empty for a run that is LOCKED or SKIPPED.
    pub items: Vec<PayrollRunAddedPerson>,
}

/// Needs `payroll.run.read`, or a role in the run's pay group. 404 unknown run, also of another company. Calculates nothing.
pub async fn of_run(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<PayrollRunAddedPeople, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let calculated = run.calculated_at.filter(|_| run.status != RunStatus::Draft);
    let since = calculated.unwrap_or(run.created_at);
    let mut found = PayrollRunAddedPeople {
        run_id,
        run_status: run.status,
        since,
        items: Vec::new(),
    };
    if matches!(run.status, RunStatus::Locked | RunStatus::Skipped) {
        return Ok(found);
    }
    let mut people = crate::pay_groups::crew(&mut tx, &run, None).await?;
    let ids: Vec<Uuid> = people.iter().map(|person| person.id).collect();
    if calculated.is_some() {
        let paid = with_payslip(&mut tx, run_id).await?;
        people.retain(|person| !paid.contains(&person.id));
    } else {
        let since = since.as_datetime();
        let mut new = people::payroll::recorded_since(&mut tx, &ids, since).await?;
        new.extend(placed_since(&mut tx, &run, &ids, since).await?);
        people.retain(|person| new.contains(&person.id));
    }
    if people.is_empty() {
        tx.commit().await?;
        return Ok(found);
    }
    let ids: Vec<Uuid> = people.iter().map(|person| person.id).collect();
    let moved = crate::pay_groups::moved_into(&mut tx, &run, &ids).await?;
    let seen = groups_with(&mut tx, caller, GroupRight::View).await?;
    let names = people::insights::employee_refs(&mut tx, &ids).await?;
    tx.commit().await?;
    for employee in names {
        let Some(person) = people.iter().find(|person| person.id == employee.id) else {
            continue;
        };
        found.items.push(PayrollRunAddedPerson {
            hire_date: CivilDate::from_naive(person.hire_date),
            moved_from_group: moved
                .get(&person.id)
                .map(|group| PayslipMovedFrom::of(group, seen.as_deref())),
            employee,
        });
    }
    Ok(found)
}

async fn with_payslip(tx: &mut TenantTx, run_id: Uuid) -> Result<HashSet<Uuid>, AppError> {
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT employee_id FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who has a payslip"))?;
    Ok(rows.into_iter().collect())
}

/// Who of `employees` was placed in the group of the run after `since`.
async fn placed_since(
    tx: &mut TenantTx,
    run: &PayrollRun,
    employees: &[Uuid],
    since: DateTime<Utc>,
) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT DISTINCT employee_id FROM payroll_pay_group_members \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND pay_group_id = $3 AND from_month <= $4 AND created_at > $5",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(run.pay_group_id)
    .bind(run.period_start.as_naive())
    .bind(since)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who was placed since"))
}
