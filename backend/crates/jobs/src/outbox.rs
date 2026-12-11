//! Outbox (architecture/module-boundaries.md rule 4): a module announces a change by writing a
//! domain event in the SAME transaction as the change. A `jobs.outbox.dispatch` job is enqueued with
//! it; the worker fans the event out to every job kind subscribed to its type
//! ([`crate::Registry::subscribe`]) and marks it published, once.

use db::TenantTx;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::enqueue::{check_payload, insert_job};
use crate::{EventType, JobKind, JobsError};

/// Built-in job kind that fans one outbox event out to its subscribers.
pub const OUTBOX_DISPATCH: JobKind = JobKind::from_static("jobs.outbox.dispatch");
/// Dispatch only enqueues jobs in one transaction (idempotent), so it may retry.
pub(crate) const DISPATCH_MAX_ATTEMPTS: i32 = 10;

/// A domain event. The payload holds ids and codes only (no personal data).
#[derive(Debug, Clone, PartialEq)]
pub struct DomainEvent {
    pub event_type: EventType,
    pub payload: Value,
}

impl DomainEvent {
    pub fn new(event_type: EventType, payload: Value) -> Self {
        DomainEvent {
            event_type,
            payload,
        }
    }
}

/// Writes `event` to the outbox in the caller's transaction. Returns the event id.
pub async fn publish(tx: &mut TenantTx, event: DomainEvent) -> Result<Uuid, JobsError> {
    check_payload(&event.payload)?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let event_id: Uuid = sqlx::query_scalar(
        "INSERT INTO outbox_events (tenant_id, event_type, payload) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(tenant)
    .bind(event.event_type.as_str())
    .bind(&event.payload)
    .fetch_one(&mut **tx)
    .await?;
    insert_job(
        tx,
        tenant,
        &OUTBOX_DISPATCH,
        &json!({ "event_id": event_id }),
        None,
        DISPATCH_MAX_ATTEMPTS,
    )
    .await?;
    Ok(event_id)
}

/// The payload a subscribed job receives.
pub fn subscriber_payload(event_id: Uuid, event_type: &str, payload: &Value) -> Value {
    json!({ "event_id": event_id, "event_type": event_type, "event": payload })
}
