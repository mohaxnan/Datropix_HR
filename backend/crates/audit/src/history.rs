//! What happened to some records, from the log (T-0278 S0), for a page of the module that owns them: the log is
//! the only place that remembers earlier values and removed records. Runs in the caller's tenant transaction; no
//! permission check here: the CALLER decides who may see it, names the entity type and the actions, and shows only
//! the fields it knows.

use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use serde_json::Value;
use sqlx::Row;
use uuid::Uuid;

use crate::latest::read_failed;
use crate::{Action, ActorKind};

/// One event of a record.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordEvent {
    pub entity_id: Uuid,
    pub action: String,
    pub at: Timestamp,
    pub actor_kind: ActorKind,
    /// None for a system or platform actor.
    pub membership_id: Option<Uuid>,
    /// Changed fields only when the event has both sides, as [`crate::record`] stores them.
    pub before: Option<Value>,
    pub after: Option<Value>,
}

/// The events of the records `entity_ids` with one of `actions`, oldest first (index `audit_events_entity`).
pub async fn of_records(
    tx: &mut TenantTx,
    entity_type: &str,
    entity_ids: &[Uuid],
    actions: &[Action],
) -> Result<Vec<RecordEvent>, AppError> {
    let codes: Vec<&str> = actions.iter().map(Action::code).collect();
    let rows = sqlx::query(
        "SELECT entity_id, action, occurred_at, actor_kind, actor_membership_id, before_data, after_data \
         FROM audit_events \
         WHERE tenant_id = $1 AND entity_type = $2 AND entity_id = ANY($3) AND action = ANY($4) \
         ORDER BY occurred_at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity_type)
    .bind(entity_ids)
    .bind(&codes)
    .fetch_all(&mut **tx)
    .await
    .map_err(read_failed)?;
    rows.iter()
        .map(|row| {
            let at: DateTime<Utc> = row.try_get("occurred_at")?;
            Ok(RecordEvent {
                entity_id: row.try_get("entity_id")?,
                action: row.try_get("action")?,
                at: Timestamp::from(at),
                actor_kind: ActorKind::from_db(&row.try_get::<String, _>("actor_kind")?),
                membership_id: row.try_get("actor_membership_id")?,
                before: row.try_get("before_data")?,
                after: row.try_get("after_data")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(read_failed)
}

/// The records removed (`action`) since `since` whose last state had every field of the object `was`. `since` keeps
/// the search to a part of the log: pass a time before which the record cannot have been removed.
pub async fn removed_since(
    tx: &mut TenantTx,
    entity_type: &str,
    action: Action,
    since: Timestamp,
    was: &Value,
) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT DISTINCT entity_id FROM audit_events \
         WHERE tenant_id = $1 AND entity_type = $2 AND action = $3 AND occurred_at >= $4 AND before_data @> $5 \
           AND entity_id IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity_type)
    .bind(action.code())
    .bind(since.as_datetime())
    .bind(was)
    .fetch_all(&mut **tx)
    .await
    .map_err(read_failed)
}
