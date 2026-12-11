//! Enqueue a job in the CALLER'S tenant transaction (ADR-0010: the job commits or rolls back with
//! the data change that caused it — no lost and no phantom jobs).

use chrono::{DateTime, Utc};
use db::TenantTx;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::{JobKind, JobsError};

/// Largest serialized payload a job or event may carry. Payloads hold ids and codes, never
/// documents or personal data (read those under RLS when the job runs).
pub const MAX_PAYLOAD_BYTES: usize = 64 * 1024;

/// How often the queue may run a job automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Retry {
    /// Exactly one automatic attempt (the database default). Use it for anything not known to be
    /// safe to repeat.
    #[default]
    Never,
    /// Up to `n` attempts in total (2..=25), with the handler's backoff between them. Only for jobs
    /// that are safe to repeat: reads, internal and idempotent work. Never for external writes —
    /// those use [`crate::enqueue_external_write`], which always runs once.
    UpTo(u8),
}

impl Retry {
    pub(crate) fn max_attempts(self) -> Result<i32, JobsError> {
        match self {
            Retry::Never => Ok(1),
            Retry::UpTo(attempts) if (2..=25).contains(&attempts) => Ok(i32::from(attempts)),
            Retry::UpTo(_) => Err(JobsError::InvalidRetry),
        }
    }
}

/// A job to enqueue.
#[derive(Debug, Clone, PartialEq)]
pub struct NewJob {
    pub kind: JobKind,
    /// A JSON object with ids and codes only (no personal data: it is stored unencrypted).
    pub payload: Value,
    /// Earliest start (UTC). `None` = now. A past time counts as now (the queue clamps it).
    pub run_at: Option<DateTime<Utc>>,
    pub retry: Retry,
}

impl NewJob {
    pub fn new(kind: JobKind, payload: Value) -> Self {
        NewJob {
            kind,
            payload,
            run_at: None,
            retry: Retry::Never,
        }
    }

    pub fn run_at(mut self, run_at: DateTime<Utc>) -> Self {
        self.run_at = Some(run_at);
        self
    }

    pub fn retry(mut self, retry: Retry) -> Self {
        self.retry = retry;
        self
    }
}

/// Enqueues `job` inside `tx` (the tenant of `tx` owns the job). Returns the job id.
pub async fn enqueue(tx: &mut TenantTx, job: NewJob) -> Result<Uuid, JobsError> {
    let max_attempts = job.retry.max_attempts()?;
    check_payload(&job.payload)?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    insert_job(
        tx,
        tenant,
        &job.kind,
        &job.payload,
        job.run_at,
        max_attempts,
    )
    .await
}

pub(crate) fn check_payload(payload: &Value) -> Result<(), JobsError> {
    if !payload.is_object() {
        return Err(JobsError::InvalidPayload);
    }
    let size = serde_json::to_vec(payload)
        .map(|bytes| bytes.len())
        .map_err(|_| JobsError::InvalidPayload)?;
    if size > MAX_PAYLOAD_BYTES {
        return Err(JobsError::InvalidPayload);
    }
    Ok(())
}

/// The one INSERT into `jobs`. The AFTER INSERT trigger (`jobs_enqueue_claim`) creates the claim.
pub(crate) async fn insert_job(
    conn: &mut PgConnection,
    tenant: Uuid,
    kind: &JobKind,
    payload: &Value,
    run_at: Option<DateTime<Utc>>,
    max_attempts: i32,
) -> Result<Uuid, JobsError> {
    let id = sqlx::query_scalar(
        "INSERT INTO jobs (tenant_id, kind, payload, run_at, max_attempts) \
         VALUES ($1, $2, $3, COALESCE($4, now()), $5) RETURNING id",
    )
    .bind(tenant)
    .bind(kind.as_str())
    .bind(payload)
    .bind(run_at)
    .bind(max_attempts)
    .fetch_one(conn)
    .await?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn retry_bounds_match_the_database_check() {
        assert_eq!(Retry::Never.max_attempts().unwrap(), 1);
        assert_eq!(Retry::UpTo(2).max_attempts().unwrap(), 2);
        assert_eq!(Retry::UpTo(25).max_attempts().unwrap(), 25);
        for invalid in [0, 1, 26, 255] {
            assert!(matches!(
                Retry::UpTo(invalid).max_attempts(),
                Err(JobsError::InvalidRetry)
            ));
        }
    }

    #[test]
    fn payload_must_be_a_small_object() {
        assert!(check_payload(&json!({"employee_id": "x"})).is_ok());
        assert!(check_payload(&json!([1, 2])).is_err());
        assert!(check_payload(&json!("text")).is_err());
        let big = json!({"blob": "x".repeat(MAX_PAYLOAD_BYTES)});
        assert!(check_payload(&big).is_err());
    }
}
