//! What the worker can run: handlers per job kind, event subscriptions, system tasks. Built once
//! in the composition root (`bins/worker`) and checked by [`crate::Worker::new`].

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use uuid::Uuid;

use crate::outbox::OUTBOX_DISPATCH;
use crate::reconcile::RECONCILE;
use crate::schedule::SCHEDULE_ADVANCE;
use crate::{EventType, ExternalWriteHandler, JobHandler, JobKind, JobsError, Retry, SystemTask};

/// Prefix reserved for the built-in kinds ([`OUTBOX_DISPATCH`], `jobs.external.reconcile`,
/// `jobs.schedule.advance`).
const RESERVED_PREFIX: &str = "jobs.";

/// Exponential backoff between attempts of an internal job: `base * 2^(attempt-1)`, capped at
/// `max`, minus a jitter of 0–20 % derived from the job id (spreads a burst of failures).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backoff {
    pub base: Duration,
    pub max: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Backoff {
            base: Duration::from_secs(30),
            max: Duration::from_secs(60 * 60),
        }
    }
}

impl Backoff {
    /// Delay before the attempt that follows `failed_attempt` (1-based).
    pub fn delay(&self, failed_attempt: u32, job_id: Uuid) -> Duration {
        let exponent = failed_attempt.saturating_sub(1).min(20);
        let full = self.base.saturating_mul(1_u32 << exponent).min(self.max);
        let jitter_percent = u32::from(job_id.as_bytes()[15] % 21);
        full.saturating_sub(full * jitter_percent / 100)
    }
}

/// Options of an internal job kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobOptions {
    pub backoff: Backoff,
    /// A run longer than this is cancelled and counts as a retryable failure.
    pub timeout: Duration,
}

impl Default for JobOptions {
    fn default() -> Self {
        JobOptions {
            backoff: Backoff::default(),
            timeout: Duration::from_secs(5 * 60),
        }
    }
}

pub(crate) struct InternalEntry {
    pub(crate) handler: Arc<dyn JobHandler>,
    pub(crate) options: JobOptions,
}

pub(crate) struct ExternalEntry {
    pub(crate) handler: Arc<dyn ExternalWriteHandler>,
    /// A write longer than this ends as OUTCOME_UNKNOWN (it may still land).
    pub(crate) timeout: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Subscription {
    pub(crate) kind: JobKind,
    pub(crate) retry: Retry,
}

pub(crate) struct SystemEntry {
    pub(crate) name: JobKind,
    pub(crate) every: Duration,
    pub(crate) task: Arc<dyn SystemTask>,
}

/// Everything the worker can run.
#[derive(Default)]
pub struct Registry {
    pub(crate) internal: BTreeMap<JobKind, InternalEntry>,
    pub(crate) external: BTreeMap<JobKind, ExternalEntry>,
    pub(crate) subscriptions: BTreeMap<EventType, Vec<Subscription>>,
    pub(crate) system: Vec<SystemEntry>,
}

impl Registry {
    pub fn new() -> Self {
        Registry::default()
    }

    /// An internal job kind.
    pub fn register_job(
        &mut self,
        kind: JobKind,
        handler: impl JobHandler,
        options: JobOptions,
    ) -> Result<(), JobsError> {
        self.check_new_kind(&kind)?;
        if options.timeout.is_zero() || options.backoff.base.is_zero() {
            return Err(JobsError::InvalidRegistration("zero timeout or backoff"));
        }
        self.internal.insert(
            kind,
            InternalEntry {
                handler: Arc::new(handler),
                options,
            },
        );
        Ok(())
    }

    /// An external-write job kind (enqueued with [`crate::enqueue_external_write`]).
    pub fn register_external_write(
        &mut self,
        kind: JobKind,
        handler: impl ExternalWriteHandler,
        timeout: Duration,
    ) -> Result<(), JobsError> {
        self.check_new_kind(&kind)?;
        if timeout.is_zero() {
            return Err(JobsError::InvalidRegistration("zero timeout"));
        }
        self.external.insert(
            kind,
            ExternalEntry {
                handler: Arc::new(handler),
                timeout,
            },
        );
        Ok(())
    }

    /// Every event of `event_type` enqueues one job of `kind` (an INTERNAL kind of this registry)
    /// with payload `{event_id, event_type, event}`.
    pub fn subscribe(
        &mut self,
        event_type: EventType,
        kind: JobKind,
        retry: Retry,
    ) -> Result<(), JobsError> {
        retry.max_attempts()?;
        if !self.internal.contains_key(&kind) {
            return Err(JobsError::InvalidRegistration(
                "subscription to a kind that is not a registered internal job",
            ));
        }
        let subscribers = self.subscriptions.entry(event_type).or_default();
        if subscribers.iter().any(|existing| existing.kind == kind) {
            return Err(JobsError::InvalidRegistration("duplicate subscription"));
        }
        subscribers.push(Subscription { kind, retry });
        Ok(())
    }

