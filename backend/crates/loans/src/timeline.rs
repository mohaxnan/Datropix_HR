//! The loan's history (card T-0154, spec 13 §5): built from the loan row (requested, decided,
//! completed), its installments (deducted by payroll, settled by the end-of-service settlement) and
//! `loan_events` (payment and its corrections, shift, postpone, reschedule, early payment, cancel,
//! change requests).
//! Oldest first. Needs `loans.loan.read` on the employee.

use access::Caller;
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, Money, Timestamp};
use serde::Serialize;
use uuid::Uuid;

use crate::loans::{InstallmentStatus, LoanStatus, format_month, load};
use crate::{LOAN_READ, Loans, query_failed, require_on_employee};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanEventKind {
    Requested,
    Approved,
    Rejected,
    Cancelled,
    Disbursed,
    DisbursementCorrected,
    Shifted,
    InstallmentDeducted,
    Postponed,
    Rescheduled,
    SettledEarly,
    SettledEos,
    Completed,
    ChangeRequested,
    ChangeDecided,
    ChangeClosed,
    /// The month takes 0; its installment comes after the last month (T-0279).
    MonthSkipped,
    SkipUndone,
    /// The amount of one month; the last installment took the difference.
    AmountChanged,
    /// From now on it is paid with his next payroll run (T-0279 S5).
    PayoutSetInRun,
    /// From now on it is paid by hand.
    PayoutSetOutside,
    /// The payment of the salary it was paid with was taken back: it waits again.
    PayoutUndone,
}

impl LoanEventKind {
    pub(crate) fn from_db(value: &str) -> Option<Self> {
        match value {
            "DISBURSED" => Some(LoanEventKind::Disbursed),
            "DISBURSEMENT_CORRECTED" => Some(LoanEventKind::DisbursementCorrected),
            "SHIFTED" => Some(LoanEventKind::Shifted),
            "POSTPONED" => Some(LoanEventKind::Postponed),
            "RESCHEDULED" => Some(LoanEventKind::Rescheduled),
            "SETTLED_EARLY" => Some(LoanEventKind::SettledEarly),
            "CANCELLED" => Some(LoanEventKind::Cancelled),
            "CHANGE_REQUESTED" => Some(LoanEventKind::ChangeRequested),
            "CHANGE_DECIDED" => Some(LoanEventKind::ChangeDecided),
            "CHANGE_CLOSED" => Some(LoanEventKind::ChangeClosed),
            "MONTH_SKIPPED" => Some(LoanEventKind::MonthSkipped),
            "SKIP_UNDONE" => Some(LoanEventKind::SkipUndone),
            "AMOUNT_CHANGED" => Some(LoanEventKind::AmountChanged),
            "PAYOUT_SET_IN_RUN" => Some(LoanEventKind::PayoutSetInRun),
            "PAYOUT_SET_OUTSIDE" => Some(LoanEventKind::PayoutSetOutside),
            "PAYOUT_UNDONE" => Some(LoanEventKind::PayoutUndone),
            _ => None,
        }
    }
}

/// One thing that happened to a loan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanTimelineEntry {
    pub at: Timestamp,
    pub kind: LoanEventKind,
    /// `YYYY-MM` the event is about (the installment month, the old first month).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub month: Option<String>,
    /// `YYYY-MM` it moved to (POSTPONED, SHIFTED, RESCHEDULED, MONTH_SKIPPED); SKIP_UNDONE: the added month that
    /// went; AMOUNT_CHANGED: the month that took the difference.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub to_month: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    /// SHIFTED: months; POSTPONED: installments; RESCHEDULED: new installment count.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub count: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub change_request_id: Option<Uuid>,
    /// AMOUNT_CHANGED: the amount before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount_before: Option<Money>,
    /// Who skipped the month, took the skip back or changed the amount (those three kinds only). Left out in the
    /// employee's view of his own loan, and for a user without an employee record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<EmployeeRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanTimeline {
    pub items: Vec<LoanTimelineEntry>,
}

