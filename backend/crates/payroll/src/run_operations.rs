//! The long actions of a payroll run as queued operations (T-0244 S4): calculate, send for approval
//! (review) and lock, started with the client's `Idempotency-Key` and run by a job in the worker.
//!
//! - [`start`] (api): the action's own right first (403 at once, nothing queued), 404 for an unknown run,
//!   then the operation and its job in one transaction ([`jobs::operations::start`]). The same key
//!   again is the same operation; another run, other parameters or another person with that key:
//!   `idempotency_key` IDEMPOTENCY_KEY_REUSED.
//! - [`RunActionHandler`] (worker): runs the SAME function as the synchronous endpoint
//!   ([`runs::calculate_run`], [`runs::review_with`], [`runs::lock`]) as the member who asked, so his
//!   rights are checked again when it runs (a removed right or a suspended member: FAILED FORBIDDEN),
//!   and every audit row names him. PAYROLL_BUSY and server errors are retried by the queue
//!   ([`ATTEMPTS`] in all); any other refusal is the operation's result (FAILED with the error code and
//!   its field details), and the run is as that function left it.
//! - Single result: the run's state machine allows each move once (a calculated run is calculated
//!   again, never twice at once: row lock). When a worker is lost after the action committed and
//!   before the operation was finished, the next attempt finds the move already made after the
//!   operation was asked for and reports it as done ([`already_done`]) instead of running it again.
//! - [`read`] (api): the requester reads his own operations; anyone else needs `payroll.run.read`;
//!   otherwise, and for an operation that is not payroll's, 404.

use std::sync::Arc;

use access::{AccessControl, AccessDenied, Caller, Permission, Principal};
use audit::RequestMeta;
use chrono::{DateTime, Utc};
use jobs::operations::{self, NewOperation};
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind, Retry};
use kernel::{AppError, ErrorCode, UserId};
use serde_json::json;
use uuid::Uuid;

use crate::runs::{self, RunStatus};

use crate::{Payroll, RUN_LOCK, RUN_MANAGE, RUN_READ, invalid};
pub use jobs::operations::{Operation, OperationStatus};
pub use jobs::{IDEMPOTENCY_KEY_FIELD, IDEMPOTENCY_KEY_REUSED};

/// Calculate a run (right `payroll.run.manage`).
pub const CALCULATE_JOB: JobKind = JobKind::from_static("payroll.run.calculate");
/// Send a run for approval (right `payroll.run.manage`).
pub const REVIEW_JOB: JobKind = JobKind::from_static("payroll.run.review");
/// Lock an approved run (right `payroll.run.lock`).
pub const LOCK_JOB: JobKind = JobKind::from_static("payroll.run.lock");
/// Attempts of one operation's job: PAYROLL_BUSY, a server error or a lost worker take one each.
pub const ATTEMPTS: u8 = 5;
/// The longest `accept_repeats` mark kept with an operation.
const MAX_MARK_CHARS: usize = 200;

/// One long action of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunAction {
    Calculate,
    Review,
    Lock,
}

impl RunAction {
    pub const ALL: [RunAction; 3] = [RunAction::Calculate, RunAction::Review, RunAction::Lock];

    pub const fn kind(self) -> JobKind {
        match self {
            RunAction::Calculate => CALCULATE_JOB,
            RunAction::Review => REVIEW_JOB,
            RunAction::Lock => LOCK_JOB,
        }
    }

    /// The right the synchronous endpoint checks first.
    pub const fn right(self) -> Permission {
        match self {
            RunAction::Calculate | RunAction::Review => RUN_MANAGE,
            RunAction::Lock => RUN_LOCK,
        }
    }

    pub fn of_kind(kind: &str) -> Option<Self> {
        RunAction::ALL
            .into_iter()
            .find(|action| action.kind().as_str() == kind)
    }
}

