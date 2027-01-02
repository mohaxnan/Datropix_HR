//! The post-approval action (card T-0122): the approvals engine publishes `request.approved` /
//! `request.rejected` / `request.cancelled` in the deciding transaction; the worker fans each one
//! out to the job [`DECISION_JOB`]. APPROVED = the human confirmation: the settlement becomes
//! CONFIRMED and the employee's outstanding loans (the installments no payroll run holds) are
//! settled by it, in the same transaction. REJECTED / CANCELLED bring it back to DRAFT so HR can
//! fix and re-send it.
//!
//! The loan deduction is frozen at submit; at approval the free loan balance is read again (loans
//! locked). If it differs — a payroll run took an installment meanwhile, or a new loan became
//! ACTIVE — the approval does NOT confirm: the settlement goes back to DRAFT with the warning
//! [`LOANS_CHANGED`] and no loan is touched (no double deduction, no loan closed unpaid).
//!
//! The same holds for the custody (T-0125): if the un-returned custody at approval is not exactly
//! the list resolved at submit, the settlement goes back to DRAFT with [`CUSTODY_CHANGED`]. On
//! confirmation those items are closed, charged or waived (T-0154), so the employee can be cleared.
//!
//! And for the wage (T-0280 S4a): another amount entered for the last working day than at submit sends it back to DRAFT with
//! [`settlements::WAGE_CHANGED`], so nobody is settled with a wage that left out an allowance. A formula changed
//! since does not: a settlement keeps its rules once sent (ADR-0018, point 7).
//!
//! And for the annual leave balance it pays (T-0153 q1190-7): another one than at submit sends it back to DRAFT with
//! [`open_leaves::BALANCE_CHANGED`]. It can be corrected by hand since. A leave that is still open does the same with
//! [`open_leaves::LEAVE_WAITING`]; only a settlement sent before open leaves stopped the sending has one.
//!
//! And for months still owed from before (T-0280 S7): while one is left the settlement goes back to DRAFT with
//! [`crate::earlier_months::EARLIER_MONTH_OWED`].
//!
//! And for the attendance differences it takes or leaves out (T-0290): they are priced again. Another one, or another amount, sends it back to
//! DRAFT with [`settlement_differences::DIFFERENCES_CHANGED`]. At the confirmation each gets its final decision on its sheet; back to DRAFT the
//! runs and sheets may have them again.
//!
//! And for the last salary (T-0290 S-F1): its months are worked out again, and another amount sends it back to DRAFT with
//! [`last_salary::CHANGED`]. At the confirmation the penalties and custody charges in them count as deducted; back to DRAFT the runs have him again. A month
//! whose run closed since the sending stands as it was sent, and the confirmed settlement keeps [`last_salary::RUN_CLOSED`] (q1138-13).
//!
//! Idempotent: a settlement that is no longer PENDING_APPROVAL with that request is left alone (the
//! row is locked while the job decides). Events of other modules are ignored.

use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind};
use serde::Deserialize;
use uuid::Uuid;

use crate::earlier_months::{self, EARLIER_MONTH_OWED};
use crate::settlements::{self, SettlementStatus};
use crate::{Eos, MODULE, exit_close, last_salary, open_leaves, settlement_differences};

/// The job every approvals decision event is fanned out to.
pub const DECISION_JOB: JobKind = JobKind::from_static("eos.settlement.decided");

/// The job applied a decision (T-0223).
pub const DECIDED: audit::Action = audit::Action::new("eos.settlement.decide");

#[derive(Debug, Deserialize)]
struct Payload {
    event_type: String,
    event: Event,
}

#[derive(Debug, Deserialize)]
struct Event {
    request_id: Uuid,
    module: Option<String>,
    entity_ref: Option<Uuid>,
}

