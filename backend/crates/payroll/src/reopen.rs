//! Reopening a locked payroll run (card T-0244 slice 2): a wrong locked month is opened again by someone who holds
//! its own right, `payroll.run.reopen` (no default role holds it; the company owner holds every right), with a
//! written reason. The run goes back to CALCULATED with `needs_recalculation`: it is calculated again, sent as a new
//! approval request through the company's own chain (the approved request stays as it was) and locked again.
//! While it is open its payslips are not the employees' (their own payslips read LOCKED runs only).
//!
//! Only while nothing has happened since the lock that the reopened run would make wrong (409, `run` detail):
//! a payment of it was recorded ([`HAS_PAYMENTS`]), a prepared transfer holds one of its salaries ([`HAS_TRANSFER`]), an amount outside it stands as paid by hand ([`PAID_BY_HAND`]), one of its payslips was corrected ([`HAS_CORRECTIONS`]), a
//! later run of the legal entity was sent ([`LATER_RUN_SENT`]), or the lock settled a loan installment, a penalty or
//! refund, a custody charge, or a court hold (SALARY_HELD, checked by the service only) ([`SETTLED_DEDUCTIONS`]): the
//! lock marks those as deducted for good and keeps no record
//! of which amount came from which run, so they could not be given back exactly. Migration 0097 refuses the same
//! move in the database. A run whose bank (WPS) file was exported after its last lock is reopened only when the request
//! says it knows (`acknowledge_bank_file`, d776-5); the export is recorded on the run (`wps_exported_at`, [`crate::wps`]).
//!
//! Before anything changes, the payslips of the locked version are copied for good ([`ReopenedPayslip`], d776-2): what
//! the approver approved and the employees saw stays readable by payroll readers after the run is calculated again.
//!
//! The reason is free text by HR: it is kept in the audit entry of the reopening only, never on the run, in a notice
//! or a log. A reopening queued with an `Idempotency-Key` ([`crate::run_operations::start_reopen`]) keeps it in the
//! audit entry of the request instead ([`REOPEN_REQUESTED`], written once when the operation is created), and the
//! entry of the reopening the worker makes names that operation: the queue stores ids and codes only.
//!
//! Every later open run asks for a new calculation: what this run paid of a correction, or of an attendance
//! difference, is owed again while it is open.

use std::ops::RangeInclusive;