/// Queues `action` on `run_id` (see the module docs). `accept_repeats` is the review's mark
/// (`reviewPayrollRun`), ignored by the other actions.
pub async fn start(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: RunAction,
    run_id: Uuid,
    idempotency_key: Uuid,
    accept_repeats: Option<&str>,
) -> Result<Operation, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, action.right()).await?;
    let request = match (action, accept_repeats) {
        (RunAction::Review, Some(mark)) => {
            if mark.chars().count() > MAX_MARK_CHARS {
                return Err(invalid("accept_repeats", "OUT_OF_RANGE"));
            }
            json!({ "accept_repeats": mark })
        }
        _ => json!({}),
    };
    runs::load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let operation = operations::start(
        &mut tx,
        &NewOperation {
            kind: action.kind(),
            idempotency_key,
            subject_id: run_id,
            request,
            request_id: meta.request_id,
            requested_by_membership_id: caller.principal.membership_id,
            retry: Retry::UpTo(ATTEMPTS),
        },
    )
    .await?;
    tx.commit().await?;
    tracing::info!(operation_id = %operation.id, kind = %operation.kind, run_id = %run_id, "payroll run action queued");
    Ok(operation)
}

/// One operation for the status endpoint (see the module docs).
pub async fn read(
    module: &Payroll,
    caller: &Caller<'_>,
    operation_id: Uuid,
) -> Result<Operation, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let operation = operations::find(&mut tx, operation_id)
        .await?
        .filter(|operation| RunAction::of_kind(&operation.kind).is_some())
        .ok_or_else(AppError::not_found)?;
    if operation.requested_by_membership_id != caller.principal.membership_id {
        caller
            .require(&mut tx, RUN_READ)
            .await
            .map_err(|error| match error.code {
                ErrorCode::Forbidden => AppError::not_found(),
                _ => error,
            })?;
    }
    tx.commit().await?;
    Ok(operation)
}

/// The job of [`CALCULATE_JOB`], [`REVIEW_JOB`] and [`LOCK_JOB`] (registered in `bins/worker` with
/// `access::RoleAccess`).
#[derive(Clone)]
pub struct RunActionHandler {
    pub module: Payroll,
    pub access: Arc<dyn AccessControl>,
}

impl JobHandler for RunActionHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(self.run_action(job))
    }
}

impl RunActionHandler {
    async fn run_action(&self, job: &JobContext) -> Result<(), JobFailure> {
        let Some(operation) = operations::begin_attempt(job).await? else {
            return Ok(());
        };
        let Some(action) = RunAction::of_kind(job.kind.as_str()) else {
            return Err(JobFailure::permanent("not a payroll run action"));
        };
        let run_id = operation.subject_id;
        if job.attempt > 1
            && let Some(status) = already_done(job, action, run_id, operation.created_at).await?
        {
            tracing::info!(operation_id = %operation.id, "payroll run action was already done");
            return operations::succeed(job, operation.id, status.db_value()).await;
        }
        let Some(principal) = requester(job, operation.requested_by_membership_id).await? else {
            return operations::fail(job, operation.id, &AppError::from(AccessDenied)).await;
        };
        let caller = Caller {
            principal,
            access: self.access.as_ref(),
        };
        let meta = RequestMeta {
            request_id: operation.request_id,
            ip: None,
        };
        let accept_repeats = operation
            .request
            .get("accept_repeats")
            .and_then(serde_json::Value::as_str);
        let done = match action {
            RunAction::Calculate => {
                Box::pin(runs::calculate_run(&self.module, &caller, &meta, run_id)).await
            }
            RunAction::Review => {
                Box::pin(runs::review_with(
                    &self.module,
                    &caller,
                    &meta,
                    run_id,
                    accept_repeats,
                ))
                .await
            }
            RunAction::Lock => Box::pin(runs::lock(&self.module, &caller, &meta, run_id)).await,
        };
        match done {
            Ok(run) => operations::succeed(job, operation.id, run.status.db_value()).await,
            Err(error) if worth_another_attempt(&error) && job.attempt < job.max_attempts => {
                operations::requeue(job, operation.id).await?;
                Err(JobFailure::retry(
                    "payroll run action: busy or server error",
                ))
            }
            Err(error) => {
                tracing::info!(operation_id = %operation.id, code = ?error.code, "payroll run action refused");
                operations::fail(job, operation.id, &error).await
            }
        }
    }
}

