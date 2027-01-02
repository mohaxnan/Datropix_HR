//! LOCAL DEMO ONLY: three synthetic violations for the demo company (bin
//! `demo-seed-custody-discipline`), on top of the synthetic employees of `people::demo`. Idempotent
//! (nothing is written when the company already has a violation). The penalties come from the
//! seeded table; the violations are written APPROVED directly (as the decision job would: the demo
//! has no approver session) — real ones always go through the approvals engine.
//!
//! - employee 1: late up to 15 minutes twice in the last 180 days → a written warning, then 5 %;
//! - employee 2: one day of absence → two days' wage.
//!
//! T-0142 adds four employee-side cases ([`seed_employee_side`], idempotent on its own):
//! one waiting for the statement, one inside the objection window, one open objection, one
//! accepted objection (penalty voided).

use chrono::{Duration, NaiveDate};
use db::TenantTx;
use kernel::AppError;

use crate::deadlines;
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
        let proposal = propose(tx, &crate::BasicSalary, employee, code, &facts).await?;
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

/// One synthetic case of [`seed_employee_side`].
#[derive(Clone, Copy)]
enum Case {
    /// PENDING_APPROVAL, recorded today, statement window open.
    WaitingForStatement,
    /// APPROVED and notified 3 days ago: inside the objection window.
    ObjectionWindow,
    /// APPROVED 10 days ago, objection SUBMITTED 2 days ago.
    OpenObjection,
    /// APPROVED 20 days ago, objection ACCEPTED yesterday (penalty voided).
    AcceptedObjection,
}

/// T-0142: the four employee-side demo cases, on the first active employees (in the caller's
/// transaction). Idempotent: nothing is written when the company already has a violation with a
/// statement window. Returns how many violations were written.
pub async fn seed_employee_side(tx: &mut TenantTx, today: NaiveDate) -> Result<usize, AppError> {
    ensure_setup(tx).await?;
    leave::ensure_setup(tx).await?;
    let t = *tx.tenant().tenant_id.as_uuid();
    let seeded: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM discipline_violations WHERE tenant_id = $1 AND statement_due_on IS NOT NULL)",
    )
    .bind(t)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check demo cases"))?;
    let employees = people::directory::active_employees(tx).await?;
    // Some member files the objection when the employee has no user (synthetic data only).
    let any_member: Option<uuid::Uuid> = sqlx::query_scalar(
        "SELECT id FROM user_memberships WHERE tenant_id = $1 AND status = 'active' ORDER BY created_at, id LIMIT 1",
    )
    .bind(t)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find demo member"))?;
    let Some(any_member) = any_member else {
        return Ok(0);
    };
    if seeded || employees.is_empty() {
        return Ok(0);
    }
    let cases = [
        Case::WaitingForStatement,
        Case::ObjectionWindow,
        Case::OpenObjection,
        Case::AcceptedObjection,
    ];
    let mut written = 0;
    for (index, case) in cases.into_iter().enumerate() {
        let Some(employee) = employees.get(index % employees.len()) else {
            continue;
        };
        let (code, recorded_days_ago) = match case {
            Case::WaitingForStatement => ("late_15_no_impact", 0),
            Case::ObjectionWindow => ("absence_day", 6),
            Case::OpenObjection => ("absence_day", 14),
            Case::AcceptedObjection => ("absence_day", 25),
        };
        let recorded_on = today - Duration::days(recorded_days_ago);
        let occurred_on = (recorded_on - Duration::days(1)).max(employee.hire_date);
        let facts = Facts {
            occurred_on,
            discovered_on: occurred_on.max(recorded_on.min(today)),
            notes: Some("Synthetic demo investigation (T-0142 employee-side case).".to_owned()),
        };
        let proposal = propose(tx, &crate::BasicSalary, employee, code, &facts).await?;
        let id: uuid::Uuid = sqlx::query_scalar(
            "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, \
             discovered_on, prior_count, occurrence, penalty_kind, deduction_bp, suspension_days, daily_wage, \
             deduction_amount, investigation_notes, warnings, statement_due_on, recorded_by_membership_id) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16) RETURNING id",
        )
        .bind(t)
        .bind(employee.id)
        .bind(code)
        .bind(facts.occurred_on)
        .bind(facts.discovered_on)
        .bind(proposal.prior_count)
        .bind(proposal.occurrence)
        .bind(proposal.penalty.kind.db_value())
        .bind(proposal.penalty.deduction_bp)
        .bind(proposal.penalty.suspension_days)
        .bind(proposal.daily_wage.halalas())
        .bind(proposal.deduction_amount.halalas())
        .bind(&facts.notes)
        .bind(&proposal.warnings)
        .bind(deadlines::statement_due_on(recorded_on, 5))
        .bind(any_member)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("seed demo case"))?;
        written += 1;
        let approved_days_ago = match case {
            Case::WaitingForStatement => continue,
            Case::ObjectionWindow => 3,
            Case::OpenObjection => 10,
            Case::AcceptedObjection => 20,
        };
        sqlx::query(
            "UPDATE discipline_violations SET status = 'APPROVED', \
             decided_at = now() - make_interval(days => $3), notified_at = now() - make_interval(days => $3), \
             deduct_month = CASE WHEN deduction_amount > 0 THEN date_trunc('month', occurred_on)::date END \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(t)
        .bind(id)
        .bind(approved_days_ago)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("approve demo case"))?;
        let filer = employee.membership_id.unwrap_or(any_member);
        match case {
            Case::OpenObjection => {
                let filed_on = today - Duration::days(2);
                sqlx::query(
                    "INSERT INTO discipline_objections (tenant_id, violation_id, employee_id, filed_by_membership_id, \
                     text, objection_deadline, answer_due_on) VALUES ($1, $2, $3, $4, $5, $6, $7)",
                )
                .bind(t)
                .bind(id)
                .bind(employee.id)
                .bind(filer)
                .bind("Synthetic demo objection: the absence was an approved sick day.")
                .bind(today + Duration::days(20))
                .bind(deadlines::answer_due_on(filed_on))
                .execute(&mut **tx)
                .await
                .map_err(query_failed("seed demo objection"))?;
            }
            Case::AcceptedObjection => {
                let filed_on = today - Duration::days(15);
                sqlx::query(
                    "INSERT INTO discipline_objections (tenant_id, violation_id, employee_id, filed_by_membership_id, \
                     text, objection_deadline, answer_due_on) VALUES ($1, $2, $3, $4, $5, $6, $7)",
                )
                .bind(t)
                .bind(id)
                .bind(employee.id)
                .bind(filer)
                .bind("Synthetic demo objection: the attendance device was out of order that day.")
                .bind(today + Duration::days(10))
                .bind(deadlines::answer_due_on(filed_on))
                .execute(&mut **tx)
                .await
                .map_err(query_failed("seed demo objection"))?;
                sqlx::query(
                    "UPDATE discipline_objections SET status = 'ACCEPTED', decided_at = now() - interval '1 day', \
                     decided_by_membership_id = $3, decision_reason = $4, outcome_amount = 0 \
                     WHERE tenant_id = $1 AND violation_id = $2",
                )
                .bind(t)
                .bind(id)
                .bind(any_member)
                .bind("Synthetic demo answer: the device log confirms the outage; the penalty is voided.")
                .execute(&mut **tx)
                .await
                .map_err(query_failed("accept demo objection"))?;
            }
            Case::WaitingForStatement | Case::ObjectionWindow => {}
        }
    }
    Ok(written)
}
