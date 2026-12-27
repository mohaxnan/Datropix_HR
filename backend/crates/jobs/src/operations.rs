//! Queued operations (T-0244 S4, migration 0102): a long action a person asked for, run by one job of
//! the queue, found again by the client's idempotency key.
//!
//! Producer side (the api, in the caller's [`TenantTx`]): [`start`] writes the operation and its job in
//! one transaction. The same `(kind, idempotency key)` again is the same operation: never a second job.
//! The same key with another subject, other parameters or another requester is
//! [`JobsError::IdempotencyKeyReused`]. [`find`] reads one operation for the status endpoint.
//!
//! Worker side (the job's handler): [`begin_attempt`] moves it to RUNNING (nothing to do when it is
//! already finished: a repeated run of a job that finished its work), then exactly one of [`succeed`],
//! [`fail`] or [`requeue`] (before a [`crate::JobFailure::Retry`]). A job that dies without finishing
//! its operation (worker lost on the last attempt) shows as FAILED with [`JOB_FAILED`] when read.
//!
//! Stored are ids and codes only (CONSTRAINTS §6): the request parameters, the outcome code and the
//! error code with its field details, never a message text or personal data.

use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, ErrorCode, FieldError};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::enqueue::insert_job;
use crate::{JobContext, JobFailure, JobKind, JobsError, Retry};

/// Largest serialized `request` of an operation (the table's CHECK).
pub const MAX_REQUEST_BYTES: usize = 1024;
/// Largest serialized result (the table's CHECK).
pub const MAX_RESULT_BYTES: usize = 8 * 1024;
/// At most this many field details of a failure are kept.
pub const MAX_ERROR_DETAILS: usize = 50;
/// The error code of an operation whose job ended without finishing it.
pub const JOB_FAILED: &str = "JOB_FAILED";

/// Where an operation stands. QUEUED → RUNNING → SUCCEEDED | FAILED, RUNNING → QUEUED between two
/// attempts of its job (database trigger `async_operations_forward`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
}

impl OperationStatus {
    pub const fn as_db(self) -> &'static str {
        match self {
            OperationStatus::Queued => "QUEUED",
            OperationStatus::Running => "RUNNING",
            OperationStatus::Succeeded => "SUCCEEDED",
            OperationStatus::Failed => "FAILED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Some(match value {
            "QUEUED" => OperationStatus::Queued,
            "RUNNING" => OperationStatus::Running,
            "SUCCEEDED" => OperationStatus::Succeeded,
            "FAILED" => OperationStatus::Failed,
            _ => return None,
        })
    }

    pub const fn is_finished(self) -> bool {
        matches!(self, OperationStatus::Succeeded | OperationStatus::Failed)
    }
}

/// An operation to start.
#[derive(Debug, Clone, PartialEq)]
pub struct NewOperation {
    /// The job kind that runs it (registered as an internal job in the worker).
    pub kind: JobKind,
    pub idempotency_key: Uuid,
    /// The record acted on.
    pub subject_id: Uuid,
    /// The parameters besides the subject: a JSON object of codes, at most [`MAX_REQUEST_BYTES`].
    pub request: Value,
    /// The api request that asked for it (the job's audit rows carry it).
    pub request_id: Option<Uuid>,
    pub requested_by_membership_id: Uuid,
    /// How often the job may run: the handler must be safe to repeat.
    pub retry: Retry,
}