/// PAYROLL_BUSY (the pay data kept changing, T-0223) or a server error: the queue tries again.
fn worth_another_attempt(error: &AppError) -> bool {
    error.is_server_error()
        || error
            .details
            .iter()
            .any(|detail| detail.code == loans::PAYROLL_BUSY)
}

/// The member who asked, as he is now. None = he is no longer a member of the company.
/// A suspended member keeps his row: the permission check then finds no grant (403).
async fn requester(job: &JobContext, membership_id: Uuid) -> Result<Option<Principal>, JobFailure> {
    let mut tx = job.begin().await?;
    let user: Option<Uuid> =
        sqlx::query_scalar("SELECT user_id FROM user_memberships WHERE tenant_id = $1 AND id = $2")
            .bind(job.tenant.tenant_id.as_uuid())
            .bind(membership_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|error| JobFailure::from(db::DbError::from(error)))?;
    tx.commit().await?;
    Ok(user.map(|user_id| Principal {
        tenant: job.tenant,
        user_id: UserId::from_uuid(user_id),
        membership_id,
    }))
}

/// The run's status when the action's move was already made after the operation was asked for
/// (a lost worker after the commit), else None.
async fn already_done(
    job: &JobContext,
    action: RunAction,
    run_id: Uuid,
    asked_at: DateTime<Utc>,
) -> Result<Option<RunStatus>, JobFailure> {
    let mut tx = job.begin().await?;
    let row: Option<(String, bool, bool, bool)> = sqlx::query_as(
        "SELECT status, COALESCE(calculated_at >= $3, false), COALESCE(reviewed_at >= $3, false), \
                COALESCE(locked_at >= $3, false) \
         FROM payroll_runs WHERE tenant_id = $1 AND id = $2",
    )
    .bind(job.tenant.tenant_id.as_uuid())
    .bind(run_id)
    .bind(asked_at)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| JobFailure::from(db::DbError::from(error)))?;
    tx.commit().await?;
    let Some((status, calculated, reviewed, locked)) = row else {
        return Ok(None);
    };
    let Some(status) = RunStatus::from_db(&status) else {
        return Ok(None);
    };
    let done = match action {
        RunAction::Calculate => calculated && status != RunStatus::Draft,
        RunAction::Review => {
            reviewed
                && matches!(
                    status,
                    RunStatus::Reviewed | RunStatus::Approved | RunStatus::Locked
                )
        }
        RunAction::Lock => locked && status == RunStatus::Locked,
    };
    Ok(done.then_some(status))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_has_its_kind_and_right() {
        for action in RunAction::ALL {
            assert_eq!(RunAction::of_kind(action.kind().as_str()), Some(action));
        }
        assert_eq!(RunAction::of_kind("payroll.run.decided"), None);
        assert_eq!(RunAction::Calculate.right(), RUN_MANAGE);
        assert_eq!(RunAction::Review.right(), RUN_MANAGE);
        assert_eq!(RunAction::Lock.right(), RUN_LOCK);
    }

    #[test]
    fn busy_and_server_errors_are_tried_again() {
        let busy = crate::conflict("busy", "run", loans::PAYROLL_BUSY);
        assert!(worth_another_attempt(&busy));
        assert!(worth_another_attempt(&AppError::internal()));
        let refused = crate::conflict("no", "status", "NOT_CALCULATED");
        assert!(!worth_another_attempt(&refused));
        assert!(!worth_another_attempt(&AppError::from(AccessDenied)));
    }
}
