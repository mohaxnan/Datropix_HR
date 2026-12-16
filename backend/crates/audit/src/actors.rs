//! Who did something to a record (T-0206), for a rule that keeps two acts in two hands: the log is the
//! only place that remembers everybody. Runs in the caller's tenant transaction; no permission check
//! here: the CALLER uses the memberships to refuse an act, it never shows them.

use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::Action;
use crate::latest::read_failed;

/// The memberships that did one of `actions` to one of the records `entity_ids`.
pub async fn of(
    tx: &mut TenantTx,
    entity_type: &str,
    entity_ids: &[Uuid],
    actions: &[Action],
) -> Result<Vec<Uuid>, AppError> {
    let codes: Vec<&str> = actions.iter().map(Action::code).collect();
    sqlx::query_scalar(
        "SELECT DISTINCT actor_membership_id FROM audit_events \
         WHERE tenant_id = $1 AND entity_type = $2 AND entity_id = ANY($3) AND action = ANY($4) \
           AND actor_membership_id IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity_type)
    .bind(entity_ids)
    .bind(&codes)
    .fetch_all(&mut **tx)
    .await
    .map_err(read_failed)
}

/// The memberships that removed (`action`) a record whose last state had `field` = `value`. Reads
/// every event of that action: for rare checks only.
pub async fn of_removed(
    tx: &mut TenantTx,
    entity_type: &str,
    action: Action,
    field: &str,
    value: Uuid,
) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT DISTINCT actor_membership_id FROM audit_events \
         WHERE tenant_id = $1 AND entity_type = $2 AND action = $3 AND before_data ->> $4 = $5 \
           AND actor_membership_id IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity_type)
    .bind(action.code())
    .bind(field)
    .bind(value.to_string())
    .fetch_all(&mut **tx)
    .await
    .map_err(read_failed)
}
