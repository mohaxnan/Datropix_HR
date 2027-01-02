//! Read-only loan views for the reports module (card T-0129). No permission check: the caller
//! (the `reports` crate) checks `loans.loan.read` together with its own permission and passes only
//! employees in its scope.

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::loans::LoanKind;
use crate::query_failed;
use crate::types::LoanTypeRef;

/// An ACTIVE loan or advance and how much of it is still open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoanPosition {
    pub loan_id: Uuid,
    pub employee_id: Uuid,
    pub kind: LoanKind,
    /// The company's type, by the names it has today.
    pub loan_type: Option<LoanTypeRef>,
    /// Halalas.
    pub principal: i64,
    pub installment_count: i32,
    /// Installments deducted by payroll or settled (halalas).
    pub repaid: i64,
    /// Forgiven by the company (halalas), not in `repaid`.
    pub forgiven: i64,
    /// Installments still SCHEDULED (halalas); 0 while the loan is not paid out.
    pub outstanding: i64,
    /// Not paid out yet: the amount to pay out (halalas), not owed yet.
    pub awaiting_payout: Option<i64>,
    pub open_installments: i32,
    /// The first day of the month of the next SCHEDULED installment.
    pub next_due_month: Option<NaiveDate>,
}

/// The ACTIVE loans of `employee_ids`, by employee then first month.
pub async fn active_loans(
    tx: &mut TenantTx,
    employee_ids: &[Uuid],
) -> Result<Vec<LoanPosition>, AppError> {
    type Row = (
        Uuid,
        Uuid,
        String,
        i64,
        i32,
        i64,
        i64,
        i64,
        Option<NaiveDate>,
        bool,
        i64,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT l.id, l.employee_id, l.kind, l.principal, l.installment_count, \
           COALESCE(sum(i.amount) FILTER (WHERE i.status IN ('DEDUCTED', 'SETTLED')), 0)::bigint, \
           COALESCE(sum(i.amount) FILTER (WHERE i.status = 'SCHEDULED'), 0)::bigint, \
           count(i.id) FILTER (WHERE i.status = 'SCHEDULED'), \
           min(i.due_month) FILTER (WHERE i.status = 'SCHEDULED'), \
           l.payout_required AND l.disbursed_on IS NULL, \
           COALESCE(sum(i.amount) FILTER (WHERE i.status = 'FORGIVEN'), 0)::bigint \
         FROM loans l LEFT JOIN loan_installments i ON i.tenant_id = l.tenant_id AND i.loan_id = l.id \
         WHERE l.tenant_id = $1 AND l.employee_id = ANY($2) AND l.status = 'ACTIVE' \
         GROUP BY l.id ORDER BY l.employee_id, l.first_month, l.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list active loans"))?;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.0).collect();
    let mut types = crate::types::of_loans(tx, &ids).await?;
    rows.into_iter()
        .map(
            |(
                loan_id,
                employee_id,
                kind,
                principal,
                count,
                repaid,
                scheduled,
                open,
                next,
                unpaid,
                forgiven,
            )| {
                Ok(LoanPosition {
                    loan_id,
                    employee_id,
                    kind: LoanKind::from_db(&kind).ok_or_else(AppError::internal)?,
                    loan_type: types.remove(&loan_id),
                    principal,
                    installment_count: count,
                    repaid,
                    forgiven,
                    outstanding: if unpaid { 0 } else { scheduled },
                    awaiting_payout: unpaid.then_some(scheduled),
                    open_installments: i32::try_from(open).unwrap_or(i32::MAX),
                    next_due_month: next,
                })
            },
        )
        .collect()
}