use access::Caller;
use audit::{Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use kernel::{AppError, Money, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::calc::PayLine;
use crate::group_rights::{GroupRight, on_run};

use crate::runs::{
    PayrollRun, RUN_REOPENED, RunStatus, load, lock_later_open, lock_status, mark_stale,
};
use crate::{Payroll, RUN_REOPEN, conflict, field_error, invalid, query_failed};

/// Characters of the reason, after trimming.
pub const REASON: RangeInclusive<usize> = 10..=500;
/// 409 `status`: only a LOCKED run is reopened.
pub const NOT_LOCKED: &str = "RUN_NOT_LOCKED";
/// 409 `run`: a payment of the run is recorded, or something was paid with it.
pub const HAS_PAYMENTS: &str = "RUN_HAS_PAYMENTS";
/// 409 `run`: an amount outside the run is recorded as paid by hand (T-0280). Once that record is taken back the run can be reopened.
pub const PAID_BY_HAND: &str = "RUN_PAID_BY_HAND";
/// 409 `run`: a transfer that is not cancelled has a salary of the run (T-0261). Once it is cancelled the run can be reopened.
pub const HAS_TRANSFER: &str = "RUN_HAS_TRANSFER";
/// 409 `run`: a payslip of the run was corrected.
pub const HAS_CORRECTIONS: &str = "RUN_HAS_CORRECTIONS";
/// 409 `run`: the pay of somebody who joined in the month and has no payslip in the run was decided (T-0280 S7).
pub const HAS_LATE_JOINERS: &str = "RUN_HAS_LATE_JOINERS";
/// 409 `run`: a later run of the same legal entity was sent for approval.
pub const LATER_RUN_SENT: &str = "LATER_RUN_SENT";
/// 409 `run`: the lock settled deductions of loans, penalties or custody charges.
pub const SETTLED_DEDUCTIONS: &str = "RUN_SETTLED_DEDUCTIONS";
/// 409 `acknowledge_bank_file`: the bank file of this version was exported and the request did not say it knows.
pub const BANK_FILE_EXPORTED: &str = "BANK_FILE_EXPORTED";
/// The `reason` code of the audit entry (the other reopenings are refused locks and returned approvals).
pub(crate) const BY_HAND: &str = "REOPENED_BY_HAND";
/// A reopening was asked for with `Prefer: respond-async`: who, which operation and the written reason.
pub const REOPEN_REQUESTED: audit::Action = audit::Action::new("payroll.run.reopen_requested");

/// The terms of a reopening besides its reason (what a queued reopening keeps with its operation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReopenTerms {
    pub expected_reopen_count: i32,
    pub acknowledge_bank_file: bool,
}

impl PayrollRunReopenInput {
    pub fn terms(&self) -> ReopenTerms {
        ReopenTerms {
            expected_reopen_count: self.expected_reopen_count,
            acknowledge_bank_file: self.acknowledge_bank_file,
        }
    }
}

/// Where the reason of a reopening is.
#[derive(Debug, Clone, Copy)]
enum Why<'a> {
    /// Written in the request (checked and trimmed).
    Written(&'a str),
    /// In the audit entry [`REOPEN_REQUESTED`] of this queued operation.
    Queued(Uuid),
}

/// The reason after trimming, else 400 `reason` LENGTH.
pub fn checked_reason(reason: &str) -> Result<&str, AppError> {
    let reason = reason.trim();
    if !REASON.contains(&reason.chars().count()) {
        return Err(invalid("reason", "LENGTH"));
    }
    Ok(reason)
}

/// Reopening a locked run.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollRunReopenInput {
    /// Why, 10–500 characters after trimming (else 400 `reason` LENGTH). For HR only: kept in the audit entry of the
    /// reopening, never on the run, in a notice or a log. After a bank file export, say in it what happens to that file.
    pub reason: String,
    /// The `reopen_count` of the run as it was read: another one is 409 `expected_reopen_count` STALE_VERSION.
    pub expected_reopen_count: i32,
    /// True = the person knows that the bank (WPS) file of this version was exported (`wps_exported_at`) and may have
    /// reached the bank. Without it such a run is 409 `acknowledge_bank_file` BANK_FILE_EXPORTED. Default false.
    #[serde(default)]
    pub acknowledge_bank_file: bool,
}

