//! The one error type of the jobs crate. Messages never contain caller values (payloads, names
//! typed by a user): they may end up in logs.

use db::DbError;
use kernel::{AppError, ErrorCode, FieldError};

/// The field of the `Idempotency-Key` header in error details.
pub const IDEMPOTENCY_KEY_FIELD: &str = "idempotency_key";
/// The detail code of [`JobsError::IdempotencyKeyReused`].
pub const IDEMPOTENCY_KEY_REUSED: &str = "IDEMPOTENCY_KEY_REUSED";

#[derive(Debug, thiserror::Error)]
pub enum JobsError {
    /// A job kind, event type or schedule name does not match `^[a-z][a-z0-9_.]{0,62}$`.
    /// The field says which kind of name it was, never the value.
    #[error("invalid {0}")]
    InvalidName(&'static str),
    /// Not a 5-field cron expression, or a UTC offset outside -12:00..+14:00.
    #[error("invalid cron schedule")]
    InvalidCron,
    /// The cron expression has no occurrence after the given time (e.g. 30 February).
    #[error("cron schedule has no next occurrence")]
    NoNextOccurrence,
    /// `Retry::UpTo(n)` with n outside 2..=25.
    #[error("invalid retry policy")]
    InvalidRetry,
    /// The payload is not a JSON object or is larger than [`crate::MAX_PAYLOAD_BYTES`].
    #[error("invalid job payload")]
    InvalidPayload,
    /// An external write with this idempotency key (action request + attempt) already exists.
    #[error("an external write with this idempotency key already exists")]
    DuplicateIdempotencyKey,
    /// A re-run is allowed only after the last attempt failed or ended with an unknown outcome.
    #[error("the external write cannot be re-run in its current state")]
    RerunNotAllowed,
    /// An operation with this idempotency key exists for another subject, other parameters or
    /// another requester (T-0244 S4).
    #[error("the idempotency key was used for another request")]
    IdempotencyKeyReused,
    /// The schedule name is already taken (concurrent create).
    #[error("conflict with a concurrent change")]
    Conflict,
    /// The schedule / external action does not exist in this tenant.
    #[error("not found")]
    NotFound,
    /// A worker registration mistake (duplicate kind, reserved `jobs.` prefix, subscription to an
    /// unknown kind, invalid worker configuration). Found at worker start, never at run time.
    #[error("invalid worker registration: {0}")]
    InvalidRegistration(&'static str),
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for JobsError {
    fn from(error: sqlx::Error) -> Self {
        JobsError::Db(DbError::from(error))
    }
}

impl JobsError {
    /// The SQLSTATE of a failed statement, if any.
    pub(crate) fn sqlstate(&self) -> Option<String> {
        match self {
            JobsError::Db(error) => error.sqlstate(),
            _ => None,
        }
    }
}

impl From<JobsError> for AppError {
    fn from(error: JobsError) -> Self {
        match error {
            JobsError::DuplicateIdempotencyKey
            | JobsError::RerunNotAllowed
            | JobsError::Conflict => AppError::new(
                ErrorCode::Conflict,
                "The request conflicts with the current state.",
            ),
            JobsError::NotFound => AppError::not_found(),
            // The api answers 422 for it (`idempotency_key` IDEMPOTENCY_KEY_REUSED).
            JobsError::IdempotencyKeyReused => AppError {
                code: ErrorCode::ValidationFailed,
                message: "This Idempotency-Key was used for another request.".to_owned(),
                details: vec![FieldError {
                    field: IDEMPOTENCY_KEY_FIELD.to_owned(),
                    code: IDEMPOTENCY_KEY_REUSED.to_owned(),
                }],
            },
            // Every other variant is a programming or infrastructure error from the caller's view.
            _ => AppError::internal(),
        }
    }
}
