//! What did others change while this transaction worked? (card T-0223: the last look before a payroll
//! run is sent or locked.) Every change of company data writes its audit row in its own transaction,
//! and no row is ever deleted: the rows that became visible since [`mark`] are the changes committed
//! in between, whatever their table. No lock is taken and nobody waits.
//!
//! Rows this transaction wrote itself after the mark are among them, also those written inside a
//! savepoint: the caller tells them by what they are about.
//!
//! Runs in the caller's tenant transaction; no permission check here: the caller shows nothing of it.

use db::TenantTx;
use kernel::AppError;
use serde_json::Value;
use uuid::Uuid;

/// The audit rows visible at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark(Vec<Uuid>);

/// One audited change that became visible after a [`Mark`].
#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    pub action: String,
    pub entity_id: Option<Uuid>,
    /// The changed fields, as the audit log has them.
    pub after: Option<Value>,
}

/// Remembers what is visible now. Both calls look at the rows written since one hour before this
/// transaction began: a row carries the time it was written, not the time of its commit. Reads the
/// index `audit_events_time` only.
pub async fn mark(tx: &mut TenantTx) -> Result<Mark, AppError> {
    sqlx::query_scalar(
        "SELECT id FROM audit_events WHERE tenant_id = $1 AND occurred_at > now() - interval '1 hour'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map(Mark)
    .map_err(read_failed)
}

/// What became visible since `mark`, without the modules in `except` (the first part of the action).
pub async fn since(
    tx: &mut TenantTx,
    mark: &Mark,
    except: &[&str],
) -> Result<Vec<Moved>, AppError> {
    let rows: Vec<(String, Option<Uuid>, Option<Value>)> = sqlx::query_as(
        "SELECT action, entity_id, after_data FROM audit_events \
         WHERE tenant_id = $1 AND occurred_at > now() - interval '1 hour' \
           AND split_part(action, '.', 1) <> ALL($2) AND id <> ALL($3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(except)
    .bind(mark.0.as_slice())
    .fetch_all(&mut **tx)
    .await
    .map_err(read_failed)?;
    Ok(rows
        .into_iter()
        .map(|(action, entity_id, after)| Moved {
            action,
            entity_id,
            after,
        })
        .collect())
}

fn read_failed(error: sqlx::Error) -> AppError {
    let error = db::DbError::from(error);
    tracing::error!(
        sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
        "audit trail read failed"
    );
    AppError::from(error)
}