    /// Tenant-less work every `every` (at least 1 s) on each worker instance.
    pub fn register_system_task(
        &mut self,
        name: JobKind,
        every: Duration,
        task: impl SystemTask,
    ) -> Result<(), JobsError> {
        if every < Duration::from_secs(1) {
            return Err(JobsError::InvalidRegistration(
                "system task interval below 1 s",
            ));
        }
        if self.system.iter().any(|entry| entry.name == name) {
            return Err(JobsError::InvalidRegistration("duplicate system task"));
        }
        self.system.push(SystemEntry {
            name,
            every,
            task: Arc::new(task),
        });
        Ok(())
    }

    /// The job kinds subscribed to `event_type`, in subscription order (for the composition root's
    /// tests).
    pub fn subscribers(&self, event_type: &EventType) -> Vec<&JobKind> {
        self.subscriptions
            .get(event_type)
            .map(|subscribers| subscribers.iter().map(|one| &one.kind).collect())
            .unwrap_or_default()
    }

    /// Every job kind the worker claims: the built-ins plus the registered ones.
    pub fn claimable_kinds(&self) -> Vec<String> {
        let built_in = [OUTBOX_DISPATCH, RECONCILE, SCHEDULE_ADVANCE];
        let mut kinds: BTreeSet<&str> = built_in.iter().map(JobKind::as_str).collect();
        kinds.extend(self.internal.keys().map(JobKind::as_str));
        kinds.extend(self.external.keys().map(JobKind::as_str));
        kinds.into_iter().map(str::to_owned).collect()
    }

    fn check_new_kind(&self, kind: &JobKind) -> Result<(), JobsError> {
        if kind.as_str().starts_with(RESERVED_PREFIX) {
            return Err(JobsError::InvalidRegistration(
                "the jobs. prefix is reserved",
            ));
        }
        if self.internal.contains_key(kind) || self.external.contains_key(kind) {
            return Err(JobsError::InvalidRegistration("duplicate job kind"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BoxFuture, JobContext, JobFailure};

    struct Noop;
    impl JobHandler for Noop {
        fn run<'a>(&'a self, _job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
            Box::pin(async { Ok(()) })
        }
    }

    const KIND: JobKind = JobKind::from_static("demo.echo");

    #[test]
    fn backoff_doubles_up_to_the_cap_with_bounded_jitter() {
        let backoff = Backoff {
            base: Duration::from_secs(10),
            max: Duration::from_secs(100),
        };
        let no_jitter = Uuid::from_bytes([0; 16]); // 0 % 21 = 0
        assert_eq!(backoff.delay(1, no_jitter), Duration::from_secs(10));
        assert_eq!(backoff.delay(2, no_jitter), Duration::from_secs(20));
        assert_eq!(backoff.delay(4, no_jitter), Duration::from_secs(80));
        assert_eq!(backoff.delay(5, no_jitter), Duration::from_secs(100));
        assert_eq!(backoff.delay(u32::MAX, no_jitter), Duration::from_secs(100));
        let mut bytes = [0; 16];
        bytes[15] = 20; // 20 % jitter
        assert_eq!(
            backoff.delay(1, Uuid::from_bytes(bytes)),
            Duration::from_secs(8)
        );
    }

    #[test]
    fn registration_mistakes_are_refused() {
        let mut registry = Registry::new();
        registry
            .register_job(KIND, Noop, JobOptions::default())
            .unwrap();
        assert!(
            registry
                .register_job(KIND, Noop, JobOptions::default())
                .is_err()
        );
        assert!(
            registry
                .register_job(OUTBOX_DISPATCH, Noop, JobOptions::default())
                .is_err()
        );
        let unknown = JobKind::from_static("demo.unknown");
        let event = EventType::from_static("demo.created");
        assert!(
            registry
                .subscribe(event.clone(), unknown, Retry::Never)
                .is_err()
        );
        registry
            .subscribe(event.clone(), KIND, Retry::UpTo(3))
            .unwrap();
        assert!(registry.subscribe(event, KIND, Retry::Never).is_err());
    }

    #[test]
    fn claimable_kinds_include_the_built_ins() {
        let mut registry = Registry::new();
        registry
            .register_job(KIND, Noop, JobOptions::default())
            .unwrap();
        assert_eq!(
            registry.claimable_kinds(),
            [
                "demo.echo",
                "jobs.external.reconcile",
                "jobs.outbox.dispatch",
                "jobs.schedule.advance"
            ]
        );
    }
}