/// One operation as stored, with the state of its job folded in.
#[derive(Debug, Clone, PartialEq)]
pub struct Operation {
    pub id: Uuid,
    pub kind: String,
    pub idempotency_key: Uuid,
    pub subject_id: Uuid,
    pub request: Value,
    pub request_id: Option<Uuid>,
    pub requested_by_membership_id: Uuid,
    pub job_id: Uuid,
    pub status: OperationStatus,
    /// SUCCEEDED: what the subject became (a code).
    pub outcome: Option<String>,
    /// FAILED: the error code (of the standard error format, or [`JOB_FAILED`]).
    pub error_code: Option<String>,
    /// FAILED: the field details of the error (at most [`MAX_ERROR_DETAILS`]).
    pub error_details: Vec<FieldError>,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

/// What [`start_new`] did.
#[derive(Debug, Clone, PartialEq)]
pub struct Started {
    pub operation: Operation,
    /// True = this call created the operation and its job; false = the key had started it before.
    /// What belongs to the request itself (an audit entry of what was asked) is written only once.
    pub created: bool,
}

/// Starts the operation in `tx` (its job commits with it), or returns the one this key already
/// started. Concurrent starts with one key wait for each other (a transaction advisory lock), so
/// only one of them creates the job.
pub async fn start(tx: &mut TenantTx, new: &NewOperation) -> Result<Operation, JobsError> {
    start_new(tx, new).await.map(|started| started.operation)
}

/// [`start`] that also says whether this call created the operation.
pub async fn start_new(tx: &mut TenantTx, new: &NewOperation) -> Result<Started, JobsError> {
    check_request(&new.request)?;
    let max_attempts = new.retry.max_attempts()?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!(
            "jobs.operation/{tenant}/{}/{}",
            new.kind.as_str(),
            new.idempotency_key
        ))
        .execute(&mut **tx)
        .await?;
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM async_operations WHERE tenant_id = $1 AND kind = $2 AND idempotency_key = $3",
    )
    .bind(tenant)
    .bind(new.kind.as_str())
    .bind(new.idempotency_key)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(id) = existing {
        let operation = read(tx, tenant, id).await?.ok_or(JobsError::NotFound)?;
        if operation.subject_id != new.subject_id
            || operation.request != new.request
            || operation.requested_by_membership_id != new.requested_by_membership_id
        {
            return Err(JobsError::IdempotencyKeyReused);
        }
        return Ok(Started {
            operation,
            created: false,
        });
    }
    let job_id = insert_job(
        tx,
        tenant,
        &new.kind,
        &json!({ "subject_id": new.subject_id }),
        None,
        max_attempts,
    )
    .await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO async_operations (tenant_id, kind, idempotency_key, subject_id, request, request_id, \
         requested_by_membership_id, job_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(tenant)
    .bind(new.kind.as_str())
    .bind(new.idempotency_key)
    .bind(new.subject_id)
    .bind(&new.request)
    .bind(new.request_id)
    .bind(new.requested_by_membership_id)
    .bind(job_id)
    .fetch_one(&mut **tx)
    .await?;
    let operation = read(tx, tenant, id).await?.ok_or(JobsError::NotFound)?;
    Ok(Started {
        operation,
        created: true,
    })
}

/// One operation of the transaction's tenant (RLS), or None.
pub async fn find(tx: &mut TenantTx, id: Uuid) -> Result<Option<Operation>, JobsError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    read(tx, tenant, id).await
}

/// The operation of the job being run, moved to RUNNING. None = nothing to do: no operation belongs
/// to the job, or it is already finished (the work was done by an earlier attempt).
pub async fn begin_attempt(job: &JobContext) -> Result<Option<Operation>, JobFailure> {
    let tenant = *job.tenant.tenant_id.as_uuid();
    let mut tx = job.begin().await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "UPDATE async_operations SET status = 'RUNNING', started_at = COALESCE(started_at, now()) \
         WHERE tenant_id = $1 AND job_id = $2 AND status IN ('QUEUED', 'RUNNING') RETURNING id",
    )
    .bind(tenant)
    .bind(job.job_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let operation = match id {
        Some(id) => read(&mut tx, tenant, id).await?,
        None => None,
    };
    tx.commit().await?;
    Ok(operation)
}

/// SUCCEEDED, with what the subject became (`outcome`, a code).
pub async fn succeed(job: &JobContext, id: Uuid, outcome: &str) -> Result<(), JobFailure> {
    let result = json!({ "outcome": safe_code(outcome) });
    finish(job, id, OperationStatus::Succeeded, &result, None).await
}

/// FAILED with the error the action answered: its code and field details, never its message.
pub async fn fail(job: &JobContext, id: Uuid, error: &AppError) -> Result<(), JobFailure> {
    let (code, result) = failure_of(error);
    finish(job, id, OperationStatus::Failed, &result, Some(&code)).await
}

