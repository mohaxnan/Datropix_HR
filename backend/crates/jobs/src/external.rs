//! External writes (ADR-0010 "External writes are never auto-retried"): a job that writes to an
//! external system runs at most once automatically. Its ledger row in `job_external_actions` carries
//! the idempotency key = (action request id, attempt number); a second job with the same key is
//! refused by the database. After a timeout or a crash the attempt ends as `OUTCOME_UNKNOWN` and the
//! worker runs a read-back reconcile; only a human starts a new attempt ([`rerun_external_write`]).

use std::fmt;

use chrono::{DateTime, Utc};
use db::TenantTx;
use serde_json::Value;
use uuid::Uuid;

use crate::enqueue::{check_payload, insert_job};
use crate::{JobKind, JobsError};

/// The key an external system sees (`<action_request_id>:<attempt>`), so the same attempt is
/// never applied twice there either.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IdempotencyKey {
    pub action_request_id: Uuid,
    /// 1 for the first run; a human re-run takes the next number.
    pub attempt: u32,
}

impl fmt::Display for IdempotencyKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{}", self.action_request_id, self.attempt)
    }
}

/// Where one attempt stands. Moves only forward (database trigger):
/// `Pending → Running → Succeeded | Failed | OutcomeUnknown`, `Pending → Failed`,
/// `OutcomeUnknown → Succeeded | Failed` (read-back).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalStatus {
    Pending,
    Running,
    Succeeded,
    /// The external system did NOT apply the write (definite answer).
    Failed,
    /// Timeout or crash during the write: it may or may not have been applied. A read-back
    /// reconcile job is queued; if it cannot decide, a human must.
    OutcomeUnknown,
}

impl ExternalStatus {
    pub(crate) fn as_db(self) -> &'static str {
        match self {
            ExternalStatus::Pending => "pending",
            ExternalStatus::Running => "running",
            ExternalStatus::Succeeded => "succeeded",
            ExternalStatus::Failed => "failed",
            ExternalStatus::OutcomeUnknown => "outcome_unknown",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        Some(match value {
            "pending" => ExternalStatus::Pending,
            "running" => ExternalStatus::Running,
            "succeeded" => ExternalStatus::Succeeded,
            "failed" => ExternalStatus::Failed,
            "outcome_unknown" => ExternalStatus::OutcomeUnknown,
            _ => return None,
        })
    }
}

/// The job created for one attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExternalWriteJob {
    pub job_id: Uuid,
    pub key: IdempotencyKey,
}

/// One attempt of an action request, for screens and the reconcile flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalAttempt {
    pub key: IdempotencyKey,
    pub job_id: Uuid,
    pub status: ExternalStatus,
    /// Safe error text written by the worker (no personal data).
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Enqueues the FIRST attempt of an external write (attempt 1) in the caller's transaction, after
/// the human confirmation. `kind` must be registered with
/// [`crate::Registry::register_external_write`] in the worker. A second call for the same
/// `action_request_id` fails with [`JobsError::DuplicateIdempotencyKey`]; the transaction is then
/// aborted and must be rolled back.
pub async fn enqueue_external_write(
    tx: &mut TenantTx,
    kind: &JobKind,
    payload: &Value,
    action_request_id: Uuid,
) -> Result<ExternalWriteJob, JobsError> {
    check_payload(payload)?;
    let key = IdempotencyKey {
        action_request_id,
        attempt: 1,
    };
    insert_attempt(tx, kind, payload, key).await
}

