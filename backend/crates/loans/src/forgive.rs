//! The company forgives what is left of a loan (T-0279 S4, migration 0145): it is no longer owed, and it was never paid. It stands as
//! [`crate::loans::Loan::forgiven`], beside `repaid` and never in it.
//!
//! Always the whole rest, and only while the loan is paid out and not closed. An installment in a run that is only calculated leaves
//! it, and that run asks for a new calculation; what a run holds that was sent, approved or locked, or whose bank file was exported,
//! is never touched and is still deducted.
//!
//! An own right, `loans.loan.forgive`, which no ready role holds; never one's own loan; always with a reason. The history keeps who,
//! when, why and how much. Nothing forgives by itself, and nothing takes it back.

use std::collections::BTreeSet;

use access::Caller;
use audit::{Action, Actor, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, Money};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::lifecycle::{
    Event, answer, audit_change, bump_version, check_reason, check_version, lock_with_schedule,
    month_of, record_event,
};
use crate::loans::{
    CompletedVia, InstallmentStatus, Loan, LoanInstallment, LoanStatus, complete_if_done,
    require_repaying,
};
use crate::schedule::month_start;
use crate::{
    LOAN_FORGIVE, Loans, PayRun, conflict, notices, payroll_busy, query_failed, repeat,
    require_on_employee,
};

pub const LOAN_FORGIVEN: Action = Action::new("loans.loan.forgive");
/// 409 `status`: runs that do not change any more hold every open installment.
pub const NOTHING_TO_FORGIVE: &str = "NOTHING_TO_FORGIVE";

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ForgiveInput {
    /// 10–300 characters. It stands in the history of the loan, where the employee reads it. Never logged.
    pub reason: String,
    /// The loan's `schedule_version` the caller saw (409 STALE otherwise).
    pub schedule_version: i32,
    /// A UUID made once per opened form and sent again with every retry: it is forgiven once, and a repeat by the same person
    /// answers with that amount and the loan as it is now, also when `schedule_version` is another one. With another reason or for
    /// another loan: 409 `idempotency_key` KEY_REUSED.
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
}

/// The outcome of [`forgive`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanForgiving {
    /// What was forgiven now.
    pub forgiven_amount: Money,
    /// What a payroll run holds: not forgiven, that run deducts it.
    pub left_in_payroll: Money,
    pub loan: Loan,
    /// True when the `idempotency_key` was used before, so nothing was forgiven again. Left out otherwise.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub repeated: bool,
}

/// An installment that is forgiven.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Row {
    month: NaiveDate,
    seq: i32,
    amount: i64,
}

/// The open installments no run keeps, by month then seq. 409 PAYROLL_BUSY when a run took one just now.
fn forgivable(installments: &[LoanInstallment], runs: &[PayRun]) -> Result<Vec<Row>, AppError> {
    let mut rows = Vec::new();
    for row in installments {
        if row.status != InstallmentStatus::Scheduled {
            continue;
        }
        if let Some(holder) = row.payroll_run_id {
            let run = runs.iter().find(|run| run.id == holder);
            let run = run.ok_or_else(payroll_busy)?;
            // After the bank file of a reopened run went out, the bank may have paid what it says.
            if !run.open || run.bank_file {
                continue;
            }
        }
        rows.push(Row {
            month: month_of(row)?,
            seq: row.seq,
            amount: row.amount.halalas(),
        });
    }
    rows.sort_by_key(|row| (row.month, row.seq));
    Ok(rows)
}

/// Writes `rows` as forgiven; the caller holds the locks.
async fn write(tx: &mut TenantTx, loan: &Loan, rows: &[Row]) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let seqs: Vec<i32> = rows.iter().map(|row| row.seq).collect();
    sqlx::query(
        "UPDATE loan_installments SET payroll_run_id = NULL WHERE tenant_id = $1 AND loan_id = $2 AND seq = ANY($3) \
         AND status = 'SCHEDULED' AND payroll_run_id IS NOT NULL",
    )
    .bind(tenant)
    .bind(loan.id)
    .bind(&seqs)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("take forgiven installments out of a run"))?;
    let forgiven = sqlx::query(
        "UPDATE loan_installments SET status = 'FORGIVEN', closed_at = now() \
         WHERE tenant_id = $1 AND loan_id = $2 AND seq = ANY($3) AND status = 'SCHEDULED' AND payroll_run_id IS NULL",
    )
    .bind(tenant)
    .bind(loan.id)
    .bind(&seqs)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("forgive installments"))?;
    if forgiven.rows_affected() != u64::try_from(seqs.len()).unwrap_or(u64::MAX) {
        // Cannot happen with the row locks: what the history says must be what is stored.
        return Err(AppError::internal());
    }
    bump_version(tx, loan.id).await?;
    Ok(())
}

