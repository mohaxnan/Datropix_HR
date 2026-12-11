//! What a module implements to run work in the worker.
//!
//! - [`JobHandler`]: an internal job (tenant-owned, may retry with backoff).
//! - [`ExternalWriteHandler`]: a write to an external system: runs at most once, reports a definite
//!   or unknown outcome, and can read back whether a write was applied.
//! - [`SystemTask`]: tenant-less periodic work of the platform (e.g. the identity event feed of
//!   ADR-0017 D2.12), calling SECURITY DEFINER doors in a [`db::SystemTx`].
//!
//! The traits are object-safe without an extra crate: methods return a boxed future.

use std::future::Future;
use std::pin::Pin;

use db::{Database, DbError, TenantTx};
use kernel::TenantContext;
use serde::de::DeserializeOwned;
use serde_json::Value;
use uuid::Uuid;

use crate::{IdempotencyKey, JobKind, JobsError};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// One claimed job, as its handler sees it. Database work goes through [`JobContext::begin`], a
/// transaction bound to the job's tenant (ADR-0002 A1.3): RLS shows that tenant only.
#[derive(Clone)]
pub struct JobContext {
    pub job_id: Uuid,
    pub tenant: TenantContext,
    pub kind: JobKind,
    pub payload: Value,
    /// 1 for the first run.
    pub attempt: u32,
    pub max_attempts: u32,
    database: Database,
}

impl JobContext {
    pub(crate) fn new(
        job_id: Uuid,
        tenant: TenantContext,
        kind: JobKind,
        payload: Value,
        attempt: u32,
        max_attempts: u32,
        database: Database,
    ) -> Self {
        JobContext {
            job_id,
            tenant,
            kind,
            payload,
            attempt,
            max_attempts,
            database,
        }
    }

    /// The context of another job of the same tenant (the original write, for a read-back).
    pub(crate) fn for_original(&self, job_id: Uuid, kind: JobKind, payload: Value) -> Self {
        JobContext::new(
            job_id,
            self.tenant,
            kind,
            payload,
            1,
            1,
            self.database.clone(),
        )
    }

    /// A transaction of this job's tenant. Enqueue follow-up jobs / publish events in it, so they
    /// commit together with the job's own writes.
    pub async fn begin(&self) -> Result<TenantTx, DbError> {
        self.database.begin_tenant(&self.tenant).await
    }

    /// The payload as `T`. A payload that does not fit is a permanent failure (retrying cannot help).
    pub fn payload_as<T: DeserializeOwned>(&self) -> Result<T, JobFailure> {
        serde_json::from_value(self.payload.clone())
            .map_err(|_| JobFailure::permanent("payload does not match the job kind"))
    }
}

/// Why a job did not finish. The reason is a static text: it is stored in `jobs.last_error` and
/// logged, so it can never carry personal data or a value from the payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobFailure {
    /// Temporary: run again after the backoff while attempts are left, then dead-letter.
    Retry(&'static str),
    /// Will never succeed: dead-letter now.
    Permanent(&'static str),
}

impl JobFailure {
    pub const fn retry(reason: &'static str) -> Self {
        JobFailure::Retry(reason)
    }

    pub const fn permanent(reason: &'static str) -> Self {
        JobFailure::Permanent(reason)
    }

    pub fn reason(&self) -> &'static str {
        match self {
            JobFailure::Retry(reason) | JobFailure::Permanent(reason) => reason,
        }
    }
}

impl From<DbError> for JobFailure {
    fn from(error: DbError) -> Self {
        match error {
            DbError::MissingTenantContext => JobFailure::permanent("database: missing tenant"),
            DbError::Unavailable(_) => JobFailure::retry("database unavailable"),
            DbError::Query(_) => JobFailure::retry("database statement failed"),
        }
    }
}

impl From<JobsError> for JobFailure {
    fn from(error: JobsError) -> Self {
        match error {
            JobsError::Db(error) => error.into(),
            _ => JobFailure::permanent("invalid job request"),
        }
    }
}

/// An internal job kind.
pub trait JobHandler: Send + Sync + 'static {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>>;
}

/// Result of one external write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteOutcome {
    /// The external system confirmed the write.
    Applied,
    /// The external system definitely did NOT apply it (validation error, refused).
    NotApplied(&'static str),
    /// No definite answer (connection lost after sending, 5xx after sending...). The worker marks
    /// the attempt `OUTCOME_UNKNOWN` and queues a read-back.
    Unknown(&'static str),
}

/// Result of a read-back: did the attempt with this key reach the external system?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadBack {
    Applied,
    NotApplied,
    /// Still cannot tell: the reconcile job retries with backoff, then a human decides.
    Unknown,
}

/// A job kind that writes to an external system (ADR-0010). Never retried automatically: `write`
/// is called at most once per attempt; pass the [`IdempotencyKey`] to the external system where it
/// supports one.
pub trait ExternalWriteHandler: Send + Sync + 'static {
    fn write<'a>(&'a self, job: &'a JobContext, key: IdempotencyKey)
    -> BoxFuture<'a, WriteOutcome>;

    /// Read-only check after an unknown outcome. `job` is the original job (kind + payload).
    fn read_back<'a>(&'a self, job: &'a JobContext, key: IdempotencyKey)
    -> BoxFuture<'a, ReadBack>;
}

/// What a [`SystemTask`] gets: the worker's pool (role `app_worker`). Use
/// [`Database::begin_without_tenant`] to call the SECURITY DEFINER doors it is allowed to.
#[derive(Clone)]
pub struct SystemContext {
    database: Database,
}

impl SystemContext {
    pub(crate) fn new(database: Database) -> Self {
        SystemContext { database }
    }

    pub fn database(&self) -> &Database {
        &self.database
    }
}

/// Tenant-less periodic work. Runs every `interval` on EVERY worker instance (not a cluster
/// singleton): the task must be safe to run concurrently (e.g. the event feed's apply door skips
/// events at or below its high-water mark).
pub trait SystemTask: Send + Sync + 'static {
    fn run<'a>(&'a self, context: &'a SystemContext) -> BoxFuture<'a, Result<(), JobFailure>>;
}