/// One payslip of a locked version of a run, as it was when the run was reopened (d776-2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReopenedPayslip {
    pub run_id: Uuid,
    /// The run's `reopen_count` after that reopening: 1 = the version locked first.
    pub reopen_count: i32,
    pub employee_id: Uuid,
    pub employee_code: String,
    pub gross_amount: Money,
    pub deduction_amount: Money,
    pub net_amount: Money,
    pub employer_contribution: Money,
    pub lines: Vec<PayLine>,
    /// The approval request of that version.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    /// When that version was locked.
    pub locked_at: Timestamp,
    /// When it was copied (the reopening).
    pub copied_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReopenedPayslipPage {
    /// By employee code.
    pub items: Vec<ReopenedPayslip>,
    pub page: PageInfo,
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
/// `expected_reopen_count` STALE_VERSION, `status` RUN_NOT_LOCKED, `run` RUN_HAS_PAYMENTS / RUN_HAS_TRANSFER / RUN_PAID_BY_HAND /
/// RUN_HAS_CORRECTIONS / RUN_HAS_LATE_JOINERS /
/// LATER_RUN_SENT / RUN_SETTLED_DEDUCTIONS, with RUN_HAS_CORRECTIONS also `salary_change:<YYYY-MM-DD>` UNPAID / SETTLED for
/// each salary change that left a difference there, `acknowledge_bank_file` BANK_FILE_EXPORTED. Under the row locks of the run and
/// of every later run of its legal entity (s776-1: a later run sent meanwhile waits, or is seen as sent); the payslips
/// are copied first ([`ReopenedPayslip`]); audited with before, after and the reason.
pub async fn reopen(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &PayrollRunReopenInput,
) -> Result<PayrollRun, AppError> {
    reopen_with(
        module,
        caller,
        meta,
        run_id,
        input.terms(),
        Why::Written(&input.reason),
    )
    .await
}

/// [`reopen`] for the job of a queued reopening: the same rights, checks and audit, the reason being in the audit
/// entry [`REOPEN_REQUESTED`] of `operation_id` (checked when it was queued).
pub(crate) async fn reopen_queued(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    terms: ReopenTerms,
    operation_id: Uuid,
) -> Result<PayrollRun, AppError> {
    reopen_with(
        module,
        caller,
        meta,
        run_id,
        terms,
        Why::Queued(operation_id),
    )
    .await
}

async fn reopen_with(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: ReopenTerms,
    why: Why<'_>,
) -> Result<PayrollRun, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_REOPEN).await?;
    let why = match why {
        Why::Written(reason) => Why::Written(checked_reason(reason)?),
        queued => queued,
    };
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
    lock_later_of_entity(&mut tx, &run).await?;
    let found = in_the_way(&mut tx, &run).await?;
    if matches!(found.blocker, Some((_, HAS_CORRECTIONS))) {
        return Err(corrected(&found.raises));
    }
    if let Some((message, code)) = found.blocker {
        return Err(conflict(message, "run", code));
    }
    if found.bank_file_exported && !input.acknowledge_bank_file {
        return Err(conflict(
            "The bank file of this payroll run was exported and may be at the bank. Say so to reopen it.",
            "acknowledge_bank_file",
            BANK_FILE_EXPORTED,
        ));
    }
    let copied = copy_payslips(&mut tx, run_id).await?;
    sqlx::query(
        "UPDATE payroll_runs SET status = 'CALCULATED', needs_recalculation = true, approved_at = NULL, \
         locked_at = NULL, locked_by_membership_id = NULL, reopen_count = reopen_count + 1 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("reopen locked run"))?;
    // The release before locks a run without emptying them.
    crate::entry_file_record::forget_rows(&mut tx, run_id).await?;
    let later = lock_later_open(&mut tx, run.period_start.as_naive()).await?;
    for open in &later {
        mark_stale(&mut tx, open).await?;
    }
    let reopened = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let done = Done {
        why,
        later_runs: later.len(),
        copied,
        bank_file_acknowledged: found.bank_file_exported,
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        audit_event(&run, &reopened, &done),
    )
    .await?;
    tx.commit().await?;
    Ok(reopened)
}

/// Every later run of the run's legal entity, row-locked in month order for the rest of the transaction (s776-1). A
/// sending of one of them that started first is waited for; one that starts later waits for this reopening.
async fn lock_later_of_entity(tx: &mut db::TenantTx, run: &PayrollRun) -> Result<(), AppError> {
    sqlx::query(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 AND period_start > $3 \
         ORDER BY period_start, id FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.legal_entity_id)
    .bind(run.period_start.as_naive())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock later runs of the legal entity"))?;
    Ok(())
}

/// The locked version's payslips, kept for good before the run is calculated again (d776-2). Returns how many.
async fn copy_payslips(tx: &mut db::TenantTx, run_id: Uuid) -> Result<u64, AppError> {
    let done = sqlx::query(
        "INSERT INTO payroll_reopened_payslips (tenant_id, run_id, reopen_count, employee_id, employee_code, \
         gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts, warnings, \
         approval_request_id, locked_at) \
         SELECT p.tenant_id, p.run_id, r.reopen_count + 1, p.employee_id, p.employee_code, p.gross_amount, \
         p.deduction_amount, p.net_amount, p.employer_contribution, p.lines, p.facts, p.warnings, \
         r.approval_request_id, r.locked_at \
         FROM payroll_payslips p JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         WHERE p.tenant_id = $1 AND p.run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("copy the payslips of a reopened run"))?;
    Ok(done.rows_affected())
}

/// What a reopening did, for its audit entry.
struct Done<'a> {
    why: Why<'a>,
    later_runs: usize,
    copied: u64,
    bank_file_acknowledged: bool,
}

fn audit_event(before: &PayrollRun, after: &PayrollRun, done: &Done<'_>) -> AuditEvent {
    let mut written = json!({
        "status": after.status, "reason": BY_HAND,
        "needs_recalculation": after.needs_recalculation, "reopen_count": after.reopen_count,
        "later_runs_to_calculate": done.later_runs, "payslips_copied": done.copied,
        "bank_file_acknowledged": done.bank_file_acknowledged,
    });
    match done.why {
        Why::Written(reason) => written["written_reason"] = json!(reason),
        Why::Queued(operation_id) => written["reason_asked_with_operation"] = json!(operation_id),
    }
    AuditEvent {
        action: RUN_REOPENED,
        entity_type: "payroll_run",
        entity_id: Some(before.id),
        before: Some(json!({
            "status": before.status, "locked_at": before.locked_at,
            "approval_request_id": before.approval_request_id, "net_total": before.net_total,
            "reopen_count": before.reopen_count, "wps_exported_at": before.wps_exported_at,
        })),
        after: Some(written),
    }
}