fn entry(at: DateTime<Utc>, kind: LoanEventKind) -> LoanTimelineEntry {
    LoanTimelineEntry {
        at: Timestamp::from_datetime(at),
        kind,
        month: None,
        to_month: None,
        amount: None,
        count: None,
        reason: None,
        change_request_id: None,
        amount_before: None,
        actor: None,
    }
}

pub async fn timeline(
    module: &Loans,
    caller: &Caller<'_>,
    loan_id: Uuid,
) -> Result<LoanTimeline, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_READ).await?;
    let loan = load(&mut tx, loan_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, LOAN_READ, loan.employee_id).await?;
    let mut items = vec![entry(
        loan.created_at.as_datetime(),
        LoanEventKind::Requested,
    )];
    let reader =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id).await?;
    let events = events_of(&mut tx, loan_id, reader == Some(loan.employee_id)).await?;
    let cancelled_after_approval = events.iter().any(|e| e.kind == LoanEventKind::Cancelled);
    if let Some(decided) = loan.decided_at {
        let kind = match loan.status {
            LoanStatus::Rejected => Some(LoanEventKind::Rejected),
            LoanStatus::Cancelled if !cancelled_after_approval => Some(LoanEventKind::Cancelled),
            LoanStatus::Pending => None,
            _ => Some(LoanEventKind::Approved),
        };
        if let Some(kind) = kind {
            items.push(entry(decided.as_datetime(), kind));
        }
    }
    for installment in &loan.installments {
        let Some(closed) = installment.closed_at else {
            continue;
        };
        let kind = match installment.status {
            InstallmentStatus::Deducted => LoanEventKind::InstallmentDeducted,
            InstallmentStatus::Settled
                if installment.state == crate::loans::InstallmentState::SettledEos =>
            {
                LoanEventKind::SettledEos
            }
            _ => continue,
        };
        let mut row = entry(closed.as_datetime(), kind);
        row.month = Some(installment.due_month.clone());
        row.amount = Some(installment.amount);
        items.push(row);
    }
    items.extend(events);
    if let Some(completed) = loan.completed_at {
        items.push(entry(completed.as_datetime(), LoanEventKind::Completed));
    }
    items.sort_by_key(|e| e.at.as_datetime());
    tx.commit().await?;
    Ok(LoanTimeline { items })
}

/// `own`: the reader is the loan's employee, so no actor is named.
async fn events_of(
    tx: &mut TenantTx,
    loan_id: Uuid,
    own: bool,
) -> Result<Vec<LoanTimelineEntry>, AppError> {
    type Row = (
        DateTime<Utc>,
        String,
        Option<NaiveDate>,
        Option<NaiveDate>,
        Option<i64>,
        Option<i32>,
        Option<String>,
        Option<Uuid>,
        Option<i64>,
        Option<Uuid>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT at, kind, month, to_month, amount, count, reason, change_request_id, amount_before, \
           CASE WHEN kind IN ('MONTH_SKIPPED', 'SKIP_UNDONE', 'AMOUNT_CHANGED') AND NOT $3 THEN actor_membership_id END \
         FROM loan_events \
         WHERE tenant_id = $1 AND loan_id = $2 ORDER BY at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan_id)
    .bind(own)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list loan events"))?;
    let actors: Vec<Uuid> = rows.iter().filter_map(|row| row.9).collect();
    let people = people::insights::refs_by_employee_or_membership(tx, &actors).await?;
    rows.into_iter()
        .map(
            |(at, kind, month, to_month, amount, count, reason, change, before, actor)| {
                Ok(LoanTimelineEntry {
                    at: Timestamp::from_datetime(at),
                    kind: LoanEventKind::from_db(&kind).ok_or_else(AppError::internal)?,
                    month: month.map(format_month),
                    to_month: to_month.map(format_month),
                    amount: amount.map(Money::from_halalas),
                    count,
                    reason,
                    change_request_id: change,
                    amount_before: before.map(Money::from_halalas),
                    actor: actor.and_then(|id| people.get(&id).cloned()),
                })
            },
        )
        .collect()
}
