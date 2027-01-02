//! The loans module as the end-of-service settlement sees it (card T-0122; eos depends on loans),
//! in the caller's tenant transaction:
//! - [`outstanding_of`] — what the employee still owes, split into what the settlement deducts
//!   (no payroll run holds it) and what a calculated payroll run already holds;
//! - [`settle_for_eos`] — on confirmation: settle the free installments and complete the loans
//!   that have nothing left.
//!
//! T-0154: a loan whose payment to the employee is not recorded owes nothing yet: it is not part
//! of the balance and the settlement never deducts it (HR cancels it or records the payment).
//! One that waits for a payroll run is then paid by hand or cancelled (T-0279 S5, [`crate::run_payout`]).
//! Loans from before migration 0036 count as paid out, so every existing balance is unchanged.

use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::loans::{CompletedVia, complete_if_done, settle_free_installments};
use crate::query_failed;

/// The open loan balance of one employee (halalas).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outstanding {
    /// SCHEDULED installments of ACTIVE loans that no payroll run holds: deducted by the settlement.
    pub free: i64,
    /// SCHEDULED installments a calculated payroll run holds: deducted by that run.
    pub in_payroll: i64,
    /// ACTIVE loans of the employee.
    pub active_loans: i64,
}

/// `settled`: the open runs whose month the settlement pays itself. What they hold is free, for they no longer have him once it is sent
/// (T-0290, q1138-2).
pub async fn outstanding_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
    settled: &[Uuid],
) -> Result<Outstanding, AppError> {
    let row: (Option<i64>, Option<i64>, i64) = sqlx::query_as(
        "SELECT SUM(i.amount) FILTER (WHERE i.payroll_run_id IS NULL OR i.payroll_run_id = ANY($3))::bigint, \
                SUM(i.amount) FILTER (WHERE i.payroll_run_id IS NOT NULL AND i.payroll_run_id <> ALL($3))::bigint, \
                COUNT(DISTINCT l.id) \
         FROM loans l LEFT JOIN loan_installments i \
              ON i.tenant_id = l.tenant_id AND i.loan_id = l.id AND i.status = 'SCHEDULED' \
         WHERE l.tenant_id = $1 AND l.employee_id = $2 AND l.status = 'ACTIVE' \
           AND NOT (l.payout_required AND l.disbursed_on IS NULL)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(settled)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read outstanding loans"))?;
    Ok(Outstanding {
        free: row.0.unwrap_or(0),
        in_payroll: row.1.unwrap_or(0),
        active_loans: row.2,
    })
}

/// [`outstanding_of`] after locking the employee's ACTIVE loans and their SCHEDULED installments,
/// so a concurrent payroll hold or early settlement cannot move the balance before this
/// transaction ends (used by the eos approval re-check).
pub async fn lock_outstanding_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Outstanding, AppError> {
    sqlx::query(
        "SELECT i.id FROM loans l JOIN loan_installments i \
              ON i.tenant_id = l.tenant_id AND i.loan_id = l.id AND i.status = 'SCHEDULED' \
         WHERE l.tenant_id = $1 AND l.employee_id = $2 AND l.status = 'ACTIVE' \
           AND NOT (l.payout_required AND l.disbursed_on IS NULL) FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock outstanding loans"))?;
    outstanding_of(tx, employee_id, &[]).await
}

/// Settles the employee's free installments with settlement `eos_id`; returns the settled amount.
pub async fn settle_for_eos(
    tx: &mut TenantTx,
    employee_id: Uuid,
    eos_id: Uuid,
) -> Result<i64, AppError> {
    crate::run_payout::by_hand_for_leaver(tx, employee_id).await?;
    let loans: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM loans WHERE tenant_id = $1 AND employee_id = $2 AND status = 'ACTIVE' \
         AND NOT (payout_required AND disbursed_on IS NULL) FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("lock employee loans"))?;
    if loans.is_empty() {
        return Ok(0);
    }
    let settled = settle_free_installments(tx, &loans, Some(eos_id), None).await?;
    complete_if_done(tx, &loans, CompletedVia::Eos).await?;
    Ok(settled)
}