/// The warning set when an approval found the loan balance changed since submit (QA B1, PR #295):
/// the settlement went back to DRAFT and must be recalculated and re-sent.
pub const LOANS_CHANGED: &str = "LOANS_CHANGED";
/// A payslip that is not paid yet carries a loan to him, so what he owes is not final (T-0279 S5).
pub const LOAN_PAYOUT_IN_PAYROLL: &str = "LOAN_PAYOUT_IN_PAYROLL";

/// The warning set when an approval found the un-returned custody changed since submit (T-0125):
/// the settlement went back to DRAFT; HR resolves the custody again and re-sends it.
pub const CUSTODY_CHANGED: &str = "CUSTODY_CHANGED";

/// The same assignments, in any order.
fn same_items(a: &[Uuid], b: &[Uuid]) -> bool {
    let (mut a, mut b) = (a.to_vec(), b.to_vec());
    a.sort_unstable();
    b.sort_unstable();
    a == b
}

/// What a decision event did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    Moved(SettlementStatus),
    /// Not an eos event, unknown settlement, or already decided.
    Ignored,
}

/// The [`DECISION_JOB`] handler (registered and subscribed in `bins/worker`).
#[derive(Clone)]
pub struct DecisionHandler {
    /// Works the last salary out again.
    pub module: Eos,
}

impl JobHandler for DecisionHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move { apply(&self.module, job).await.map(|_| ()) })
    }
}

