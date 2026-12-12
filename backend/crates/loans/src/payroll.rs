//! The loans module as payroll sees it (card T-0122; payroll depends on loans,
//! architecture/module-boundaries.md), always in the caller's tenant transaction:
//! - [`hold_for_run`] — while a run is calculated: release what this run held before, then hold
//!   every SCHEDULED installment of an ACTIVE loan due in or before the run's month that no other
//!   run holds, and return the deduction lines per employee;
//! - [`confirm_run`] — when the run is locked: its held installments become DEDUCTED and loans
//!   without any open installment become COMPLETED (PAYROLL).
//!
//! An installment held by a run that is never locked stays held: early settlement and end of
//! service leave it to that run (documented trade-off, hardening backlog).

use std::collections::HashMap;

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::loans::{CompletedVia, LoanKind, complete_if_done};
use crate::query_failed;

/// One deduction line for a payslip: (line code, amount in halalas).
pub type Deduction = (String, i64);

/// Holds the due installments of `employees` for `run_id` (month starting `month_start`) and
/// returns the deductions per employee (one line per kind, summed).
pub async fn hold_for_run(
    tx: &mut TenantTx,
    run_id: Uuid,
    month_start: NaiveDate,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Deduction>>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query(
        "UPDATE loan_installments SET payroll_run_id = NULL \
         WHERE tenant_id = $1 AND payroll_run_id = $2 AND status = 'SCHEDULED'",
    )
    .bind(tenant)
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("release installments"))?;
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "WITH h AS (UPDATE loan_installments i SET payroll_run_id = $2 FROM loans l \
             WHERE i.tenant_id = $1 AND i.status = 'SCHEDULED' AND i.payroll_run_id IS NULL AND i.due_month <= $3 \
               AND l.tenant_id = i.tenant_id AND l.id = i.loan_id AND l.status = 'ACTIVE' AND l.employee_id = ANY($4) \
             RETURNING l.employee_id, l.kind, i.amount) \
         SELECT employee_id, kind, SUM(amount)::bigint FROM h GROUP BY employee_id, kind ORDER BY employee_id, kind",
    )
    .bind(tenant)
    .bind(run_id)
    .bind(month_start)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("hold installments"))?;
    let mut out: HashMap<Uuid, Vec<Deduction>> = HashMap::new();
    for (employee, kind, amount) in rows {
        let code = LoanKind::from_db(&kind).map_or("LOAN_INSTALLMENT", LoanKind::line_code);
        out.entry(employee)
            .or_default()
            .push((code.to_owned(), amount));
    }
    Ok(out)
}

/// Marks the installments held by `run_id` DEDUCTED and completes the loans that are fully
/// repaid. Returns the number of installments deducted.
pub async fn confirm_run(tx: &mut TenantTx, run_id: Uuid) -> Result<u64, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let loans: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE loan_installments SET status = 'DEDUCTED', closed_at = now() \
         WHERE tenant_id = $1 AND payroll_run_id = $2 AND status = 'SCHEDULED' RETURNING loan_id",
    )
    .bind(tenant)
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("deduct installments"))?;
    let count = u64::try_from(loans.len()).unwrap_or(u64::MAX);
    if !loans.is_empty() {
        complete_if_done(tx, &loans, CompletedVia::Payroll).await?;
    }
    Ok(count)
}
