//! The latest change of each field of an entity type (card T-0146: "last changed" of a company
//! setting without a column of its own — who-changed lives in the audit log, migration 0008 rule).
//! Runs in the caller's tenant transaction; no permission check here: the CALLER decides which
//! fields it may show (it passes only actions whose fields it lists).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use sqlx::Row;
use uuid::Uuid;

use crate::Action;

/// When a field last changed and through which membership (`None` for a system or platform actor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldChange {
    pub at: Timestamp,
    pub membership_id: Option<Uuid>,
}

/// For every top-level key of `after_data` in the tenant's events of `entity_type` with one of
/// `actions`: its latest event (newest `occurred_at`, then id). Keys never changed are missing.
pub async fn latest_per_field(
    tx: &mut TenantTx,
    entity_type: &str,
    actions: &[Action],
) -> Result<BTreeMap<String, FieldChange>, AppError> {
    let codes: Vec<&str> = actions.iter().map(Action::code).collect();
    let rows = sqlx::query(
        "SELECT DISTINCT ON (f.field) f.field, e.occurred_at, e.actor_membership_id \
         FROM audit_events e CROSS JOIN LATERAL jsonb_object_keys(e.after_data) AS f(field) \
         WHERE e.tenant_id = $1 AND e.entity_type = $2 AND e.action = ANY($3) \
           AND e.after_data IS NOT NULL \
         ORDER BY f.field, e.occurred_at DESC, e.id DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity_type)
    .bind(&codes)
    .fetch_all(&mut **tx)
    .await
    .map_err(read_failed)?;
    let mut latest = BTreeMap::new();
    for row in rows {
        let field: String = row.try_get("field").map_err(read_failed)?;
        let at: DateTime<Utc> = row.try_get("occurred_at").map_err(read_failed)?;
        let membership_id: Option<Uuid> =
            row.try_get("actor_membership_id").map_err(read_failed)?;
        latest.insert(
            field,
            FieldChange {
                at: Timestamp::from(at),
                membership_id,
            },
        );
    }
    Ok(latest)
}

fn read_failed(error: sqlx::Error) -> AppError {
    let error = db::DbError::from(error);
    tracing::error!(
        sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
        "audit latest-change read failed"
    );
    AppError::from(error)
}
