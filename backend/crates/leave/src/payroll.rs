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
