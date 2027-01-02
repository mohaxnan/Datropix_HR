//! Deleting a payroll run that was never sent for approval (card T-0226): made for the wrong legal
//! entity or month, or tried out. Nobody outside HR has seen it, so nothing of it must stay in the way.
//!
//! [`delete`], in one transaction under the run's row lock: its entries with their files and its payslips
//! go, and everything it held for itself (loan installments, penalties, refunds of objections, custody charges) is free
//! again. What becomes free belongs into the next run of that person, so every later run that was
//! calculated with him asks for a new calculation. A later run that was already sent is left alone: its
//! lock calculates again and refuses it ([`crate::inputs`]). One audit row keeps what the run was.
//!
//! [`preview`] says all of this before: it does the same and rolls back, so it cannot differ.
//!
//! A run that was ever sent stays for good, also when it came back: somebody decided on its figures.
//! `reviewed_at` and `approval_request_id` are written when it is sent and never cleared; the trigger of
//! migration 0058 checks the same again, with the approval request itself.
//!
//! What the run pays or takes of payslip corrections (T-0203) and of months since somebody joined stands only in the lines of its payslips:
//! with them gone it is owed again, so [`take_apart`] reads whose it is before it deletes them.

use std::collections::BTreeSet;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::AppError;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::entry_files::ENTRY_OWNER_TYPE;
use crate::runs::{PayrollRun, RunStatus, lock_status, not_open};
use crate::{Payroll, RUN_MANAGE, conflict, query_failed};

pub const RUN_DELETED: Action = Action::new("payroll.run.delete");

/// 409 detail code: the run is open again now, but it was sent for approval before.
pub const WAS_SENT: &str = "WAS_SENT";

/// What deleting a run takes away and sets free.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollRunDeletion {
    pub run_id: Uuid,
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`
    pub month: String,
    pub status: RunStatus,
    /// People with a payslip in the run; 0 for a draft.
    pub people: i64,
    /// One-off entries typed into the run. They are gone for good.
    pub entries: i64,
    /// Files of these entries, also those still being checked.
    pub files: i64,
    /// Loan and advance installments that are free for the next run.
    pub loan_installments: i64,
    /// Loans this run was to pay out; the next one does (T-0279 S5). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub loan_payouts: i64,
    /// Penalties that are free for the next run.
    pub penalties: i64,
    /// Refunds after an objection that are owed again.
    pub refunds: i64,
    /// Charges for damaged or lost custody items that are free for the next run.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub custody_charges: i64,
    /// Corrections of earlier payslips that the run pays or takes back, in full or in part: that amount is
    /// owed again.
    pub corrections: i64,
    /// People for whom the run pays months since they joined, whose runs were locked without them: they are owed again
    /// (T-0280 S7). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub late_joiners: i64,
    /// Changed attendance days of earlier months that the run pays or takes. They wait again, and no other run takes
    /// one whose salary month is this one: make the run again, or it stays in the list of open differences (T-0231).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub attendance_differences: i64,
    /// The runs of later months, not locked, with a payslip of somebody for whom something becomes
    /// free: oldest first. A CALCULATED one must be calculated again; one that was sent or approved is
    /// refused when it is locked, when the pay is different then.
    pub later_runs: Vec<LaterRun>,
}

/// A run of a later month that the deletion touches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LaterRun {
    pub run_id: Uuid,
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`
    pub month: String,
    pub status: RunStatus,
    /// People in it for whom something becomes free.
    pub people: i64,
}