/// Applies one decision event (see the module docs).
pub async fn apply(module: &Eos, job: &JobContext) -> Result<Applied, JobFailure> {
    let payload: Payload = job.payload_as()?;
    let next = match payload.event_type.as_str() {
        "request.approved" => SettlementStatus::Confirmed,
        "request.rejected" | "request.cancelled" => SettlementStatus::Draft,
        _ => return Ok(Applied::Ignored),
    };
    let (Some(MODULE), Some(id)) = (payload.event.module.as_deref(), payload.event.entity_ref)
    else {
        return Ok(Applied::Ignored);
    };
    let mut tx = job.begin().await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    exit_close::lock_case_of(&mut tx, id)
        .await
        .map_err(|_| JobFailure::retry("lock the exit case failed"))?;
    let current: Option<(String, Uuid, i64, serde_json::Value)> = sqlx::query_as(
        "SELECT status, employee_id, loan_deduction, calculation FROM eos_settlements WHERE tenant_id = $1 \
         AND id = $2 AND approval_request_id = $3 FOR UPDATE",
    )
    .bind(tenant)
    .bind(id)
    .bind(payload.event.request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let Some((status, employee_id, frozen_deduction, calculation)) = current else {
        return Ok(Applied::Ignored);
    };
    if status != SettlementStatus::PendingApproval.db_value() {
        return Ok(Applied::Ignored);
    }
    let mut next = next;
    let mut warning: Option<&str> = None;
    let mut exit_items = Vec::new();
    // A settlement sent before the release that takes them says nothing about them.
    let knows_attendance = calculation.get("attendance").is_some();
    if next == SettlementStatus::Confirmed && knows_attendance {
        // Before the loans, as whoever locks a run does (q1142-5).
        payroll::settlement_differences::hold(&mut tx, employee_id, false)
            .await
            .map_err(|_| JobFailure::retry("hold the attendance sheets failed"))?;
    }
    if next == SettlementStatus::Confirmed {
        // The loan deduction was fixed at submit. If the free balance moved since (a payroll run
        // now holds an installment, or a new loan became ACTIVE), confirming would deduct twice or
        // close a loan unpaid: send the settlement back to DRAFT for recalculation instead.
        let paying = loans::run_payout::on_unpaid_payslip(&mut tx, employee_id)
            .await
            .map_err(|_| JobFailure::retry("read loans on payslips failed"))?;
        let now = loans::settlement::lock_outstanding_of(&mut tx, employee_id)
            .await
            .map_err(|_| JobFailure::retry("read outstanding loans failed"))?;
        if now.free != frozen_deduction {
            next = SettlementStatus::Draft;
            warning = Some(LOANS_CHANGED);
        } else if paying {
            next = SettlementStatus::Draft;
            warning = Some(LOAN_PAYOUT_IN_PAYROLL);
        }
    }
    if next == SettlementStatus::Confirmed {
        // The custody resolution (charges / override) was fixed at submit for the items then
        // outstanding (T-0125). If the un-returned custody is no longer exactly that list — an item
        // was assigned (not charged, not waived) or returned (charged for nothing) — send the
        // settlement back to DRAFT instead of confirming.
        exit_items = settlements::frozen_custody(calculation)
            .ok_or_else(|| JobFailure::retry("decode settlement calculation failed"))?;
        let frozen: Vec<Uuid> = exit_items.iter().map(|item| item.assignment_id).collect();
        let now: Vec<Uuid> = custody::clearance::outstanding_of(&mut tx, employee_id)
            .await
            .map_err(|_| JobFailure::retry("read outstanding custody failed"))?
            .into_iter()
            .map(|item| item.assignment_id)
            .collect();
        if !same_items(&frozen, &now) {
            next = SettlementStatus::Draft;
            warning = Some(CUSTODY_CHANGED);
        }
    }
    if next == SettlementStatus::Confirmed {
        // The wage was fixed at submit. A settlement sent before the allowances beyond the contract counted, or whose
        // wage changed since, would pay another amount than is owed (T-0280 S4a).
        let settlement = settlements::load(&mut tx, id)
            .await
            .map_err(|_| JobFailure::retry("read settlement failed"))?
            .ok_or_else(|| JobFailure::retry("read settlement failed"))?;
        if settlements::wage_changed(&mut tx, &settlement)
            .await
            .map_err(|_| JobFailure::retry("read the last wage failed"))?
        {
            next = SettlementStatus::Draft;
            warning = Some(settlements::WAGE_CHANGED);
        } else if let Some(code) = open_leaves::stops_confirming(&mut tx, &settlement)
            .await
            .map_err(|_| JobFailure::retry("read the leaves failed"))?
        {
            next = SettlementStatus::Draft;
            warning = Some(code);
        }
    }
    if next == SettlementStatus::Confirmed {
        // The approval asked already (`EarlierMonthsGuard`): a month became open since, or a deployment approved without the guard.
        let owed = payroll::late_joiners::owed_to(&mut tx, employee_id)
            .await
            .map_err(|_| JobFailure::retry("read the months owed failed"))?;
        if earlier_months::stops_confirming(&owed) {
            next = SettlementStatus::Draft;
            warning = Some(EARLIER_MONTH_OWED);
        }
    }
    if next == SettlementStatus::Confirmed && knows_attendance {
        // No run and no sheet touched these days since the sending, but the days themselves can have changed.
        let unread = |_| JobFailure::retry("read the attendance differences failed");
        let sent = settlements::load(&mut tx, id)
            .await
            .map_err(unread)?
            .ok_or_else(|| JobFailure::retry("read settlement failed"))?;
        let now = payroll::settlement_differences::lines(&mut tx, employee_id, Some(id))
            .await
            .map_err(unread)?;
        if payroll::settlement_differences::moved(&sent.attendance_lines, &now) {
            next = SettlementStatus::Draft;
            warning = Some(settlement_differences::DIFFERENCES_CHANGED);
        }
    }
    // Of the sending: what it gives back or takes.
    let of_salary = settlements::load(&mut tx, id)
        .await
        .map_err(|_| JobFailure::retry("read settlement failed"))?
        .ok_or_else(|| JobFailure::retry("read settlement failed"))?;
    if next == SettlementStatus::Confirmed
        && last_salary::changed_since_sent(module, &mut tx, &of_salary)
            .await
            .map_err(|_| JobFailure::retry("work out the last salary failed"))?
    {
        next = SettlementStatus::Draft;
        warning = Some(last_salary::CHANGED);
    }
    if next == SettlementStatus::Confirmed
        && payroll::last_salary::closed_since(&mut tx, employee_id, &of_salary.salary_kept)
            .await
            .map_err(|_| JobFailure::retry("read the runs of the last salary failed"))?
    {
        warning = Some(last_salary::RUN_CLOSED);
    }
    sqlx::query(
        "UPDATE eos_settlements SET status = $3, \
         confirmed_at = CASE WHEN $3 = 'CONFIRMED' THEN now() ELSE confirmed_at END, \
         warnings = CASE WHEN $4::text IS NULL OR $4 = ANY(warnings) OR cardinality(warnings) >= 20 \
                         THEN warnings ELSE array_append(warnings, $4::text) END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(id)
    .bind(next.db_value())
    .bind(warning)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    if next == SettlementStatus::Draft {
        payroll::settlement_differences::release(&mut tx, id)
            .await
            .map_err(|_| JobFailure::retry("give back the attendance differences failed"))?;
        payroll::last_salary::release(&mut tx, employee_id, &of_salary.salary_kept)
            .await
            .map_err(|_| JobFailure::retry("give back the last salary failed"))?;
    } else if knows_attendance {
        payroll::settlement_differences::settle(&mut tx, id, employee_id)
            .await
            .map_err(|_| JobFailure::retry("settle the attendance differences failed"))?;
    }
    if next == SettlementStatus::Confirmed {
        let whose = (id, employee_id);
        let taken = payroll::last_salary::settle(&mut tx, whose, &of_salary.salary_kept)
            .await
            .map_err(|_| JobFailure::retry("settle the last salary failed"))?;
        if !taken {
            // Given up or taken between the two reads: the retry works it out again.
            return Err(JobFailure::retry(
                "a penalty or charge moved during confirmation",
            ));
        }
        let settled = loans::settlement::settle_for_eos(&mut tx, employee_id, id)
            .await
            .map_err(|_| JobFailure::retry("settle loans failed"))?;
        if settled != frozen_deduction {
            // Belt and braces: never commit a confirmation that settles another amount than the
            // one deducted; the retry re-reads the balance and sends the settlement back to DRAFT.
            return Err(JobFailure::retry("loan balance moved during confirmation"));
        }
        let today = approvals::saudi_date(chrono::Utc::now());
        let closed = custody::exit::settle(&mut tx, employee_id, &exit_items, today)
            .await
            .map_err(|_| JobFailure::retry("settle custody failed"))?;
        if closed != exit_items.len() {
            // Returned or handed over between the two reads: the retry compares again.
            return Err(JobFailure::retry("custody moved during confirmation"));
        }
    }
    if next == SettlementStatus::Confirmed {
        // Nothing to pay (net 0): the case of this settlement has nothing left to wait for (T-0290 S-H).
        let confirmed = settlements::load(&mut tx, id)
            .await
            .map_err(|_| JobFailure::retry("read settlement failed"))?
            .ok_or_else(|| JobFailure::retry("read settlement failed"))?;
        let by = (&audit::Actor::System, &audit::RequestMeta::default());
        exit_close::settled(&mut tx, by, &confirmed)
            .await
            .map_err(|_| JobFailure::retry("complete exit case failed"))?;
    }
    audit::record_decision(
        &mut tx,
        DECIDED,
        ("eos_settlement", id),
        &status,
        next.db_value(),
    )
    .await
    .map_err(|_| JobFailure::retry("audit of the decision failed"))?;
    tx.commit().await?;
    tracing::info!(settlement_id = %id, status = next.db_value(), "eos settlement decided");
    Ok(Applied::Moved(next))
}

fn failed(error: sqlx::Error) -> JobFailure {
    db::DbError::from(error).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custody_lists_compare_as_sets() {
        let (a, b, c) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        assert!(same_items(&[], &[]));
        assert!(same_items(&[a, b], &[b, a]));
        assert!(!same_items(&[a, b], &[a]));
        assert!(!same_items(&[a], &[a, c]));
        assert!(!same_items(&[a, b], &[a, c]));
    }
}