/// Back to QUEUED: the job is about to return [`JobFailure::Retry`] and runs again later.
pub async fn requeue(job: &JobContext, id: Uuid) -> Result<(), JobFailure> {
    let tenant = *job.tenant.tenant_id.as_uuid();
    let mut tx = job.begin().await?;
    sqlx::query(
        "UPDATE async_operations SET status = 'QUEUED' \
         WHERE tenant_id = $1 AND id = $2 AND status = 'RUNNING'",
    )
    .bind(tenant)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    tx.commit().await?;
    Ok(())
}

async fn finish(
    job: &JobContext,
    id: Uuid,
    status: OperationStatus,
    result: &Value,
    error_code: Option<&str>,
) -> Result<(), JobFailure> {
    let tenant = *job.tenant.tenant_id.as_uuid();
    let mut tx = job.begin().await?;
    // A finished operation is left alone (the trigger would refuse it anyway).
    sqlx::query(
        "UPDATE async_operations SET status = $3, result = $4, error_code = $5, finished_at = now() \
         WHERE tenant_id = $1 AND id = $2 AND status IN ('QUEUED', 'RUNNING')",
    )
    .bind(tenant)
    .bind(id)
    .bind(status.as_db())
    .bind(result)
    .bind(error_code)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    tx.commit().await?;
    Ok(())
}

fn failed(error: sqlx::Error) -> JobFailure {
    db::DbError::from(error).into()
}

fn check_request(request: &Value) -> Result<(), JobsError> {
    let size = serde_json::to_vec(request)
        .map(|bytes| bytes.len())
        .map_err(|_| JobsError::InvalidPayload)?;
    if !request.is_object() || size > MAX_REQUEST_BYTES {
        return Err(JobsError::InvalidPayload);
    }
    Ok(())
}

/// `^[A-Z][A-Z0-9_]{0,63}$` (the table's CHECK), else [`JOB_FAILED`].
fn safe_code(value: &str) -> String {
    let mut bytes = value.bytes();
    let valid = value.len() <= 64
        && bytes.next().is_some_and(|byte| byte.is_ascii_uppercase())
        && bytes.all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_');
    if valid {
        value.to_owned()
    } else {
        JOB_FAILED.to_owned()
    }
}

fn error_code_name(code: ErrorCode) -> String {
    match serde_json::to_value(code) {
        Ok(Value::String(name)) => safe_code(&name),
        _ => JOB_FAILED.to_owned(),
    }
}

/// The stored code and result of a failure: the error code and as many field details (at most
/// [`MAX_ERROR_DETAILS`]) as fit in [`MAX_RESULT_BYTES`].
fn failure_of(error: &AppError) -> (String, Value) {
    let mut details: Vec<Value> = error
        .details
        .iter()
        .take(MAX_ERROR_DETAILS)
        .map(|detail| json!({ "field": detail.field, "code": detail.code }))
        .collect();
    loop {
        let result = json!({ "details": details });
        let fits = serde_json::to_vec(&result).is_ok_and(|bytes| bytes.len() <= MAX_RESULT_BYTES);
        if fits || details.is_empty() {
            return (error_code_name(error.code), result);
        }
        details.pop();
    }
}

fn details_of(result: Option<&Value>) -> Vec<FieldError> {
    let Some(Value::Array(details)) = result.and_then(|value| value.get("details")) else {
        return Vec::new();
    };
    details
        .iter()
        .filter_map(|detail| {
            Some(FieldError {
                field: detail.get("field")?.as_str()?.to_owned(),
                code: detail.get("code")?.as_str()?.to_owned(),
            })
        })
        .collect()
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    kind: String,
    idempotency_key: Uuid,
    subject_id: Uuid,
    request: Value,
    request_id: Option<Uuid>,
    requested_by_membership_id: Uuid,
    job_id: Uuid,
    status: String,
    result: Option<Value>,
    error_code: Option<String>,
    created_at: DateTime<Utc>,
    started_at: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
    job_outcome: Option<String>,
    job_finished_at: Option<DateTime<Utc>>,
}