/// Forgives what is left of a loan. Needs `loans.loan.forgive` on the employee, never one's own loan (400 `loan_id` OWN_LOAN). 400
/// `reason` LENGTH; 409 `status` NOT_DISBURSED / NOT_ACTIVE / [`NOTHING_TO_FORGIVE`], `schedule_version` STALE, `change_request_id`
/// APPROVED_REQUEST_OPEN (an approved early payment waits to be recorded), `month` PAYROLL_BUSY, `idempotency_key` KEY_REUSED. The
/// loan is COMPLETED (FORGIVEN) when nothing is left. Audited; the employee is told (LOAN_FORGIVEN).
pub async fn forgive(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ForgiveInput,
) -> Result<LoanForgiving, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_FORGIVE).await?;
    let loan = lock_with_schedule(&mut tx, id).await?;
    require_on_employee(&mut tx, caller, LOAN_FORGIVE, loan.employee_id).await?;
    crate::forbid_own_loan(&mut tx, caller, loan.employee_id).await?;
    let reason = check_reason(&input.reason)?;
    let by = caller.principal.membership_id;
    let keyed = repeat::of_forgiving(input, id);
    if let Some(keyed) = &keyed
        && let Some(amount) = repeat::earlier_forgiving(&mut tx, keyed, by).await?
    {
        let now = answer(module, &mut tx, caller, id).await?;
        tx.commit().await?;
        return Ok(LoanForgiving {
            forgiven_amount: Money::from_halalas(amount),
            left_in_payroll: now.in_payroll,
            loan: now,
            repeated: true,
        });
    }
    require_repaying(&loan)?;
    check_version(&loan, input.schedule_version)?;
    crate::changes::refuse_beside_approved(&mut tx, id).await?;

    let mut from = month_start(module.today());
    let mut holders = BTreeSet::new();
    for row in &loan.installments {
        if row.status == InstallmentStatus::Scheduled {
            from = from.min(month_of(row)?);
            holders.extend(row.payroll_run_id);
        }
    }
    let holders: Vec<Uuid> = holders.into_iter().collect();
    // It never waits, so it is safe behind the lock of the loan (`PayrollMonths::hold_runs`).
    let runs = module
        .payroll_months
        .hold_runs(&mut tx, loan.employee_id, from, &holders)
        .await?;
    let rows = forgivable(&loan.installments, &runs)?;
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return Err(conflict(
            "Payroll runs that do not change any more hold every open installment.",
            "status",
            NOTHING_TO_FORGIVE,
        ));
    };
    let amount: i64 = rows.iter().map(|row| row.amount).sum();
    write(&mut tx, &loan, &rows).await?;
    record_event(
        &mut tx,
        id,
        Event {
            kind: "FORGIVEN",
            month: Some(first.month),
            to_month: Some(last.month),
            amount: Some(amount),
            count: i32::try_from(rows.len()).ok(),
            reason: Some(&reason),
            actor: Some(by),
            key: keyed.as_ref(),
            ..Event::default()
        },
    )
    .await?;
    module
        .payroll_months
        .recalculate(&mut tx, loan.employee_id, first.month, &runs)
        .await?;
    complete_if_done(&mut tx, &[id], CompletedVia::Forgiven).await?;
    let after = answer(module, &mut tx, caller, id).await?;
    if after.status == LoanStatus::Active {
        notices::forgiven(&mut tx, id, loan.employee_id, Some(after.schedule_version)).await?;
    }
    audit_change(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        LOAN_FORGIVEN,
        id,
        json!({ "status": loan.status, "outstanding": loan.outstanding }),
        json!({
            "status": after.status, "outstanding": after.outstanding, "forgiven_amount": amount,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(LoanForgiving {
        forgiven_amount: Money::from_halalas(amount),
        left_in_payroll: after.in_payroll,
        loan: after,
        repeated: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loans::InstallmentState;

    fn row(seq: i32, status: InstallmentStatus, run: Option<u128>) -> LoanInstallment {
        LoanInstallment {
            seq,
            due_month: format!("2027-{seq:02}"),
            amount: Money::from_halalas(10_000),
            status,
            payroll_run_id: run.map(Uuid::from_u128),
            closed_at: None,
            state: InstallmentState::Scheduled,
            schedule_version: 1,
            postponed_from_month: None,
            added_by_skip_id: None,
            early_payment: false,
        }
    }

    fn run(id: u128, open: bool, bank_file: bool) -> PayRun {
        PayRun {
            id: Uuid::from_u128(id),
            month: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
            open,
            sent: !open,
            trial: false,
            bank_file,
        }
    }

    #[test]
    fn what_a_closed_run_holds_is_never_forgiven() {
        use InstallmentStatus::{Deducted, Scheduled};
        let rows = [
            row(6, Scheduled, None),
            row(1, Deducted, Some(1)),
            row(2, Scheduled, Some(2)),
            row(3, Scheduled, Some(3)),
            row(4, Scheduled, Some(4)),
            row(5, Scheduled, None),
        ];
        // 2: sent, approved or locked. 3: reopened after its bank file went out. 4: only calculated.
        let runs = [
            run(2, false, false),
            run(3, true, true),
            run(4, true, false),
        ];
        let seqs: Vec<i32> = forgivable(&rows, &runs)
            .unwrap()
            .iter()
            .map(|row| row.seq)
            .collect();
        assert_eq!(seqs, [4, 5, 6]);
        // A run took one between the two reads.
        let error = forgivable(&rows, &runs[..2]).unwrap_err();
        assert_eq!(error.details[0].code, crate::PAYROLL_BUSY);
    }
}
