//! The payroll run that holds a disciplinary penalty, for an exemption from it (T-0299; the port
//! [`discipline::exemptions::PenaltyRuns`]). A run that was only calculated gives the penalty up and has to be calculated again
//! before it may go on; a run that was sent keeps its amounts.

use db::TenantTx;
use discipline::exemptions::{PenaltyRuns, RunsFuture};
use kernel::AppError;
use uuid::Uuid;

use crate::runs::{lock_status, mark_stale};
use crate::skip_items::holder_locked;

#[derive(Debug, Clone, Copy, Default)]
pub struct HoldingRuns;

impl PenaltyRuns for HoldingRuns {
    fn lock_holder<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        violation: Uuid,
    ) -> RunsFuture<'a, Option<Uuid>> {
        Box::pin(async move {
            let holder = discipline::payroll::holder_of(tx, violation).await?;
            Ok(holder_locked(tx, holder).await?.map(|run| run.id))
        })
    }

    fn let_go<'a>(&'a self, tx: &'a mut TenantTx, run: Uuid) -> RunsFuture<'a, ()> {
        Box::pin(async move {
            let run = lock_status(tx, run)
                .await
                .map_err(|error| match error.code {
                    kernel::ErrorCode::NotFound => AppError::internal(),
                    _ => error,
                })?;
            mark_stale(tx, &run).await
        })
    }
}