/// Needs `payroll.run.read`. The payslips of the version of `run_id` that the reopening number `reopen_count` (1–1000,
/// else 400 `reopen_count` OUT_OF_RANGE) took apart, by employee code; empty when there is none. 404 unknown run.
pub async fn reopened_payslips(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
    reopen_count: i32,
    page: &PageRequest,
) -> Result<ReopenedPayslipPage, AppError> {
    if !(1..=1000).contains(&reopen_count) {
        return Err(invalid("reopen_count", "OUT_OF_RANGE"));
    }
    let after = page.cursor.clone();
    if after
        .as_deref()
        .is_some_and(|c| c.is_empty() || c.len() > 30)
    {
        return Err(invalid("cursor", "INVALID_VALUE"));
    }
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let rows = sqlx::query(
        "SELECT run_id, reopen_count, employee_id, employee_code, gross_amount, deduction_amount, net_amount, \
         employer_contribution, lines, approval_request_id, locked_at, copied_at \
         FROM payroll_reopened_payslips WHERE tenant_id = $1 AND run_id = $2 AND reopen_count = $3 \
         AND ($4::text IS NULL OR employee_code > $4) ORDER BY employee_code LIMIT $5",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(reopen_count)
    .bind(after)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list reopened payslips"))?;
    tx.commit().await?;
    let mut items = rows
        .iter()
        .map(to_copy)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode reopened payslip"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => {
                PageInfo::more(last.employee_code.clone()).map_err(|_| AppError::internal())?
            }
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(ReopenedPayslipPage { items, page })
}

fn to_copy(row: &sqlx::postgres::PgRow) -> Result<ReopenedPayslip, sqlx::Error> {
    let money = |column: &str| -> Result<Money, sqlx::Error> {
        Ok(Money::from_halalas(row.try_get(column)?))
    };
    let at = |column: &str| -> Result<Timestamp, sqlx::Error> {
        let value: DateTime<Utc> = row.try_get(column)?;
        Ok(Timestamp::from_datetime(value))
    };
    let lines: serde_json::Value = row.try_get("lines")?;
    Ok(ReopenedPayslip {
        run_id: row.try_get("run_id")?,
        reopen_count: row.try_get("reopen_count")?,
        employee_id: row.try_get("employee_id")?,
        employee_code: row.try_get("employee_code")?,
        gross_amount: money("gross_amount")?,
        deduction_amount: money("deduction_amount")?,
        net_amount: money("net_amount")?,
        employer_contribution: money("employer_contribution")?,
        lines: serde_json::from_value(lines).map_err(|e| sqlx::Error::Decode(Box::new(e)))?,
        approval_request_id: row.try_get("approval_request_id")?,
        locked_at: at("locked_at")?,
        copied_at: at("copied_at")?,
    })
}

/// What [`in_the_way`] found.
struct InTheWay {
    /// The first thing that keeps the run locked, as (message, `run` detail code).
    blocker: Option<(&'static str, &'static str)>,
    /// The bank file of this locked version was exported.
    bank_file_exported: bool,
    /// The salary changes that left a difference here, each with its first day and whether it is settled; only with
    /// [`HAS_CORRECTIONS`].
    raises: Vec<(NaiveDate, bool)>,
}

/// [`HAS_CORRECTIONS`] with the salary changes among the corrections named: nobody knows such a correction by looking for what
/// was corrected by hand (T-0280 S7).
fn corrected(raises: &[(NaiveDate, bool)]) -> AppError {
    let open = raises.iter().find(|(_, settled)| !settled);
    let message = match open.or(raises.first()) {
        None => "A payslip of this payroll run was corrected: it stays locked.".to_owned(),
        Some((from, false)) => format!(
            "A salary change from {from} left a difference for this payroll run that is not paid yet: it stays locked. Correct the payslip instead. The difference can be taken back in the corrections of the payslip."
        ),
        Some((from, true)) => format!(
            "A salary change from {from} left a difference for this payroll run: it stays locked. Correct the payslip instead."
        ),
    };
    let mut error = conflict(&message, "run", HAS_CORRECTIONS);
    error.details.extend(raises.iter().map(|(from, settled)| {
        let state = if *settled { "SETTLED" } else { "UNPAID" };
        field_error(format!("salary_change:{from}"), state)
    }));
    error
}

