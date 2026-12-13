//! [`attendance::PayrollLocks`] (card T-0144 D4): a schedule change never reaches a day inside a
//! LOCKED payroll run of the employee's legal entity. Read in the caller's tenant transaction.

use attendance::{CalendarFuture, PayrollLocks};
use chrono::NaiveDate;
use db::TenantTx;
use uuid::Uuid;

use crate::query_failed;

/// The payroll module's locked months.
#[derive(Debug, Clone, Copy, Default)]
pub struct LockedMonths;

impl PayrollLocks for LockedMonths {
    fn locked<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        legal_entities: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, bool> {
        Box::pin(async move {
            if legal_entities.is_empty() || to < from {
                return Ok(false);
            }
            sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM payroll_runs WHERE tenant_id = $1 AND status = 'LOCKED' \
                 AND legal_entity_id = ANY($2) AND period_start <= $4 AND period_end >= $3)",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(legal_entities)
            .bind(from)
            .bind(to)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("read locked payroll months"))
        })
    }
}

/// [`loans::PayrollMonths`] (card T-0154): a loan schedule change never puts an installment into a
/// LOCKED payroll month of the employee's legal entity.
impl loans::PayrollMonths for LockedMonths {
    fn locked<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        legal_entity_id: Uuid,
        month: NaiveDate,
    ) -> loans::MonthsFuture<'a> {
        Box::pin(async move {
            sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM payroll_runs WHERE tenant_id = $1 AND status = 'LOCKED' \
                 AND legal_entity_id = $2 AND period_start <= $3 AND period_end >= $3)",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(legal_entity_id)
            .bind(month)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("read locked payroll month"))
        })
    }
}
