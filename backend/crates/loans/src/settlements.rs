//! The early payments of a loan as they were recorded (T-0279 S3): amount, day, way, notes, who and when, and the files of each.
//! [`crate::lifecycle::settle`] writes them; nothing of them ever changes.
//!
//! The files are on the payment, not on the loan: often the payment is what closes the loan, and its receipt comes after it. So HR
//! adds and removes them whatever the loan's status is; the files module keeps who did it.

use std::collections::BTreeSet;

use access::{AccessDenied, Caller};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use files::{FileAction, FileOwner, OwnerFuture};
use kernel::{AppError, CivilDate, EmployeeRef, Money, Timestamp};
use serde::Serialize;
use uuid::Uuid;

use crate::lifecycle::SettleEffect;
use crate::loans::{PayoutMethod, load};
use crate::paper::{holds_on, opens};
use crate::{LOAN_MANAGE, LOAN_READ, Loans, query_failed, require_on_employee};

/// The `owner_type` of the files of an early payment; the `owner_id` is its id. Stored with every file: never changes.
pub const SETTLEMENT_OWNER_TYPE: &str = "loan_settlement";

/// One early payment as it was recorded (`settleLoanEarly` with a body). Its files: `/v1/files` with `owner_type`
/// `loan_settlement` and `owner_id` this id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanSettlement {
    /// The `payment_id` of the answer to `settleLoanEarly`.
    pub id: Uuid,
    pub amount: Money,
    pub paid_on: CivilDate,
    pub method: PayoutMethod,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reference: Option<String>,
    /// How a part of the balance was spread; null when everything open was paid.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub effect: Option<SettleEffect>,
    /// The notes of the settlement, as written.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    pub recorded_at: Timestamp,
    /// Left out in the employee's view of his own loan, and for a user without an employee record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded_by: Option<EmployeeRef>,
    /// Files that can be opened or are still being checked. Opened by the employee and by whoever may request, pay out or change
    /// loans for him. Added and removed with `loans.loan.manage`, never on one's own loan; also after the settlement closed the loan.
    pub file_count: i64,
    /// Files nobody can open: harmful, or the check could not be done.
    pub unusable_file_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanSettlements {
    /// Oldest first.
    pub items: Vec<LoanSettlement>,
}

/// Needs `loans.loan.read` on the employee. 404 for an unknown loan.
pub async fn list(
    module: &Loans,
    caller: &Caller<'_>,
    loan_id: Uuid,
) -> Result<LoanSettlements, AppError> {
    type Row = (
        Uuid,
        i64,
        NaiveDate,
        String,
        Option<String>,
        String,
        Option<String>,
        DateTime<Utc>,
        Uuid,
    );
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_READ).await?;
    let loan = load(&mut tx, loan_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, LOAN_READ, loan.employee_id).await?;
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, amount, paid_on, method, reference, effect, note, created_at, recorded_by_membership_id \
         FROM loan_payments WHERE tenant_id = $1 AND loan_id = $2 ORDER BY created_at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list loan settlements"))?;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.0).collect();
    let files = files::lifecycle::count_of_records(&mut tx, SETTLEMENT_OWNER_TYPE, &ids).await?;
    let me = caller.principal.membership_id;
    let own =
        people::directory::employee_of_membership(&mut tx, me).await? == Some(loan.employee_id);
    let writers: BTreeSet<Uuid> = rows.iter().filter(|_| !own).map(|row| row.8).collect();
    let writers: Vec<Uuid> = writers.into_iter().collect();
    let people = people::insights::refs_by_employee_or_membership(&mut tx, &writers).await?;
    let items = rows
        .into_iter()
        .map(
            |(id, amount, paid_on, method, reference, effect, note, at, by)| {
                let count = files.get(&id).copied().unwrap_or_default();
                Ok(LoanSettlement {
                    id,
                    amount: Money::from_halalas(amount),
                    paid_on: CivilDate::from_naive(paid_on),
                    method: PayoutMethod::from_db(&method).ok_or_else(AppError::internal)?,
                    reference,
                    effect: SettleEffect::from_db(&effect),
                    note,
                    recorded_at: Timestamp::from_datetime(at),
                    recorded_by: people.get(&by).cloned(),
                    file_count: count.usable,
                    unusable_file_count: count.unusable,
                })
            },
        )
        .collect::<Result<Vec<_>, AppError>>()?;
    tx.commit().await?;
    Ok(LoanSettlements { items })
}

/// Registered in `api::file_owners()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct LoanSettlementFiles;

impl FileOwner for LoanSettlementFiles {
    fn owner_type(&self) -> &'static str {
        SETTLEMENT_OWNER_TYPE
    }

    fn authorize<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        caller: &'a Caller<'a>,
        owner_id: Uuid,
        action: FileAction,
    ) -> OwnerFuture<'a> {
        Box::pin(authorize(tx, caller, owner_id, action))
    }
}

/// 404 for an unknown payment, another company's and a person who may not see the loan; 403 for one who sees the loan but not its
/// papers, and for adding or removing without `loans.loan.manage` or on one's own loan.
async fn authorize(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    payment_id: Uuid,
    action: FileAction,
) -> Result<(), AppError> {
    let employee_id: Uuid = sqlx::query_scalar(
        "SELECT l.employee_id FROM loan_payments p JOIN loans l ON l.tenant_id = p.tenant_id AND l.id = p.loan_id \
         WHERE p.tenant_id = $1 AND p.id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(payment_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the loan of a settlement"))?
    .ok_or_else(AppError::not_found)?;
    let own = opens(tx, caller, employee_id).await?;
    match action {
        FileAction::Open | FileAction::CheckAgain => Ok(()),
        FileAction::Attach | FileAction::Remove => {
            if !own && holds_on(tx, caller, LOAN_MANAGE, employee_id).await? {
                Ok(())
            } else {
                Err(AccessDenied.into())
            }
        }
    }
}