async fn in_the_way(tx: &mut db::TenantTx, run: &PayrollRun) -> Result<InTheWay, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // A court hold kept part of the pay for the court or the creditor (T-0244 S7, q779): checked here only; the trigger
    // of 0097 does not name it yet (claude-orch: a later migration, T-0116).
    let mut settled_codes = settled_line_codes().to_vec();
    settled_codes.push(crate::holds::LINE_CODE);
    let (paid, corrected, later_sent, settled, exported, late): (bool, bool, bool, bool, bool, bool) = sqlx::query_as(
        "SELECT \
           EXISTS (SELECT 1 FROM payroll_salary_places p WHERE p.tenant_id = $1 \
                   AND (p.run_id = $2 OR (p.home_run_id = $2 AND NOT (p.state = 'CARRIED' AND p.closed_at IS NULL)))), \
           EXISTS (SELECT 1 FROM payroll_payslip_corrections c WHERE c.tenant_id = $1 AND c.run_id = $2), \
           EXISTS (SELECT 1 FROM payroll_runs r WHERE r.tenant_id = $1 AND r.legal_entity_id = $3 \
                   AND r.period_start > $4 AND r.reviewed_at IS NOT NULL), \
           EXISTS (SELECT 1 FROM payroll_payslips s CROSS JOIN LATERAL jsonb_array_elements(s.lines) AS l (line) \
                   WHERE s.tenant_id = $1 AND s.run_id = $2 AND l.line->>'code' = ANY($5)), \
           EXISTS (SELECT 1 FROM payroll_runs r WHERE r.tenant_id = $1 AND r.id = $2 AND r.wps_exported_at IS NOT NULL \
                   AND (r.reopened_at IS NULL OR r.wps_exported_at > r.reopened_at)), \
           EXISTS (SELECT 1 FROM payroll_late_joiners j WHERE j.tenant_id = $1 AND j.run_id = $2 AND j.taken_back_at IS NULL)",
    )
    .bind(tenant)
    .bind(run.id)
    .bind(run.legal_entity_id)
    .bind(run.period_start.as_naive())
    .bind(&settled_codes[..])
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check what keeps a run locked"))?;
    let by_hand = crate::outside_payments::any_standing(tx, run.id).await?;
    let in_transfer = crate::transfers::any_live(tx, run.id).await?;
    let blocker = if paid {
        Some((
            "A payment of this payroll run is recorded: it stays locked. Correct a payslip instead.",
            HAS_PAYMENTS,
        ))
    } else if in_transfer {
        Some((
            "A prepared transfer has salaries of this payroll run: it stays locked until that transfer is cancelled.",
            HAS_TRANSFER,
        ))
    } else if by_hand {
        Some((
            "An amount outside this payroll run is recorded as paid by hand: it stays locked until that record is taken back.",
            PAID_BY_HAND,
        ))
    } else if corrected {
        Some((
            "A payslip of this payroll run was corrected: it stays locked.",
            HAS_CORRECTIONS,
        ))
    } else if late {
        Some((
            "The pay of somebody who joined in this month was decided after the lock: the run stays locked. Take that decision back first.",
            HAS_LATE_JOINERS,
        ))
    } else if later_sent {
        Some((
            "A later payroll run of this legal entity was sent for approval: this one stays locked. Correct a payslip instead.",
            LATER_RUN_SENT,
        ))
    } else if settled {
        Some((
            "The lock of this payroll run deducted loan installments, penalties, custody charges or a court hold for good: it stays locked. Correct a payslip instead.",
            SETTLED_DEDUCTIONS,
        ))
    } else {
        None
    };
    let raises = if corrected {
        crate::corrections::raises_of_run(tx, run.id).await?
    } else {
        Vec::new()
    };
    Ok(InTheWay {
        blocker,
        bank_file_exported: exported,
        raises,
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
