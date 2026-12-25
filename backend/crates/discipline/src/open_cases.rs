//! The days an open discipline case covers (T-0242 S4, `privacy::OpenCases`): the punch positions of those employee
//! days are not deleted by the retention job while the case is open. Open = a violation that waits for approval, or an
//! objection (grievance) to a penalty that waits for its answer. The day is the violation's `occurred_on`.

use db::TenantTx;
use privacy::{CaseDay, OpenCases, PortFuture};

use crate::query_failed;

/// Open violations and objections of the transaction's company.
const OPEN_CASE_DAYS: &str = "SELECT v.employee_id, v.occurred_on FROM discipline_violations v \
     WHERE v.tenant_id = $1 AND v.status = 'PENDING_APPROVAL' \
     UNION \
     SELECT v.employee_id, v.occurred_on FROM discipline_objections o \
     JOIN discipline_violations v ON v.tenant_id = o.tenant_id AND v.id = o.violation_id \
     WHERE o.tenant_id = $1 AND o.status = 'SUBMITTED' \
     ORDER BY 1, 2";

/// The discipline module's [`OpenCases`] (wired by the worker).
#[derive(Debug, Clone, Copy, Default)]
pub struct DisciplineOpenCases;

impl OpenCases for DisciplineOpenCases {
    fn open_case_days<'a>(&'a self, tx: &'a mut TenantTx) -> PortFuture<'a, Vec<CaseDay>> {
        Box::pin(async move {
            let rows: Vec<(uuid::Uuid, chrono::NaiveDate)> = sqlx::query_as(OPEN_CASE_DAYS)
                .bind(tx.tenant().tenant_id.as_uuid())
                .fetch_all(&mut **tx)
                .await
                .map_err(query_failed("read open discipline case days"))?;
            Ok(rows
                .into_iter()
                .map(|(employee_id, day)| CaseDay { employee_id, day })
                .collect())
        })
    }
}
