//! The worker runtime: claim due jobs (`jobs_claim`, FOR UPDATE SKIP LOCKED), run each under its
//! tenant's context, finish it (`jobs_finish`), keep long runs alive (`jobs_heartbeat`), release
//! claims of dead workers (`jobs_recover_stale`), run system tasks, and stop gracefully.
//!
//! Finishing happens in ONE transaction of the job's tenant: the external-write ledger result, the
//! next occurrence of a schedule and `jobs_finish` commit together, so a crash can never finish a
//! job without its follow-ups (or the other way round). A job that cannot be finished (database
//! down, worker killed) keeps its claim until the lease expires; recovery then re-queues it
//! (attempts left) or dead-letters it (an external write → OUTCOME_UNKNOWN + read-back).

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use db::{Database, DbError, TenantTx};
use kernel::{TenantContext, TenantId};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::enqueue::insert_job;
use crate::external::ExternalStatus;
use crate::outbox::OUTBOX_DISPATCH;
use crate::reconcile::{RECONCILE, RECONCILE_MAX_ATTEMPTS, dispatch, reconcile};
use crate::registry::{Backoff, ExternalEntry, Registry};
use crate::schedule::{SCHEDULE_ADVANCE, advance_schedule, advance_target};
use crate::{
    IdempotencyKey, JobContext, JobFailure, JobKind, JobsError, SystemContext, WriteOutcome,
};

/// Worker settings. Defaults suit the pilot volume (ADR-0010: far below 50 jobs/s).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerConfig {
    /// Label stored on claims (`^[A-Za-z0-9._:-]{1,128}$`); never proof of ownership.
    pub worker_id: String,
    /// Wait between claims when the queue is empty.
    pub poll_interval: Duration,
    /// Claims per `jobs_claim` call (1..=100).
    pub batch_size: u8,
    /// Jobs running at the same time in this process (≥ 1).
    pub concurrency: usize,
    /// A claim whose lease is older than this is recovered (60 s ..= 1 day).
    pub lease_stale_after: Duration,
    /// Lease refresh of a running job (less than half of `lease_stale_after`).
    pub heartbeat_every: Duration,
    /// How often this worker looks for stale claims.
    pub recover_every: Duration,
    /// After the shutdown signal: how long running jobs may take to finish before they are
    /// cancelled (their claims are then recovered by the next worker).
    pub shutdown_grace: Duration,
}

impl WorkerConfig {
    pub fn new(worker_id: impl Into<String>) -> Self {
        WorkerConfig {
            worker_id: worker_id.into(),
            poll_interval: Duration::from_secs(1),
            batch_size: 10,
            concurrency: 4,
            lease_stale_after: Duration::from_secs(10 * 60),
            heartbeat_every: Duration::from_secs(60),
            recover_every: Duration::from_secs(60),
            shutdown_grace: Duration::from_secs(30),
        }
    }

    fn validate(&self) -> Result<(), JobsError> {
        let id_ok = !self.worker_id.is_empty()
            && self.worker_id.len() <= 128
            && self
                .worker_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte));
        let stale = self.lease_stale_after.as_secs();
        let checks = [
            (id_ok, "worker id must match ^[A-Za-z0-9._:-]{1,128}$"),
            (
                (1..=100).contains(&self.batch_size),
                "batch size must be 1..=100",
            ),
            (self.concurrency >= 1, "concurrency must be at least 1"),
            (
                (60..=86_400).contains(&stale),
                "lease_stale_after must be 60 s ..= 1 day",
            ),
            (
                !self.heartbeat_every.is_zero()
                    && self.heartbeat_every * 2 < self.lease_stale_after,
                "heartbeat_every must be below half of lease_stale_after",
            ),
            (
                !self.poll_interval.is_zero(),
                "poll_interval must not be zero",
            ),
            (
                !self.recover_every.is_zero(),
                "recover_every must not be zero",
            ),
        ];
        match checks.into_iter().find(|(ok, _)| !ok) {
            Some((_, reason)) => Err(JobsError::InvalidRegistration(reason)),
            None => Ok(()),
        }
    }
}

