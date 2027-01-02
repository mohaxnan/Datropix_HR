//! The balance checked again when an approval approves a leave request (T-0116 q736-1).
//!
//! Submit checks the balance with the days of that moment. A holiday edit can count a PENDING request again
//! (`recount`): fewer holidays inside it give it more days, and the balance may no longer cover them. The approvals
//! engine asks [`BalanceGuard`] on every decision; the APPROVE of the last step of a leave request of an ACCRUAL
//! type is refused (409 `request_id` INSUFFICIENT_BALANCE) while what is left of the balance, the request's own
//! days counted, is below zero. REJECT and RETURN are never refused, and earlier steps pass: only the approval that
//! deducts the days is checked.
//!
//! [`SettlementGuard`] refuses the same approval while a final settlement that was sent or confirmed counted the days of the
//! request (409 `request_id` [`crate::cancel::SETTLED`]), by the rule that sending it follows (T-0153, q1190-2).

use std::sync::Arc;

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::law::BalanceRule;
use crate::requests::LeaveStatus;
use crate::{Leave, MODULE, conflict, query_failed};

/// The field code of the refusal.
pub const INSUFFICIENT_BALANCE: &str = "INSUFFICIENT_BALANCE";

/// The approvals decide guard of leave (wired by the composition root with the other modules' guards).
#[derive(Debug, Clone, Copy, Default)]
pub struct BalanceGuard;

/// [`BalanceGuard`], for every approvals engine that decides requests.
pub fn decide_guard() -> Arc<dyn approvals::DecideGuard> {
    Arc::new(BalanceGuard)
}

impl approvals::DecideGuard for BalanceGuard {
    fn check<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        attempt: approvals::DecideAttempt<'a>,
    ) -> approvals::GuardFuture<'a> {
        Box::pin(async move {
            let (Some(MODULE), approvals::requests::Decision::Approve, true, Some(leave_id)) = (
                attempt.module,
                attempt.decision,
                attempt.last_step,
                attempt.entity_ref,
            ) else {
                return Ok(());
            };
            match left_with(tx, leave_id).await? {
                Some(left_x100) if left_x100 < 0 => Err(conflict(
                    "The leave balance no longer covers the days of this request.",
                    "request_id",
                    INSUFFICIENT_BALANCE,
                )),
                _ => Ok(()),
            }
        })
    }
}

/// See the module docs.
#[derive(Clone)]
pub struct SettlementGuard {
    leave: Leave,
}

/// [`SettlementGuard`], for every approvals engine that decides requests. `leave` has the settlements.
pub fn settlement_guard(leave: Leave) -> Arc<dyn approvals::DecideGuard> {
    Arc::new(SettlementGuard { leave })
}

impl approvals::DecideGuard for SettlementGuard {
    fn check<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        attempt: approvals::DecideAttempt<'a>,
    ) -> approvals::GuardFuture<'a> {
        Box::pin(async move {
            let (Some(MODULE), approvals::requests::Decision::Approve, true, Some(leave_id)) = (
                attempt.module,
                attempt.decision,
                attempt.last_step,
                attempt.entity_ref,
            ) else {
                return Ok(());
            };
            let waiting = crate::requests::load(tx, leave_id)
                .await?
                .filter(|request| request.status == LeaveStatus::Pending);
            let Some(request) = waiting else {
                return Ok(());
            };
            let employee = people::directory::employee_facts(tx, request.employee_id)
                .await?
                .ok_or_else(AppError::internal)?;
            crate::cancel::refuse_settled_leave(&self.leave, tx, &employee, &request, false)
                .await
                .map_err(crate::change_decision::to_approver)
        })
    }
}

/// What is left of the balance of a PENDING leave request's type, in hundredths of a day, with the request's own
/// days already taken off (they are part of `pending`), checked as submit checks it (from the start to the last
/// day, or the leave year for `FULL_YEAR`). `None` when the request is not PENDING (or unknown) or its type keeps
/// no balance.
pub async fn left_with(tx: &mut TenantTx, leave_id: Uuid) -> Result<Option<i64>, AppError> {
    let row: Option<(Uuid, String, NaiveDate, NaiveDate)> = sqlx::query_as(
        "SELECT employee_id, leave_type_code, start_date, end_date FROM leave_requests \
         WHERE tenant_id = $1 AND id = $2 AND status = 'PENDING'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(leave_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read leave request for approval"))?;
    let Some((employee_id, code, start, end)) = row else {
        return Ok(None);
    };
    let Some(leave_type) = crate::types::version_at(tx, &code, start).await? else {
        return Ok(None);
    };
    if leave_type.balance_rule != BalanceRule::Accrual {
        return Ok(None);
    }
    let Some(employee) = people::directory::employee_facts(tx, employee_id).await? else {
        return Ok(None);
    };
    let (balance, _) =
        crate::requests::request_balance(tx, &employee, &leave_type, start, end).await?;
    Ok(Some(balance.available_x100))
}