async fn read(
    conn: &mut PgConnection,
    tenant: Uuid,
    id: Uuid,
) -> Result<Option<Operation>, JobsError> {
    let row: Option<Row> = sqlx::query_as(
        "SELECT o.id, o.kind, o.idempotency_key, o.subject_id, o.request, o.request_id, \
                o.requested_by_membership_id, o.job_id, o.status, o.result, o.error_code, o.created_at, \
                o.started_at, o.finished_at, j.outcome AS job_outcome, j.finished_at AS job_finished_at \
         FROM async_operations AS o JOIN jobs AS j ON j.tenant_id = o.tenant_id AND j.id = o.job_id \
         WHERE o.tenant_id = $1 AND o.id = $2",
    )
    .bind(tenant)
    .bind(id)
    .fetch_optional(conn)
    .await?;
    row.map(operation_of).transpose()
}

fn operation_of(row: Row) -> Result<Operation, JobsError> {
    let stored = OperationStatus::from_db(&row.status).ok_or(JobsError::NotFound)?;
    // The job ended (dead-lettered, or done without finishing it) and the operation was left open.
    let abandoned = !stored.is_finished() && row.job_outcome.is_some();
    let (status, error_code, finished_at) = if abandoned {
        (
            OperationStatus::Failed,
            Some(JOB_FAILED.to_owned()),
            row.job_finished_at,
        )
    } else {
        (stored, row.error_code, row.finished_at)
    };
    let outcome = row
        .result
        .as_ref()
        .and_then(|result| result.get("outcome"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    Ok(Operation {
        id: row.id,
        kind: row.kind,
        idempotency_key: row.idempotency_key,
        subject_id: row.subject_id,
        request: row.request,
        request_id: row.request_id,
        requested_by_membership_id: row.requested_by_membership_id,
        job_id: row.job_id,
        status,
        outcome,
        error_code,
        error_details: details_of(row.result.as_ref()),
        created_at: row.created_at,
        started_at: row.started_at,
        finished_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_round_trips_through_the_database_codes() {
        for status in [
            OperationStatus::Queued,
            OperationStatus::Running,
            OperationStatus::Succeeded,
            OperationStatus::Failed,
        ] {
            assert_eq!(OperationStatus::from_db(status.as_db()), Some(status));
        }
        assert_eq!(OperationStatus::from_db("queued"), None);
        assert!(OperationStatus::Failed.is_finished());
        assert!(!OperationStatus::Running.is_finished());
    }

    #[test]
    fn codes_that_do_not_fit_the_check_become_job_failed() {
        assert_eq!(safe_code("CALCULATED"), "CALCULATED");
        assert_eq!(safe_code("calculated"), JOB_FAILED);
        assert_eq!(safe_code(""), JOB_FAILED);
        assert_eq!(safe_code(&"A".repeat(65)), JOB_FAILED);
        assert_eq!(error_code_name(ErrorCode::Conflict), "CONFLICT");
        assert_eq!(error_code_name(ErrorCode::Forbidden), "FORBIDDEN");
    }

    #[test]
    fn a_failure_keeps_codes_and_details_within_the_limits() {
        let mut error = AppError::new(ErrorCode::Conflict, "a message that is never stored");
        error.details = (0..200)
            .map(|index| FieldError {
                field: format!("employee:E{index:04}{}", "X".repeat(150)),
                code: "WAGE_CHANGED".to_owned(),
            })
            .collect();
        let (code, result) = failure_of(&error);
        assert_eq!(code, "CONFLICT");
        assert!(serde_json::to_vec(&result).unwrap().len() <= MAX_RESULT_BYTES);
        let kept = details_of(Some(&result));
        assert!(!kept.is_empty() && kept.len() <= MAX_ERROR_DETAILS);
        assert_eq!(kept[0], error.details[0]);
        assert!(!result.to_string().contains("message"));
    }

    #[test]
    fn a_request_is_a_small_object() {
        assert!(check_request(&json!({})).is_ok());
        assert!(check_request(&json!({"accept_repeats": "abc"})).is_ok());
        assert!(check_request(&json!([1])).is_err());
        assert!(check_request(&json!({"x": "y".repeat(MAX_REQUEST_BYTES)})).is_err());
    }
}
