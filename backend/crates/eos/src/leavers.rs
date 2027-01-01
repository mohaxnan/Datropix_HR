//! Who is known to leave, as payroll asks it (T-0279 S5): [`payroll::Leavers`]. Wired in every binary that calculates runs.

use std::collections::HashSet;

use db::TenantTx;
use loans::MonthsFuture;
use uuid::Uuid;

use crate::query_failed;

/// The port on this module's own tables.
#[derive(Debug, Clone, Copy, Default)]
pub struct KnownLeavers;

impl payroll::Leavers for KnownLeavers {
    fn among<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [Uuid],
    ) -> MonthsFuture<'a, HashSet<Uuid>> {
        Box::pin(async move {
            let found: Vec<Uuid> = sqlx::query_scalar(
                "SELECT employee_id FROM exit_cases WHERE tenant_id = $1 AND employee_id = ANY($2) \
                   AND status IN ('IN_PROGRESS', 'COMPLETED') \
                 UNION SELECT employee_id FROM eos_settlements WHERE tenant_id = $1 AND employee_id = ANY($2) \
                   AND status IN ('PENDING_APPROVAL', 'CONFIRMED')",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(employees)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read who leaves"))?;
            Ok(found.into_iter().collect())
        })
    }
}
