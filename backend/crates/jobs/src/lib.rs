//! Layer 1 `jobs` (architecture/module-boundaries.md): the PostgreSQL job queue of ADR-0010.
//!
//! Producer side (any module, inside its own [`db::TenantTx`], so the job commits or rolls back
//! with the change that caused it):
//! - [`enqueue`] — one job ([`NewJob`]: kind, payload, earliest start, [`Retry`] policy).
//! - [`upsert_schedule`] / [`disable_schedule`] — recurring jobs per tenant ([`CronSchedule`]).
//! - [`publish`] — a [`DomainEvent`] in the outbox; the worker fans it out to subscribers.
//! - [`enqueue_external_write`] / [`rerun_external_write`] — writes to an external system: run at
//!   most once, idempotency key, `OUTCOME_UNKNOWN` + read-back (ADR-0010 M8).
//! - [`operations`] — a long action a person asked for, run by one job and found again by the
//!   client's idempotency key (T-0244 S4): start, status read, and the handler's state moves.
//!
//! Worker side (`bins/worker`, role `app_worker`): a [`Registry`] of [`JobHandler`]s,
//! [`ExternalWriteHandler`]s, event subscriptions and [`SystemTask`]s, run by [`Worker`]:
//! claim with `FOR UPDATE SKIP LOCKED` (`jobs_claim`), run each job in its tenant's context
//! (ADR-0002 A1.3), retry with [`Backoff`], dead-letter, heartbeat, stale-claim recovery,
//! graceful shutdown.
//!
//! Payloads and error texts are stored unencrypted and logged by id only: they carry ids and codes,
//! never personal data (CONSTRAINTS §6, QUALITY D).

mod enqueue;
mod error;
mod external;
mod handler;
mod names;
pub mod operations;
mod outbox;
mod reconcile;
mod registry;
mod schedule;
mod worker;

pub use enqueue::{MAX_PAYLOAD_BYTES, NewJob, Retry, enqueue};
pub use error::{IDEMPOTENCY_KEY_FIELD, IDEMPOTENCY_KEY_REUSED, JobsError};
pub use external::{
    ExternalAttempt, ExternalStatus, ExternalWriteJob, IdempotencyKey, enqueue_external_write,
    external_write_attempts, rerun_external_write,
};
pub use handler::{
    BoxFuture, ExternalWriteHandler, JobContext, JobFailure, JobHandler, ReadBack, SystemContext,
    SystemTask, WriteOutcome,
};
pub use names::{EventType, JobKind, ScheduleName, is_valid_name};
pub use outbox::{DomainEvent, OUTBOX_DISPATCH, publish, subscriber_payload};
pub use reconcile::RECONCILE;
pub use registry::{Backoff, JobOptions, Registry};
pub use schedule::{
    CronSchedule, SAUDI_UTC_OFFSET_MINUTES, SCHEDULE_ADVANCE, ScheduleSpec, disable_schedule,
    schedule_created_at, schedule_exists, upsert_schedule,
};
pub use worker::{RecoveredClaim, Worker, WorkerConfig};
