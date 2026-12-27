//! Read-only leave views for the reports module (card T-0129). No permission check: the caller
//! (the `reports` crate) checks its own permission and passes only employees in its scope.

use std::collections::HashMap;

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use people::directory::EmployeeFacts;
use uuid::Uuid;

use crate::balances::{LeaveBalance, balances_of};
use crate::law::{BalanceRule, codes};
use crate::types::current_versions;
use crate::{ensure_setup, query_failed};

/// A leave type with a balance, as the report labels it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceType {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
}

/// The names of every leave type in force on `on` (a printed request, T-0206), and "Leave" for the code `private` that
/// the approval request of a private type carries (T-0178 R8).
pub async fn type_names(tx: &mut TenantTx, on: NaiveDate) -> Result<Vec<BalanceType>, AppError> {
    let types = current_versions(tx, on).await?;
    let mut names: Vec<BalanceType> = types
        .into_iter()
        .map(|t| BalanceType {
            code: t.code,
            name_ar: t.name_ar,
            name_en: t.name_en,
        })
        .collect();
    names.push(BalanceType {
        code: codes::PRIVATE.to_owned(),
        name_ar: crate::privacy::NAME_AR.to_owned(),
        name_en: crate::privacy::NAME_EN.to_owned(),
    });
    Ok(names)
}

/// First and last day of the leave behind an approval request (a printed request, the brief of a task;
/// T-0230). `None` when there is none.
pub async fn period_of(
    tx: &mut TenantTx,
    approval_request_id: Uuid,
) -> Result<Option<(NaiveDate, NaiveDate)>, AppError> {
    sqlx::query_as(
        "SELECT start_date, end_date FROM leave_requests WHERE tenant_id = $1 AND approval_request_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(approval_request_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the period of a leave"))
}

/// The balances of every type with a balance rule (ACCRUAL, SICK_TIERS) on `as_of`, per employee,
/// with the types in code order. The balance rules are those of `GET /v1/leave/balances`.
pub async fn balances(
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    as_of: NaiveDate,
) -> Result<(Vec<BalanceType>, HashMap<Uuid, Vec<LeaveBalance>>), AppError> {
    ensure_setup(tx).await?;
    let types: Vec<_> = current_versions(tx, as_of)
        .await?
        .into_iter()
        .filter(|t| t.balance_rule != BalanceRule::None)
        .collect();
    // T-0156: one batched read instead of balance_of per employee × type (same rules).
    let out = balances_of(tx, employees, &types, as_of).await?;
    let labels = types
        .into_iter()
        .map(|t| BalanceType {
            code: t.code,
            name_ar: t.name_ar,
            name_en: t.name_en,
        })
        .collect();
    Ok((labels, out))
}

/// What the APPROVED requests that START in `from..=to` took, in hundredths of a day (a half day takes 50, T-0253),
/// per (employee, leave type code).
pub async fn approved_x100_starting(
    tx: &mut TenantTx,
    employee_ids: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<HashMap<(Uuid, String), i64>, AppError> {
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "SELECT employee_id, leave_type_code, sum(days_x100)::bigint FROM leave_requests \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND status = 'APPROVED' \
           AND start_date BETWEEN $3 AND $4 \
         GROUP BY employee_id, leave_type_code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_ids)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("sum approved leave days"))?;
    Ok(rows
        .into_iter()
        .map(|(employee, code, taken_x100)| ((employee, code), taken_x100))
        .collect())
}
