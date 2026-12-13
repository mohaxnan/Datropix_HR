//! LOCAL DEMO ONLY: three synthetic loans for the demo company (bin `demo-seed-eos-loans`), on top
//! of the synthetic employees of `people::demo`. Idempotent (nothing is written when the company
//! already has a loan). The loans are written ACTIVE directly (the demo has no approver session);
//! real loans always go through the approvals engine.
//!
//! - employee 1: a LOAN of 12 000 SAR in 12 installments from this month;
//! - employee 2: an ADVANCE of 3 000 SAR in 1 installment this month;
//! - employee 3: a LOAN of 6 000 SAR in 6 installments from this month.

use chrono::Datelike;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::schedule::plan;
use crate::{ensure_setup, query_failed};

/// Seeds the loans in the caller's transaction; returns how many were written.
pub async fn seed_loans(tx: &mut TenantTx, today: chrono::NaiveDate) -> Result<usize, AppError> {
    ensure_setup(tx).await?;
    let t = *tx.tenant().tenant_id.as_uuid();
    let seeded: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM loans WHERE tenant_id = $1)")
            .bind(t)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("check demo loans"))?;
    let employees = people::directory::active_employees(tx).await?;
    if seeded || employees.len() < 4 {
        return Ok(0);
    }
    let first_month = today.with_day(1).ok_or_else(AppError::internal)?;
    let loans: [(usize, &str, i64, i32); 3] = [
        (1, "LOAN", 1_200_000, 12),
        (2, "ADVANCE", 300_000, 1),
        (3, "LOAN", 600_000, 6),
    ];
    let mut written = 0;
    for (index, kind, principal, count) in loans {
        let Some(employee) = employees.get(index) else {
            continue;
        };
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
             VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
        )
        .bind(t)
        .bind(employee.id)
        .bind(kind)
        .bind(principal)
        .bind(count)
        .bind(first_month)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("seed demo loan"))?;
        for planned in plan(principal, count, first_month) {
            sqlx::query(
                "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(t)
            .bind(id)
            .bind(planned.seq)
            .bind(planned.due_month)
            .bind(planned.amount)
            .execute(&mut **tx)
            .await
            .map_err(query_failed("seed demo installment"))?;
        }
        sqlx::query(
            "UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE tenant_id = $1 AND id = $2",
        )
        .bind(t)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("activate demo loan"))?;
        // Paid out on the first of the month (T-0154: payroll deducts paid-out loans only).
        sqlx::query(
            "UPDATE loans SET disbursed_on = $3, disbursement_method = 'BANK_TRANSFER', \
             disbursement_recorded_at = now() WHERE tenant_id = $1 AND id = $2",
        )
        .bind(t)
        .bind(id)
        .bind(first_month)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("record demo loan payment"))?;
        written += 1;
    }
    Ok(written)
}
