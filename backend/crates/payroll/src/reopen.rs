//! Reopening a locked payroll run (card T-0244 slice 2): a wrong locked month is opened again by someone who holds
//! its own right, `payroll.run.reopen` (no default role holds it; the company owner holds every right), with a
//! written reason. The run goes back to CALCULATED with `needs_recalculation`: it is calculated again, sent as a new
//! approval request through the company's own chain (the approved request stays as it was) and locked again.
//! While it is open its payslips are not the employees' (their own payslips read LOCKED runs only).
//!
//! Only while nothing has happened since the lock that the reopened run would make wrong (409, `run` detail):
//! a payment of it was recorded ([`HAS_PAYMENTS`]), one of its payslips was corrected ([`HAS_CORRECTIONS`]), a
//! later run of the legal entity was sent ([`LATER_RUN_SENT`]), or the lock settled a loan installment, a penalty or
//! refund, or a custody charge ([`SETTLED_DEDUCTIONS`]): the lock marks those as deducted for good and keeps no record
//! of which amount came from which run, so they could not be given back exactly. Migration 0097 refuses the same
//! move in the database.
//!
//! The reason is free text by HR: it is kept in the audit entry of the reopening only, never on the run, in a notice
//! or a log. Every later open run asks for a new calculation: what this run paid of a correction, or of an attendance
//! difference, is owed again while it is open.

use std::ops::RangeInclusive;

use access::Caller;
use audit::{Actor, AuditEvent, RequestMeta};
use kernel::AppError;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::runs::{
    PayrollRun, RUN_REOPENED, RunStatus, load, lock_later_open, lock_status, mark_stale,
};
use crate::{Payroll, RUN_REOPEN, conflict, invalid, query_failed};

/// Characters of the reason, after trimming.
pub const REASON: RangeInclusive<usize> = 10..=500;
/// 409 `status`: only a LOCKED run is reopened.
pub const NOT_LOCKED: &str = "RUN_NOT_LOCKED";
/// 409 `run`: a payment of the run is recorded, or something was paid with it.
pub const HAS_PAYMENTS: &str = "RUN_HAS_PAYMENTS";
/// 409 `run`: a payslip of the run was corrected.
pub const HAS_CORRECTIONS: &str = "RUN_HAS_CORRECTIONS";
/// 409 `run`: a later run of the same legal entity was sent for approval.
pub const LATER_RUN_SENT: &str = "LATER_RUN_SENT";
/// 409 `run`: the lock settled deductions of loans, penalties or custody charges.
pub const SETTLED_DEDUCTIONS: &str = "RUN_SETTLED_DEDUCTIONS";
/// The `reason` code of the audit entry (the other reopenings are refused locks and returned approvals).
const BY_HAND: &str = "REOPENED_BY_HAND";

/// Reopening a locked run.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollRunReopenInput {
    /// Why, 10–500 characters (else 400 `reason` LENGTH). For HR only: kept in the audit entry of the reopening,
    /// never on the run, in a notice or a log.
    pub reason: String,
    /// The `reopen_count` of the run as it was read: another one is 409 `expected_reopen_count` STALE_VERSION.
    pub expected_reopen_count: i32,
}

/// The payslip line codes of deductions that the lock settles in another module for good.
fn settled_line_codes() -> [&'static str; 6] {
    use discipline::rules::PenaltyKind;
    use loans::loans::LoanKind;
    [
        LoanKind::Loan.line_code(),
        LoanKind::Advance.line_code(),
        PenaltyKind::Deduction.line_code(),
        PenaltyKind::Suspension.line_code(),
        discipline::payroll::REFUND_LINE,
        custody::payroll::LINE_CODE,
    ]
}

/// Needs `payroll.run.reopen`. 400 `reason` LENGTH; 404 unknown run (also another company's); 409
/// `expected_reopen_count` STALE_VERSION, `status` RUN_NOT_LOCKED, `run` RUN_HAS_PAYMENTS / RUN_HAS_CORRECTIONS /
/// LATER_RUN_SENT / RUN_SETTLED_DEDUCTIONS. Under the run's row lock; audited with before, after and the reason.
pub async fn reopen(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &PayrollRunReopenInput,
) -> Result<PayrollRun, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_REOPEN).await?;
    let reason = input.reason.trim();
    if !REASON.contains(&reason.chars().count()) {
        return Err(invalid("reason", "LENGTH"));
    }
    let run = lock_status(&mut tx, run_id).await?;
    if run.reopen_count != input.expected_reopen_count {
        return Err(conflict(
            "Someone else changed this payroll run. Read it again.",
            "expected_reopen_count",
            "STALE_VERSION",
        ));
    }
    if run.status != RunStatus::Locked {
        return Err(conflict(
            "Only a locked payroll run can be reopened.",
            "status",
            NOT_LOCKED,
        ));
    }
    if let Some((message, code)) = in_the_way(&mut tx, &run).await? {
        return Err(conflict(message, "run", code));
    }
    sqlx::query(
        "UPDATE payroll_runs SET status = 'CALCULATED', needs_recalculation = true, approved_at = NULL, \
         locked_at = NULL, locked_by_membership_id = NULL, reopen_count = reopen_count + 1, reopened_at = now() \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("reopen locked run"))?;
    let later = lock_later_open(&mut tx, run.period_start.as_naive()).await?;
    for open in &later {
        mark_stale(&mut tx, open).await?;
    }
    let reopened = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        audit_event(&run, &reopened, reason, later.len()),
    )
    .await?;
    tx.commit().await?;
    Ok(reopened)
}

