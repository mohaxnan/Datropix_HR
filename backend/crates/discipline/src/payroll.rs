//! The discipline module as payroll sees it (card T-0124; payroll depends on discipline,
//! architecture/module-boundaries.md), always in the caller's tenant transaction:
//! - [`hold_for_run`] — while a run is calculated: release what this run held before, then hold
//!   every APPROVED, not yet deducted money penalty due in or before the run's month that no other
//!   run holds, and return the deduction lines per employee;
//! - [`confirm_run`] — when the run is locked: its held penalties are DEDUCTED.
//!
//! A penalty held by a run that is never locked stays held (same trade-off as loan installments,
//! hardening backlog).

use std::collections::HashMap;

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::query_failed;
use crate::rules::PenaltyKind;

/// One deduction line for a payslip: (line code, amount in halalas).
pub type Deduction = (String, i64);

/// Holds the due penalties of `employees` for `run_id` (month starting `month_start`) and returns
/// the deductions per employee (one line per line code, summed).
pub async fn hold_for_run(
    tx: &mut TenantTx,
    run_id: Uuid,
    month_start: NaiveDate,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Deduction>>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query(
        "UPDATE discipline_violations SET payroll_run_id = NULL \
         WHERE tenant_id = $1 AND payroll_run_id = $2 AND deducted_at IS NULL",
    )
    .bind(tenant)
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("release penalties"))?;
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "WITH h AS (UPDATE discipline_violations SET payroll_run_id = $2 \
             WHERE tenant_id = $1 AND status = 'APPROVED' AND deducted_at IS NULL AND payroll_run_id IS NULL \
               AND deduction_amount > 0 AND deduct_month <= $3 AND employee_id = ANY($4) \
             RETURNING employee_id, penalty_kind, deduction_amount) \
         SELECT employee_id, penalty_kind, SUM(deduction_amount)::bigint FROM h \
         GROUP BY employee_id, penalty_kind ORDER BY employee_id, penalty_kind",
    )
    .bind(tenant)
    .bind(run_id)
    .bind(month_start)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("hold penalties"))?;
    let mut out: HashMap<Uuid, Vec<Deduction>> = HashMap::new();
    for (employee, kind, amount) in rows {
        let code =
            PenaltyKind::from_db(&kind).map_or("DISCIPLINARY_DEDUCTION", PenaltyKind::line_code);
        out.entry(employee)
            .or_default()
            .push((code.to_owned(), amount));
    }
    Ok(out)
}

/// Marks the penalties held by `run_id` DEDUCTED. Returns how many.
pub async fn confirm_run(tx: &mut TenantTx, run_id: Uuid) -> Result<u64, AppError> {
    let done = sqlx::query(
        "UPDATE discipline_violations SET deducted_at = now() \
         WHERE tenant_id = $1 AND payroll_run_id = $2 AND deducted_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("deduct penalties"))?;
    Ok(done.rows_affected())
}
