//! Did anybody else change something while this transaction worked? (card T-0223: the last look
//! before a payroll run is sent or locked.) Every change of company data writes its audit row in its
//! own transaction, and no row is ever deleted: while the number below stays the same, nothing
//! audited was committed in between, whatever its table. No lock is taken and nobody waits.
//!
//! Runs in the caller's tenant transaction; no permission check here: the answer is a number.

use db::TenantTx;
use kernel::AppError;

/// The audit rows of the last day committed by OTHER transactions, without those of the modules in
/// `except` (the first part of the action code). Only a comparison of two calls in one transaction
/// means something. The day is counted from the start of the transaction and reaches far behind it,
/// because a row carries the time it was written, not the time of its commit.
pub async fn committed_by_others(tx: &mut TenantTx, except: &[&str]) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND occurred_at > now() - interval '1 day' \
         AND split_part(action, '.', 1) <> ALL($2) AND xmin <> pg_current_xact_id()::xid",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(except)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        let error = db::DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            "audit trail count failed"
        );
        AppError::from(error)
    })
}
