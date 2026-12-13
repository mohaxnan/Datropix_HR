//! The leave module as payroll sees it (card T-0121; payroll depends on leave,
//! architecture/module-boundaries.md): the UNPAID leave days of employees in a period, read in the
//! caller's tenant transaction.
//!
//! v1 counts the calendar days of APPROVED requests whose type pays nothing (`pay_bp = 0`, no sick
//! tiers) that fall inside the period. Partly paid days (the 75 % / unpaid sick tiers) are not
//! deducted yet (hardening backlog).

use std::collections::HashMap;

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::query_failed;

/// Unpaid leave days per employee inside `from..=to` (employees without any are missing).
pub async fn unpaid_days(
    tx: &mut TenantTx,
    employees: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<HashMap<Uuid, i64>, AppError> {
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT r.employee_id, SUM(LEAST(r.end_date, $4) - GREATEST(r.start_date, $3) + 1)::bigint \
         FROM leave_requests r JOIN leave_types t ON t.tenant_id = r.tenant_id AND t.id = r.leave_type_id \
         WHERE r.tenant_id = $1 AND r.employee_id = ANY($2) AND r.status = 'APPROVED' \
           AND r.start_date <= $4 AND r.end_date >= $3 AND t.pay_bp = 0 AND t.pay_tiers IS NULL \
         GROUP BY r.employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read unpaid leave days"))?;
    Ok(rows.into_iter().collect())
}

/// The ANNUAL leave balance still available to an employee on `as_of` (hundredths of a day; may
/// be negative after a correction), for the leave encashment of the end-of-service settlement
/// (card T-0122; eos depends on leave). `None` for an unknown employee or a company without an
/// annual (ACCRUAL) leave type. Seeds the leave setup on first use.
pub async fn annual_available_x100(
    tx: &mut TenantTx,
    employee_id: Uuid,
    as_of: NaiveDate,
) -> Result<Option<i64>, AppError> {
    let Some(employee) = people::directory::employee_facts(tx, employee_id).await? else {
        return Ok(None);
    };
    crate::ensure_setup(tx).await?;
    let annual = crate::types::current_versions(tx, as_of)
        .await?
        .into_iter()
        .find(|t| t.code == ANNUAL_TYPE_CODE && t.balance_rule == crate::law::BalanceRule::Accrual);
    let Some(annual) = annual else {
        return Ok(None);
    };
    let balance = crate::balances::balance_of(tx, &employee, &annual, as_of).await?;
    Ok(Some(balance.available_x100))
}

/// [`annual_available_x100`] of many employees in a fixed number of statements (card T-0156: the
/// end-of-service liability report called it once per employee, about 8 statements each). Same
/// rules; an unknown employee or a company without an annual (ACCRUAL) type maps to `None`, as
/// does an id missing from the result. Seeds the leave setup on first use (when at least one
/// employee exists, as the single call does).
pub async fn annual_available_for(
    tx: &mut TenantTx,
    employee_ids: &[Uuid],
    as_of: NaiveDate,
) -> Result<HashMap<Uuid, Option<i64>>, AppError> {
    let employees = people::directory::employee_facts_of(tx, employee_ids).await?;
    let mut out: HashMap<Uuid, Option<i64>> = employee_ids.iter().map(|id| (*id, None)).collect();
    if employees.is_empty() {
        return Ok(out);
    }
    crate::ensure_setup(tx).await?;
    let annual = crate::types::current_versions(tx, as_of)
        .await?
        .into_iter()
        .find(|t| t.code == ANNUAL_TYPE_CODE && t.balance_rule == crate::law::BalanceRule::Accrual);
    let Some(annual) = annual else {
        return Ok(out);
    };
    let balances =
        crate::balances::balances_of(tx, &employees, std::slice::from_ref(&annual), as_of).await?;
    for (employee, items) in balances {
        out.insert(employee, items.first().map(|b| b.available_x100));
    }
    Ok(out)
}

/// The code of the annual leave type (leave::law defaults).
pub const ANNUAL_TYPE_CODE: &str = "annual";
