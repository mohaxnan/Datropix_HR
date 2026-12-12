//! LOCAL DEMO ONLY: three synthetic violations for the demo company (bin
//! `demo-seed-custody-discipline`), on top of the synthetic employees of `people::demo`. Idempotent
//! (nothing is written when the company already has a violation). The penalties come from the
//! seeded table; the violations are written APPROVED directly (as the decision job would: the demo
//! has no approver session) — real ones always go through the approvals engine.
//!
//! - employee 1: late up to 15 minutes twice in the last 180 days → a written warning, then 5 %;
//! - employee 2: one day of absence → two days' wage.

use chrono::{Duration, NaiveDate};
use db::TenantTx;
use kernel::AppError;

use crate::violations::{Facts, propose};
use crate::{ensure_setup, query_failed};

/// Seeds the violations in the caller's transaction; returns how many were written.
pub async fn seed(tx: &mut TenantTx, today: NaiveDate) -> Result<usize, AppError> {
    ensure_setup(tx).await?;
    let t = *tx.tenant().tenant_id.as_uuid();
    let seeded: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM discipline_violations WHERE tenant_id = $1)",
    )
    .bind(t)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check demo violations"))?;
    let employees = people::directory::active_employees(tx).await?;
    if seeded || employees.len() < 3 {
        return Ok(0);
    }
    // (employee index, type code, days ago)
    let rows: [(usize, &str, i64); 3] = [
        (1, "late_15_no_impact", 40),
        (1, "late_15_no_impact", 10),
        (2, "absence_day", 5),
    ];
    let mut written = 0;
    for (index, code, days_ago) in rows {
        let Some(employee) = employees.get(index) else {
            continue;
        };
        let occurred_on = (today - Duration::days(days_ago)).max(employee.hire_date);
        let facts = Facts {
            occurred_on,
            discovered_on: occurred_on,
            notes: Some(
                "Synthetic demo investigation: the employee acknowledged the facts.".to_owned(),
            ),
        };
        let proposal = propose(tx, employee, code, &facts).await?;
        let id: uuid::Uuid = sqlx::query_scalar(
            "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, \
             discovered_on, prior_count, occurrence, penalty_kind, deduction_bp, suspension_days, daily_wage, \
             deduction_amount, investigation_notes, warnings) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) RETURNING id",
        )
        .bind(t)
        .bind(employee.id)
        .bind(code)
        .bind(occurred_on)
        .bind(occurred_on)
        .bind(proposal.prior_count)
        .bind(proposal.occurrence)
        .bind(proposal.penalty.kind.db_value())
        .bind(proposal.penalty.deduction_bp)
        .bind(proposal.penalty.suspension_days)
        .bind(proposal.daily_wage.halalas())
        .bind(proposal.deduction_amount.halalas())
        .bind(&facts.notes)
        .bind(&proposal.warnings)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("seed demo violation"))?;
        sqlx::query(
            "UPDATE discipline_violations SET status = 'APPROVED', decided_at = now(), notified_at = now(), \
             deduct_month = CASE WHEN deduction_amount > 0 THEN date_trunc('month', occurred_on)::date END \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(t)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("approve demo violation"))?;
        written += 1;
    }
    Ok(written)
}