/// What [`delete`] would do, for the screen to show before the confirmation. The same right and the
/// same refusals; nothing is changed.
pub async fn preview(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<PayrollRunDeletion, AppError> {
    let (mut tx, run) = deletable(module, caller, run_id).await?;
    let would = take_apart(&mut tx, caller, &RequestMeta::default(), &run).await?;
    tx.rollback().await?;
    Ok(would)
}

/// Needs `payroll.run.manage`. 404 for an unknown run, so also for one that was deleted a moment ago;
/// 409 `status` RUN_NOT_OPEN (sent, approved or locked) or [`WAS_SENT`]; 409 `run` SKIP_ITEMS_CLOSED (q828-6) or
/// SKIP_MOVED_LOANS (an installment that an earlier skip of this month moved still waits, T-0279). A
/// calculation, a change of an
/// entry or a second deletion at the same moment waits for the row lock and then finds no run.
/// Audited.
pub async fn delete(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
) -> Result<(), AppError> {
    let (mut tx, run) = deletable(module, caller, run_id).await?;
    // They would go with the run; counted for the audit row.
    let notes = crate::run_notes::delete_of_run(&mut tx, run.id).await?;
    let done = take_apart(&mut tx, caller, meta, &run).await?;
    let later: Vec<Uuid> = done.later_runs.iter().map(|later| later.run_id).collect();
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RUN_DELETED,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: Some(json!({
                "month": run.month, "legal_entity_id": run.legal_entity_id, "status": run.status,
                "employee_count": run.employee_count, "gross_total": run.gross_total,
                "deduction_total": run.deduction_total, "net_total": run.net_total,
                "employer_contribution_total": run.employer_contribution_total,
                "entries": done.entries, "files": done.files, "notes_removed": notes,
                "loan_installments_released": done.loan_installments, "loan_payouts_released": done.loan_payouts,
                "disciplinary_penalties_released": done.penalties,
                "refunds_released": done.refunds, "custody_charges_released": done.custody_charges,
                "corrections_released": done.corrections, "late_joiners_released": done.late_joiners,
                "attendance_differences_released": done.attendance_differences,
                "later_run_ids": later,
            })),
            after: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The run, held, for a caller who may delete it.
async fn deletable(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<(TenantTx, PayrollRun), AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    // This run and every open one, by id and at once, as a change of an entry name locks them: the later
    // runs are marked below, and two such actions at the same moment never wait for each other.
    sqlx::query(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND (id = $2 OR status IN ('DRAFT', 'CALCULATED')) \
         ORDER BY id FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("lock open payroll runs"))?;
    let run = lock_status(&mut tx, run_id).await?;
    if !run.status.is_open() {
        return Err(not_open());
    }
    if run.reviewed_at.is_some() || run.approval_request_id.is_some() {
        return Err(conflict(
            "This payroll run was sent for approval before, so it is kept.",
            "status",
            WAS_SENT,
        ));
    }
    // T-0244 S5 (q828-6): what HR settled or gave up when this month was skipped points at this run, and its next
    // calculation leaves it out; deleting the run would lose both.
    if crate::skip_items::has_closed(&mut tx, run.id).await? {
        return Err(conflict(
            "Items of an earlier skip of this month were settled outside or given up, so this run is kept.",
            "run",
            crate::skip_items::SKIP_ITEMS_CLOSED,
        ));
    }
    // T-0279: without this run nothing would list these installments again, so one taken outside could not be recorded
    // and the added month would deduct it a second time. Read after the run is locked. The loan is not: an undo that is
    // not committed yet still counts as waiting (refused, never too early), and one that starts now takes the runs
    // first, so it answers PAYROLL_BUSY.
    if crate::skip_items::moved_waits(&mut tx, run.id).await? {
        return Err(conflict(
            "This month was skipped before, and loan installments moved to the end of their loans because of it. Skip \
             the month again, or take the skip back on the loan and then delete the run.",
            "run",
            crate::skip_items::SKIP_MOVED_LOANS,
        ));
    }
    Ok((tx, run))
}

/// Everything [`delete`] does but the audit row and the commit.
async fn take_apart(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run: &PayrollRun,
) -> Result<PayrollRunDeletion, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let installments = loans::payroll::release_run(tx, run.id).await?;
    let payouts = loans::run_payout::release(tx, run.id).await?;
    let requests = crate::trip_pay::release(tx, run.id).await?;
    let held = discipline::payroll::release_run(tx, run.id).await?;
    let charges = custody::payroll::release_run(tx, run.id).await?;
    let corrected = crate::corrections::held_by_run(tx, run.id).await?;
    let late = crate::late_joiners::paid_by_run(tx, run.id).await?;
    let late: BTreeSet<Uuid> = late.into_iter().map(|(employee, _)| employee).collect();
    let differences = crate::attendance_difference::held_by_run(tx, run.id).await?;
    let freed: BTreeSet<Uuid> = installments
        .iter()
        .chain(&payouts)
        .chain(&requests.trips)
        .chain(&requests.tickets)
        .chain(&held.penalties)
        .chain(&held.refunds)
        .chain(&charges)
        .chain(&corrected)
        .chain(&late)
        .copied()
        .collect();
    let entries: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM payroll_run_entries WHERE tenant_id = $1 AND run_id = $2 RETURNING id",
    )
    .bind(tenant)
    .bind(run.id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("delete the entries of a run"))?;
    let mut files = 0;
    for entry in &entries {
        files += files::lifecycle::remove_of_record(
            tx,
            &Actor::from_principal(&caller.principal),
            Some(caller.principal.membership_id),
            meta,
            ENTRY_OWNER_TYPE,
            *entry,
        )
        .await?;
    }
    let payslips = sqlx::query("DELETE FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2")
        .bind(tenant)
        .bind(run.id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("delete the payslips of a run"))?
        .rows_affected();
    sqlx::query("DELETE FROM payroll_runs WHERE tenant_id = $1 AND id = $2")
        .bind(tenant)
        .bind(run.id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("delete payroll run"))?;
    let freed: Vec<Uuid> = freed.into_iter().collect();
    let later_runs = ask_later_runs(tx, run.period_start.as_naive(), &freed).await?;
    Ok(PayrollRunDeletion {
        run_id: run.id,
        legal_entity_id: run.legal_entity_id,
        month: run.month.clone(),
        status: run.status,
        people: count(payslips),
        entries: count(entries.len()),
        files: count(files),
        loan_installments: count(installments.len()),
        loan_payouts: count(payouts.len()),
        penalties: count(held.penalties.len()),
        refunds: count(held.refunds.len()),
        custody_charges: count(charges.len()),
        corrections: count(corrected.len()),
        late_joiners: count(late.len()),
        attendance_differences: differences,
        later_runs,
    })
}

