//! Built-in worker jobs: outbox dispatch and the read-back reconcile of an external write whose
//! outcome is unknown.

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use crate::enqueue::insert_job;
use crate::external::ExternalStatus;
use crate::outbox::subscriber_payload;
use crate::registry::Registry;
use crate::{EventType, IdempotencyKey, JobContext, JobFailure, JobKind, ReadBack};

/// Built-in job kind: read back one external write that ended `OUTCOME_UNKNOWN`. Read-only, so it
/// retries ([`RECONCILE_MAX_ATTEMPTS`]); when it still cannot tell, the attempt stays unknown and
/// a human decides.
pub const RECONCILE: JobKind = JobKind::from_static("jobs.external.reconcile");
/// Same value as in migration 0013 (`jobs_recover_stale`).
pub(crate) const RECONCILE_MAX_ATTEMPTS: i32 = 10;

#[derive(Deserialize)]
struct JobRef {
    job_id: Uuid,
}

#[derive(Deserialize)]
struct EventRef {
    event_id: Uuid,
}

/// `jobs.outbox.dispatch`: enqueue one job per subscriber and mark the event published, in one
/// transaction. An already published event is a no-op, so a re-run never fans out twice.
pub(crate) async fn dispatch(registry: &Registry, job: &JobContext) -> Result<(), JobFailure> {
    let EventRef { event_id } = job.payload_as()?;
    let tenant = *job.tenant.tenant_id.as_uuid();
    let mut tx = job.begin().await?;
    let event: Option<(String, Value, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT event_type, payload, published_at FROM outbox_events \
         WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tenant)
    .bind(event_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db::DbError::from)?;
    let Some((event_type, payload, published_at)) = event else {
        return Err(JobFailure::permanent("outbox event not found"));
    };
    if published_at.is_some() {
        return Ok(());
    }
    let subscribers = EventType::parse(&event_type)
        .ok()
        .and_then(|event_type| registry.subscriptions.get(&event_type));
    for subscriber in subscribers.into_iter().flatten() {
        let max_attempts = subscriber.retry.max_attempts()?;
        let payload = subscriber_payload(event_id, &event_type, &payload);
        insert_job(
            &mut tx,
            tenant,
            &subscriber.kind,
            &payload,
            None,
            max_attempts,
        )
        .await?;
    }
    sqlx::query("UPDATE outbox_events SET published_at = now() WHERE tenant_id = $1 AND id = $2")
        .bind(tenant)
        .bind(event_id)
        .execute(&mut *tx)
        .await
        .map_err(db::DbError::from)?;
    tx.commit().await?;
    Ok(())
}

/// `jobs.external.reconcile`: ask the external handler whether the attempt was applied.
pub(crate) async fn reconcile(registry: &Registry, job: &JobContext) -> Result<(), JobFailure> {
    let JobRef { job_id } = job.payload_as()?;
    let tenant = *job.tenant.tenant_id.as_uuid();
    let mut tx = job.begin().await?;
    let row: Option<(Uuid, i32, String, String, Value)> = sqlx::query_as(
        "SELECT a.action_request_id, a.attempt, a.status, j.kind, j.payload \
         FROM job_external_actions AS a \
         JOIN jobs AS j ON j.tenant_id = a.tenant_id AND j.id = a.job_id \
         WHERE a.tenant_id = $1 AND a.job_id = $2",
    )
    .bind(tenant)
    .bind(job_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db::DbError::from)?;
    tx.commit().await?;
    let Some((action_request_id, attempt, status, kind, payload)) = row else {
        return Err(JobFailure::permanent("external action not found"));
    };
    if ExternalStatus::from_db(&status) != Some(ExternalStatus::OutcomeUnknown) {
        return Ok(());
    }
    let kind = JobKind::parse(&kind)?;
    let Some(entry) = registry.external.get(&kind) else {
        return Err(JobFailure::permanent("no external handler for this kind"));
    };
    let key = IdempotencyKey {
        action_request_id,
        attempt: u32::try_from(attempt)
            .map_err(|_| JobFailure::permanent("invalid attempt number"))?,
    };
    let original = job.for_original(job_id, kind, payload);
    let read_back = tokio::time::timeout(entry.timeout, entry.handler.read_back(&original, key))
        .await
        .unwrap_or(ReadBack::Unknown);
    let (status, error) = match read_back {
        ReadBack::Unknown => return Err(JobFailure::retry("read-back inconclusive")),
        ReadBack::Applied => (ExternalStatus::Succeeded, None),
        ReadBack::NotApplied => (ExternalStatus::Failed, Some("read-back: not applied")),
    };
    let mut tx = job.begin().await?;
    sqlx::query(
        "UPDATE job_external_actions SET status = $3, last_error = $4 \
         WHERE tenant_id = $1 AND job_id = $2 AND status = 'outcome_unknown'",
    )
    .bind(tenant)
    .bind(job_id)
    .bind(status.as_db())
    .bind(error)
    .execute(&mut *tx)
    .await
    .map_err(db::DbError::from)?;
    tx.commit().await?;
    Ok(())
}