/// One claim returned by `jobs_claim`.
#[derive(Debug, Clone, sqlx::FromRow)]
struct Claim {
    job_id: Uuid,
    tenant_id: Uuid,
    kind: String,
    lease_token: Uuid,
}

/// A claim released by `jobs_recover_stale`.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct RecoveredClaim {
    pub job_id: Uuid,
    pub tenant_id: Uuid,
    pub kind: String,
    /// `queued` (attempts left) or `dead`.
    pub status: String,
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decision {
    Done,
    Dead(&'static str),
    Retry(&'static str, Duration),
    /// Leave the claim running; the lease expires and recovery takes over.
    Abandon(&'static str),
}

/// Extra writes that commit together with `jobs_finish`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Followup {
    None,
    External {
        status: ExternalStatus,
        error: Option<&'static str>,
        queue_reconcile: bool,
    },
}

struct Shared {
    database: Database,
    registry: Registry,
    config: WorkerConfig,
}

/// The job runner of the `worker` binary.
pub struct Worker {
    shared: Arc<Shared>,
}

impl Worker {
    pub fn new(
        database: Database,
        registry: Registry,
        config: WorkerConfig,
    ) -> Result<Self, JobsError> {
        config.validate()?;
        Ok(Worker {
            shared: Arc::new(Shared {
                database,
                registry,
                config,
            }),
        })
    }

    /// Runs until `shutdown` completes, then stops claiming, lets running jobs finish within
    /// `shutdown_grace` and cancels the rest.
    pub async fn run(self, shutdown: impl Future<Output = ()> + Send) {
        let shared = self.shared;
        let config = &shared.config;
        let (stop, stopped) = watch::channel(false);
        let mut system = JoinSet::new();
        for index in 0..shared.registry.system.len() {
            system.spawn(system_loop(Arc::clone(&shared), index, stopped.clone()));
        }

        let mut in_flight: JoinSet<()> = JoinSet::new();
        let mut shutdown = pin!(shutdown);
        let mut last_recovery: Option<Instant> = None;
        loop {
            while let Some(joined) = in_flight.try_join_next() {
                log_panic(joined);
            }
            if last_recovery.is_none_or(|at| at.elapsed() >= config.recover_every) {
                if let Err(error) = recover(&shared).await {
                    tracing::warn!(error = %error, "stale-claim recovery failed");
                }
                last_recovery = Some(Instant::now());
            }

            let free = config.concurrency.saturating_sub(in_flight.len());
            let mut claimed = 0;
            if free > 0 {
                let limit = free.min(usize::from(config.batch_size));
                match claim(&shared, limit).await {
                    Ok(claims) => {
                        claimed = claims.len();
                        for claim in claims {
                            let shared = Arc::clone(&shared);
                            in_flight.spawn(async move { process(&shared, claim).await });
                        }
                    }
                    Err(error) => tracing::warn!(error = %error, "claiming jobs failed"),
                }
            }

            let more_now = claimed > 0 && in_flight.len() < config.concurrency;
            let wait = if more_now {
                Duration::ZERO
            } else {
                config.poll_interval
            };
            tokio::select! {
                () = &mut shutdown => break,
                () = tokio::time::sleep(wait) => {}
                Some(joined) = in_flight.join_next(), if !in_flight.is_empty() => log_panic(joined),
            }
        }

        tracing::info!(running = in_flight.len(), "worker stopping: no new claims");
        let _ = stop.send(true);
        let drain = async {
            while let Some(joined) = in_flight.join_next().await {
                log_panic(joined);
            }
            while let Some(joined) = system.join_next().await {
                log_panic(joined);
            }
        };
        if tokio::time::timeout(config.shutdown_grace, drain)
            .await
            .is_err()
        {
            tracing::warn!(
                cancelled = in_flight.len(),
                "shutdown grace over: running jobs cancelled, their claims will be recovered"
            );
            in_flight.abort_all();
            system.abort_all();
        }
    }

    /// Claims one batch and runs it to the end, one job after the other. For tests and tools.
    pub async fn run_once(&self) -> Result<usize, JobsError> {
        let claims = claim(&self.shared, usize::from(self.shared.config.batch_size)).await?;
        let count = claims.len();
        for claim in claims {
            process(&self.shared, claim).await;
        }
        Ok(count)
    }

    /// One recovery pass (`jobs_recover_stale`). For tests and tools.
    pub async fn recover_stale(&self) -> Result<Vec<RecoveredClaim>, JobsError> {
        recover(&self.shared).await
    }
}

/// A handler that panics loses only its own task: its claim stays `running` and is recovered after
/// the lease. The panic message is not logged (it could quote data).
fn log_panic(joined: Result<(), tokio::task::JoinError>) {
    if let Err(error) = joined
        && error.is_panic()
    {
        tracing::error!("a job task panicked; its claim will be recovered after the lease");
    }
}

async fn claim(shared: &Shared, limit: usize) -> Result<Vec<Claim>, JobsError> {
    let kinds = shared.registry.claimable_kinds();
    let limit = i32::try_from(limit.clamp(1, 100)).unwrap_or(1);
    let mut tx = shared.database.begin_without_tenant().await?;
    let claims = sqlx::query_as::<_, Claim>(
        "SELECT job_id, tenant_id, kind, lease_token FROM jobs_claim($1, $2, $3)",
    )
    .bind(&shared.config.worker_id)
    .bind(&kinds)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(claims)
}

async fn recover(shared: &Shared) -> Result<Vec<RecoveredClaim>, JobsError> {
    let stale_after = i32::try_from(shared.config.lease_stale_after.as_secs()).unwrap_or(86_400);
    let mut tx = shared.database.begin_without_tenant().await?;
    let recovered = sqlx::query_as::<_, RecoveredClaim>(
        "SELECT job_id, tenant_id, kind, status FROM jobs_recover_stale($1, 100)",
    )
    .bind(stale_after)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    for claim in &recovered {
        tracing::warn!(
            job_id = %claim.job_id,
            tenant_id = %claim.tenant_id,
            kind = %claim.kind,
            status = %claim.status,
            "stale claim recovered"
        );
    }
    Ok(recovered)
}

/// Run one claim to the end (or abandon it to recovery). Never panics, never returns an error:
/// every failure is logged with ids and codes only.
async fn process(shared: &Shared, claim: Claim) {
    let tenant = TenantContext {
        tenant_id: TenantId::from_uuid(claim.tenant_id),
    };
    // Dropped on every exit, including a panicking handler (unwind) and a cancelled task: the lease
    // is then no longer renewed, so stale-claim recovery takes the claim over.
    let heartbeat = AbortOnDrop(tokio::spawn(heartbeat_loop(
        shared.database.clone(),
        claim.job_id,
        claim.lease_token,
        shared.config.heartbeat_every,
    )));
    let (decision, followup, advance) = execute(shared, &claim, tenant).await;
    drop(heartbeat);

    if let Decision::Abandon(reason) = decision {
        tracing::warn!(job_id = %claim.job_id, kind = %claim.kind, reason, "job left to lease recovery");
        return;
    }
    match finish(shared, &claim, tenant, decision, followup, advance).await {
        Ok(status) => tracing::info!(
            job_id = %claim.job_id,
            tenant_id = %claim.tenant_id,
            kind = %claim.kind,
            status = %status,
            "job finished"
        ),
        Err(error) => tracing::warn!(
            job_id = %claim.job_id,
            kind = %claim.kind,
            error = %error,
            "finishing the job failed; the lease will expire and recovery takes over"
        ),
    }
}

/// What the job row says when the run starts.
struct Loaded {
    context: JobContext,
    /// `Some(enabled)` when the job is the queued occurrence of a schedule.
    schedule_enabled: Option<bool>,
}

async fn load(
    shared: &Shared,
    claim: &Claim,
    tenant: TenantContext,
) -> Result<Option<Loaded>, JobsError> {
    let mut tx = shared.database.begin_tenant(&tenant).await?;
    let row: Option<(Value, i32, i32, Option<bool>)> = sqlx::query_as(
        "SELECT j.payload, j.attempts, j.max_attempts, \
                (SELECT s.enabled FROM job_schedules AS s \
                 WHERE s.tenant_id = j.tenant_id AND s.next_job_id = j.id) \
         FROM jobs AS j WHERE j.tenant_id = $1 AND j.id = $2",
    )
    .bind(claim.tenant_id)
    .bind(claim.job_id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    let Some((payload, attempts, max_attempts, schedule_enabled)) = row else {
        return Ok(None);
    };
    let kind = JobKind::parse(&claim.kind)?;
    let attempt = u32::try_from(attempts).unwrap_or(0).saturating_add(1);
    let max_attempts = u32::try_from(max_attempts).unwrap_or(1);
    Ok(Some(Loaded {
        context: JobContext::new(
            claim.job_id,
            tenant,
            kind,
            payload,
            attempt,
            max_attempts,
            shared.database.clone(),
        ),
        schedule_enabled,
    }))
}

/// Stops the heartbeat task when dropped (normal end, panic unwind or cancellation).
struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Runs the claim; returns the decision, the follow-up writes, and the finished occurrence whose
/// schedule must advance (this job itself, or the target of a `jobs.schedule.advance` job).
async fn execute(
    shared: &Shared,
    claim: &Claim,
    tenant: TenantContext,
) -> (Decision, Followup, Option<Uuid>) {
    let loaded = match load(shared, claim, tenant).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => return (Decision::Dead("job row not visible"), Followup::None, None),
        Err(JobsError::InvalidName(_)) => {
            return (Decision::Dead("invalid job kind"), Followup::None, None);
        }
        Err(_) => {
            return (
                Decision::Abandon("loading the job failed"),
                Followup::None,
                None,
            );
        }
    };
    let job = &loaded.context;
    let scheduled = (loaded.schedule_enabled == Some(true)).then_some(claim.job_id);
    if loaded.schedule_enabled == Some(false) {
        tracing::info!(job_id = %job.job_id, kind = %job.kind, "skipped: its schedule is disabled");
        return (Decision::Done, Followup::None, None);
    }

    let registry = &shared.registry;
    if let Some(entry) = registry.external.get(&job.kind) {
        let (decision, followup) = run_external(entry, job).await;
        return (decision, followup, scheduled);
    }
    if job.kind == SCHEDULE_ADVANCE {
        let (decision, target) = match advance_target(job).await {
            Ok(target) => (Decision::Done, Some(target)),
            Err(failure) => (decision_for(failure, job, Backoff::default()), None),
        };
        return (decision, Followup::None, target);
    }
    let (result, backoff) = if job.kind == OUTBOX_DISPATCH {
        (dispatch(registry, job).await, Backoff::default())
    } else if job.kind == RECONCILE {
        (reconcile(registry, job).await, Backoff::default())
    } else if let Some(entry) = registry.internal.get(&job.kind) {
        let run = tokio::time::timeout(entry.options.timeout, entry.handler.run(job)).await;
        (
            run.unwrap_or(Err(JobFailure::retry("timed out"))),
            entry.options.backoff,
        )
    } else {
        (
            Err(JobFailure::permanent("no handler for this job kind")),
            Backoff::default(),
        )
    };
    let decision = match result {
        Ok(()) => Decision::Done,
        Err(failure) => decision_for(failure, job, backoff),
    };
    (decision, Followup::None, scheduled)
}

fn decision_for(failure: JobFailure, job: &JobContext, backoff: Backoff) -> Decision {
    match failure {
        JobFailure::Permanent(reason) => Decision::Dead(reason),
        JobFailure::Retry(reason) if job.attempt >= job.max_attempts => Decision::Dead(reason),
        JobFailure::Retry(reason) => {
            Decision::Retry(reason, backoff.delay(job.attempt, job.job_id))
        }
    }
}

/// An external write: mark the ledger `running` (committed BEFORE the call), call once, map the
/// outcome. Never returns `Retry`.
async fn run_external(entry: &ExternalEntry, job: &JobContext) -> (Decision, Followup) {
    let key = match start_external(job).await {
        Ok(Ok(key)) => key,
        Ok(Err(reason)) => return (Decision::Dead(reason), Followup::None),
        Err(_) => {
            return (
                Decision::Abandon("starting the external write failed"),
                Followup::None,
            );
        }
    };
    let outcome = tokio::time::timeout(entry.timeout, entry.handler.write(job, key))
        .await
        .unwrap_or(WriteOutcome::Unknown("external write timed out"));
    match outcome {
        WriteOutcome::Applied => (
            Decision::Done,
            Followup::External {
                status: ExternalStatus::Succeeded,
                error: None,
                queue_reconcile: false,
            },
        ),
        WriteOutcome::NotApplied(reason) => (
            Decision::Dead(reason),
            Followup::External {
                status: ExternalStatus::Failed,
                error: Some(reason),
                queue_reconcile: false,
            },
        ),
        WriteOutcome::Unknown(reason) => (
            Decision::Dead("external write outcome unknown; read-back queued"),
            Followup::External {
                status: ExternalStatus::OutcomeUnknown,
                error: Some(reason),
                queue_reconcile: true,
            },
        ),
    }
}

/// `Ok(Ok(key))` = the ledger row moved pending → running and committed.
async fn start_external(job: &JobContext) -> Result<Result<IdempotencyKey, &'static str>, DbError> {
    let tenant = *job.tenant.tenant_id.as_uuid();
    let mut tx = job.begin().await?;
    let row: Option<(Uuid, i32, String)> = sqlx::query_as(
        "SELECT action_request_id, attempt, status FROM job_external_actions \
         WHERE tenant_id = $1 AND job_id = $2 FOR UPDATE",
    )
    .bind(tenant)
    .bind(job.job_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((action_request_id, attempt, status)) = row else {
        return Ok(Err("external write without a ledger row"));
    };
    if ExternalStatus::from_db(&status) != Some(ExternalStatus::Pending) {
        return Ok(Err("external write already started once"));
    }
    let Ok(attempt) = u32::try_from(attempt) else {
        return Ok(Err("invalid attempt number"));
    };
    sqlx::query(
        "UPDATE job_external_actions SET status = 'running' WHERE tenant_id = $1 AND job_id = $2",
    )
    .bind(tenant)
    .bind(job.job_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Ok(IdempotencyKey {
        action_request_id,
        attempt,
    }))
}

/// Follow-ups + next schedule occurrence + `jobs_finish`, in one transaction of the job's tenant.
async fn finish(
    shared: &Shared,
    claim: &Claim,
    tenant: TenantContext,
    decision: Decision,
    followup: Followup,
    advance: Option<Uuid>,
) -> Result<String, JobsError> {
    let (outcome, error, retry_at) = match decision {
        Decision::Done => ("done", None, None),
        Decision::Dead(reason) => ("dead", Some(reason), None),
        Decision::Retry(reason, delay) => {
            let delay = chrono::Duration::from_std(delay).unwrap_or(chrono::Duration::hours(1));
            ("retry", Some(reason), Some(Utc::now() + delay))
        }
        Decision::Abandon(_) => return Ok("running".to_owned()),
    };
    let mut tx = shared.database.begin_tenant(&tenant).await?;
    apply_followup(&mut tx, claim, followup).await?;
    if let Some(occurrence) = advance
        && retry_at.is_none()
    {
        advance_schedule(&mut tx, claim.tenant_id, occurrence, Utc::now()).await?;
    }
    let status: String = sqlx::query_scalar("SELECT jobs_finish($1, $2, $3, $4, $5)")
        .bind(claim.job_id)
        .bind(claim.lease_token)
        .bind(outcome)
        .bind(error)
        .bind(retry_at)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(status)
}

async fn apply_followup(
    tx: &mut TenantTx,
    claim: &Claim,
    followup: Followup,
) -> Result<(), JobsError> {
    let Followup::External {
        status,
        error,
        queue_reconcile,
    } = followup
    else {
        return Ok(());
    };
    sqlx::query(
        "UPDATE job_external_actions SET status = $3, last_error = $4 \
         WHERE tenant_id = $1 AND job_id = $2",
    )
    .bind(claim.tenant_id)
    .bind(claim.job_id)
    .bind(status.as_db())
    .bind(error)
    .execute(&mut **tx)
    .await?;
    if queue_reconcile {
        insert_job(
            tx,
            claim.tenant_id,
            &RECONCILE,
            &json!({ "job_id": claim.job_id }),
            None,
            RECONCILE_MAX_ATTEMPTS,
        )
        .await?;
    }
    Ok(())
}

async fn heartbeat_loop(database: Database, job_id: Uuid, lease_token: Uuid, every: Duration) {
    loop {
        tokio::time::sleep(every).await;
        let beat = async {
            let mut tx = database.begin_without_tenant().await?;
            let alive: bool = sqlx::query_scalar("SELECT jobs_heartbeat($1, $2)")
                .bind(job_id)
                .bind(lease_token)
                .fetch_one(&mut *tx)
                .await?;
            tx.commit().await?;
            Ok::<bool, JobsError>(alive)
        };
        match beat.await {
            Ok(true) => {}
            Ok(false) => {
                tracing::warn!(job_id = %job_id, "lease lost: the claim was recovered or finished");
                return;
            }
            Err(error) => tracing::warn!(job_id = %job_id, error = %error, "heartbeat failed"),
        }
    }
}

async fn system_loop(shared: Arc<Shared>, index: usize, mut stopped: watch::Receiver<bool>) {
    let Some(entry) = shared.registry.system.get(index) else {
        return;
    };
    let context = SystemContext::new(shared.database.clone());
    loop {
        if *stopped.borrow() {
            return;
        }
        if let Err(failure) = entry.task.run(&context).await {
            tracing::warn!(task = %entry.name, reason = failure.reason(), "system task failed");
        }
        tokio::select! {
            _ = stopped.changed() => return,
            () = tokio::time::sleep(entry.every) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid_and_bad_values_are_refused() {
        assert!(WorkerConfig::new("worker-1").validate().is_ok());
        let bad = [
            WorkerConfig::new(""),
            WorkerConfig::new("has space"),
            WorkerConfig::new("x".repeat(129)),
            WorkerConfig {
                batch_size: 0,
                ..WorkerConfig::new("w")
            },
            WorkerConfig {
                batch_size: 101,
                ..WorkerConfig::new("w")
            },
            WorkerConfig {
                concurrency: 0,
                ..WorkerConfig::new("w")
            },
            WorkerConfig {
                lease_stale_after: Duration::from_secs(59),
                heartbeat_every: Duration::from_secs(10),
                ..WorkerConfig::new("w")
            },
            WorkerConfig {
                heartbeat_every: Duration::from_secs(300),
                ..WorkerConfig::new("w")
            },
        ];
        for config in bad {
            assert!(config.validate().is_err(), "{config:?}");
        }
    }
}