fn count(number: impl TryInto<i64>) -> i64 {
    number.try_into().unwrap_or(i64::MAX)
}

/// The later runs with a payslip of `people`; those that are only calculated ask for a new calculation.
/// The open ones are held already ([`deletable`]).
async fn ask_later_runs(
    tx: &mut TenantTx,
    after: NaiveDate,
    people: &[Uuid],
) -> Result<Vec<LaterRun>, AppError> {
    if people.is_empty() {
        return Ok(Vec::new());
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let rows: Vec<(Uuid, Uuid, NaiveDate, String, i64)> = sqlx::query_as(
        "SELECT r.id, r.legal_entity_id, r.period_start, r.status, count(*) FROM payroll_runs r \
         JOIN payroll_payslips p ON p.tenant_id = r.tenant_id AND p.run_id = r.id AND p.employee_id = ANY($3) \
         WHERE r.tenant_id = $1 AND r.period_start > $2 AND r.status <> 'LOCKED' \
         GROUP BY r.id, r.legal_entity_id, r.period_start, r.status ORDER BY r.period_start, r.id",
    )
    .bind(tenant)
    .bind(after)
    .bind(people)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read later runs"))?;
    let mut later = Vec::with_capacity(rows.len());
    for (run_id, legal_entity_id, start, status, people) in rows {
        later.push(LaterRun {
            run_id,
            legal_entity_id,
            month: format!("{:04}-{:02}", start.year(), start.month()),
            status: RunStatus::from_db(&status).ok_or_else(AppError::internal)?,
            people,
        });
    }
    let calculated: Vec<Uuid> = later
        .iter()
        .filter(|run| run.status == RunStatus::Calculated)
        .map(|run| run.run_id)
        .collect();
    sqlx::query(
        "UPDATE payroll_runs SET needs_recalculation = true WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tenant)
    .bind(&calculated)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("mark later runs for recalculation"))?;
    Ok(later)
}
