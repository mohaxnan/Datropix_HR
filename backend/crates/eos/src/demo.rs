//! LOCAL DEMO ONLY: synthetic loans + one end-of-service DRAFT for the demo company (bin
//! `demo-seed-eos-loans`), on top of the synthetic employees of `people::demo` and the leave seed.
//! Idempotent: loans only when the company has none (see `loans::demo`), the draft only when the
//! company has no settlement. The draft stays a DRAFT: confirmation is a person's decision.

use std::sync::Arc;

use db::Database;
use kernel::{AppError, SystemClock, TenantContext};

use crate::rules::TerminationType;
use crate::settlements::create_in;
use crate::{Eos, query_failed};

/// What the seed wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DemoSummary {
    pub loans: usize,
    pub settlements: usize,
    pub settlement_net: i64,
}

/// Seeds `tenant` (see the module docs): 3 loans, then a RESIGNATION draft for the second-longest
/// serving employee, last working day = the end of this month.
pub async fn seed_tenant(
    database: &Database,
    tenant: &TenantContext,
) -> Result<DemoSummary, AppError> {
    let module = Eos::new(database.clone(), Arc::new(SystemClock));
    let today = module.today();
    let mut summary = DemoSummary::default();
    let mut tx = database.begin_tenant(tenant).await?;
    summary.loans = loans::demo::seed_loans(&mut tx, today).await?;
    let seeded: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM eos_settlements WHERE tenant_id = $1)")
            .bind(tx.tenant().tenant_id.as_uuid())
            .fetch_one(&mut *tx)
            .await
            .map_err(query_failed("check demo settlements"))?;
    // Active employees, longest service first; the second one also has the 12 000 SAR demo loan,
    // so the draft shows the loan deduction.
    let employees = people::directory::active_employees(&mut tx).await?;
    if !seeded && let Some(employee) = employees.get(1) {
        let end_of_month = chrono::Datelike::with_day(&today, 1)
            .and_then(|first| first.checked_add_months(chrono::Months::new(1)))
            .and_then(|next| next.pred_opt())
            .ok_or_else(AppError::internal)?;
        let draft = create_in(
            &module,
            &mut tx,
            employee.id,
            TerminationType::Resignation,
            end_of_month,
            None,
            None,
        )
        .await?;
        summary.settlements = 1;
        summary.settlement_net = draft.net_amount.halalas();
    }
    tx.commit().await?;
    Ok(summary)
}
