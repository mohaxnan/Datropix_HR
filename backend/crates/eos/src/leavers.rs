//! Who is known to leave, as payroll asks it (T-0279 S5): [`payroll::Leavers`]. Wired in every binary that calculates runs.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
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
            let ended = people::contract_reviews::exit_cases_of_ends(tx, employees).await?;
            // A draft says something only when the exit itself is decided: by an approved resignation (the same rule as
            // `resignations::approved_on_case`) or by a decision on the end of his contract. One HR opened itself does not.
            let found: Vec<Uuid> = sqlx::query_scalar(
                "SELECT employee_id FROM exit_cases WHERE tenant_id = $1 AND employee_id = ANY($2) \
                   AND status IN ('IN_PROGRESS', 'COMPLETED') \
                 UNION SELECT c.employee_id FROM exit_cases c WHERE c.tenant_id = $1 AND c.employee_id = ANY($2) \
                   AND c.status = 'DRAFT' AND (c.id = ANY($3) OR EXISTS (SELECT 1 FROM resignation_requests r \
                     WHERE r.tenant_id = c.tenant_id AND r.employee_id = c.employee_id AND r.status = 'APPROVED' \
                       AND (r.exit_case_id = c.id OR (r.case_problem = 'OPEN_CASE' AND c.created_at <= r.updated_at)))) \
                 UNION SELECT employee_id FROM eos_settlements WHERE tenant_id = $1 AND employee_id = ANY($2) \
                   AND status IN ('PENDING_APPROVAL', 'CONFIRMED')",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(employees)
            .bind(&ended)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read who leaves"))?;
            Ok(found.into_iter().collect())
        })
    }

    fn settled_to<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [Uuid],
    ) -> MonthsFuture<'a, HashMap<Uuid, NaiveDate>> {
        Box::pin(async move {
            let found: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
                "SELECT employee_id, MAX(last_working_day) FROM eos_settlements \
                 WHERE tenant_id = $1 AND employee_id = ANY($2) AND status <> 'CANCELLED' \
                 GROUP BY employee_id HAVING bool_and(status = 'CONFIRMED')",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(employees)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read whose settlement is confirmed"))?;
            Ok(found.into_iter().collect())
        })
    }

    fn settled_by_hand<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        code: &'a str,
    ) -> MonthsFuture<'a, HashMap<Uuid, NaiveDate>> {
        Box::pin(async move {
            let found: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
                "SELECT s.employee_id, MAX(s.last_working_day) FROM eos_settlements s \
                 JOIN eos_settlement_entries e ON e.tenant_id = s.tenant_id AND e.settlement_id = s.id \
                 WHERE s.tenant_id = $1 AND s.employee_id = ANY($2) AND s.status <> 'CANCELLED' \
                   AND e.kind = 'ADDITION' AND e.code = $3 \
                   AND NOT EXISTS (SELECT 1 FROM eos_settlement_requests q WHERE q.tenant_id = e.tenant_id AND q.entry_id = e.id) \
                 GROUP BY s.employee_id",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(employees)
            .bind(code)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read what settlements pay by hand"))?;
            Ok(found.into_iter().collect())
        })
    }

    fn requests_in_settlement<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        code: &'a str,
        requests: &'a [Uuid],
    ) -> MonthsFuture<'a, HashSet<Uuid>> {
        Box::pin(crate::settlement_requests::settled(tx, code, requests))
    }
}