fn audit_event(
    before: &PayrollRun,
    after: &PayrollRun,
    reason: &str,
    later_runs: usize,
) -> AuditEvent {
    AuditEvent {
        action: RUN_REOPENED,
        entity_type: "payroll_run",
        entity_id: Some(before.id),
        before: Some(json!({
            "status": before.status, "locked_at": before.locked_at,
            "approval_request_id": before.approval_request_id, "net_total": before.net_total,
            "reopen_count": before.reopen_count,
        })),
        after: Some(json!({
            "status": after.status, "reason": BY_HAND, "written_reason": reason,
            "needs_recalculation": after.needs_recalculation, "reopen_count": after.reopen_count,
            "later_runs_to_calculate": later_runs,
        })),
    }
}

/// The first thing that keeps `run` locked, as (message, `run` detail code); None = it may be reopened.
async fn in_the_way(
    tx: &mut db::TenantTx,
    run: &PayrollRun,
) -> Result<Option<(&'static str, &'static str)>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let settled_codes = settled_line_codes();
    let (paid, corrected, later_sent, settled): (bool, bool, bool, bool) = sqlx::query_as(
        "SELECT \
           EXISTS (SELECT 1 FROM payroll_salary_places p WHERE p.tenant_id = $1 \
                   AND (p.run_id = $2 OR (p.home_run_id = $2 AND NOT (p.state = 'CARRIED' AND p.closed_at IS NULL)))), \
           EXISTS (SELECT 1 FROM payroll_payslip_corrections c WHERE c.tenant_id = $1 AND c.run_id = $2), \
           EXISTS (SELECT 1 FROM payroll_runs r WHERE r.tenant_id = $1 AND r.legal_entity_id = $3 \
                   AND r.period_start > $4 AND r.reviewed_at IS NOT NULL), \
           EXISTS (SELECT 1 FROM payroll_payslips s CROSS JOIN LATERAL jsonb_array_elements(s.lines) AS l (line) \
                   WHERE s.tenant_id = $1 AND s.run_id = $2 AND l.line->>'code' = ANY($5))",
    )
    .bind(tenant)
    .bind(run.id)
    .bind(run.legal_entity_id)
    .bind(run.period_start.as_naive())
    .bind(&settled_codes[..])
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check what keeps a run locked"))?;
    Ok(if paid {
        Some((
            "A payment of this payroll run is recorded: it stays locked. Correct a payslip instead.",
            HAS_PAYMENTS,
        ))
    } else if corrected {
        Some((
            "A payslip of this payroll run was corrected: it stays locked.",
            HAS_CORRECTIONS,
        ))
    } else if later_sent {
        Some((
            "A later payroll run of this legal entity was sent for approval: this one stays locked. Correct a payslip instead.",
            LATER_RUN_SENT,
        ))
    } else if settled {
        Some((
            "The lock of this payroll run deducted loan installments, penalties or custody charges for good: it stays locked. Correct a payslip instead.",
            SETTLED_DEDUCTIONS,
        ))
    } else {
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The database refuses the same move with the same list of codes (migration 0097).
    #[test]
    fn the_migration_names_the_same_settled_lines() {
        let migration = include_str!("../../../migrations/0097_payroll_run_reopen.sql");
        let start = migration
            .find("l.line->>'code' IN (")
            .expect("the code list of the trigger");
        let list = &migration[start..];
        let list = &list[..list.find(')').expect("end of the list")];
        let mut in_sql: Vec<&str> = list.split('\'').skip(3).step_by(2).collect();
        in_sql.sort_unstable();
        let mut in_code = settled_line_codes().to_vec();
        in_code.sort_unstable();
        assert_eq!(in_sql, in_code);
    }

    #[test]
    fn the_reason_is_bounded() {
        assert!(!REASON.contains(&9));
        assert!(REASON.contains(&10));
        assert!(REASON.contains(&500));
        assert!(!REASON.contains(&501));
    }
}
