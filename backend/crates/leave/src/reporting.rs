//! Read-only leave views for the reports module (card T-0129). No permission check: the caller
//! (the `reports` crate) checks its own permission and passes only employees in its scope.

use std::collections::HashMap;

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use people::directory::EmployeeFacts;
use uuid::Uuid;

use crate::balances::{LeaveBalance, balance_of};
use crate::law::BalanceRule;
use crate::types::current_versions;
use crate::{ensure_setup, query_failed};

/// A leave type with a balance, as the report labels it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceType {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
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
    let mut out = HashMap::new();
    for employee in employees {
        let mut items = Vec::with_capacity(types.len());
        for leave_type in &types {
            items.push(balance_of(tx, employee, leave_type, as_of).await?);
        }
        out.insert(employee.id, items);
    }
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

/// Days of APPROVED requests that START in `from..=to`, per (employee, leave type code).
pub async fn approved_days_starting(
    tx: &mut TenantTx,
    employee_ids: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<HashMap<(Uuid, String), i64>, AppError> {
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "SELECT employee_id, leave_type_code, sum(days)::bigint FROM leave_requests \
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
        .map(|(employee, code, days)| ((employee, code), days))
        .collect())
}