/// A HUMAN re-run: a new attempt (next number) with the same kind and payload. Allowed only when the
/// latest attempt is `Failed` or `OutcomeUnknown` (the caller shows the warning for the second case:
/// the earlier attempt may have been applied). Never called by the worker.
pub async fn rerun_external_write(
    tx: &mut TenantTx,
    action_request_id: Uuid,
) -> Result<ExternalWriteJob, JobsError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // No row lock (the api role has no UPDATE right): two concurrent re-runs both pick attempt
    // n+1 and the UNIQUE key refuses the second one (DuplicateIdempotencyKey).
    let latest: Option<(i32, String, String, Value)> = sqlx::query_as(
        "SELECT a.attempt, a.status, j.kind, j.payload \
         FROM job_external_actions AS a \
         JOIN jobs AS j ON j.tenant_id = a.tenant_id AND j.id = a.job_id \
         WHERE a.tenant_id = $1 AND a.action_request_id = $2 \
         ORDER BY a.attempt DESC LIMIT 1",
    )
    .bind(tenant)
    .bind(action_request_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((attempt, status, kind, payload)) = latest else {
        return Err(JobsError::NotFound);
    };
    match ExternalStatus::from_db(&status) {
        Some(ExternalStatus::Failed | ExternalStatus::OutcomeUnknown) => {}
        _ => return Err(JobsError::RerunNotAllowed),
    }
    let next = u32::try_from(attempt)
        .ok()
        .and_then(|attempt| attempt.checked_add(1))
        .ok_or(JobsError::RerunNotAllowed)?;
    let kind = JobKind::parse(&kind)?;
    let key = IdempotencyKey {
        action_request_id,
        attempt: next,
    };
    insert_attempt(tx, &kind, &payload, key).await
}

/// Every attempt of one action request, oldest first.
pub async fn external_write_attempts(
    tx: &mut TenantTx,
    action_request_id: Uuid,
) -> Result<Vec<ExternalAttempt>, JobsError> {
    #[derive(sqlx::FromRow)]
    struct Row {
        attempt: i32,
        job_id: Uuid,
        status: String,
        last_error: Option<String>,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
    }

    let tenant = *tx.tenant().tenant_id.as_uuid();
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT attempt, job_id, status, last_error, created_at, updated_at \
         FROM job_external_actions WHERE tenant_id = $1 AND action_request_id = $2 \
         ORDER BY attempt",
    )
    .bind(tenant)
    .bind(action_request_id)
    .fetch_all(&mut **tx)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(ExternalAttempt {
                key: IdempotencyKey {
                    action_request_id,
                    attempt: u32::try_from(row.attempt).map_err(|_| JobsError::NotFound)?,
                },
                job_id: row.job_id,
                status: ExternalStatus::from_db(&row.status).ok_or(JobsError::NotFound)?,
                last_error: row.last_error,
                created_at: row.created_at,
                updated_at: row.updated_at,
            })
        })
        .collect()
}

async fn insert_attempt(
    tx: &mut TenantTx,
    kind: &JobKind,
    payload: &Value,
    key: IdempotencyKey,
) -> Result<ExternalWriteJob, JobsError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let attempt = i32::try_from(key.attempt).map_err(|_| JobsError::RerunNotAllowed)?;
    // max_attempts = 1: the queue never runs it twice (the ledger trigger refuses anything else).
    let job_id = insert_job(tx, tenant, kind, payload, None, 1).await?;
    let inserted = sqlx::query(
        "INSERT INTO job_external_actions (tenant_id, action_request_id, attempt, job_id) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(tenant)
    .bind(key.action_request_id)
    .bind(attempt)
    .bind(job_id)
    .execute(&mut **tx)
    .await;
    match inserted.map_err(JobsError::from) {
        Ok(_) => Ok(ExternalWriteJob { job_id, key }),
        Err(error) if error.sqlstate().as_deref() == Some("23505") => {
            Err(JobsError::DuplicateIdempotencyKey)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_round_trips_through_the_database_codes() {
        for status in [
            ExternalStatus::Pending,
            ExternalStatus::Running,
            ExternalStatus::Succeeded,
            ExternalStatus::Failed,
            ExternalStatus::OutcomeUnknown,
        ] {
            assert_eq!(ExternalStatus::from_db(status.as_db()), Some(status));
        }
        assert_eq!(ExternalStatus::from_db("OUTCOME_UNKNOWN"), None);
    }

    #[test]
    fn idempotency_key_is_request_and_attempt() {
        let key = IdempotencyKey {
            action_request_id: Uuid::nil(),
            attempt: 3,
        };
        assert_eq!(key.to_string(), "00000000-0000-0000-0000-000000000000:3");
    }
}
