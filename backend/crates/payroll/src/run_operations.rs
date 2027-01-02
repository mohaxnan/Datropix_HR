//! The long actions of a payroll run as queued operations (T-0244 S4): calculate, send for approval
//! (review), lock and reopen, started with the client's `Idempotency-Key` and run by a job in the worker.
//! The payslip files of a run are queued the same way, in [`crate::payslip_files`].
//!
//! - [`start`] (api): the action's own right first (403 at once, nothing queued), 404 for an unknown run,
//!   then the operation and its job in one transaction ([`jobs::operations::start`]). The same key
//!   again is the same operation; another run, other parameters or another person with that key:
//!   `idempotency_key` IDEMPOTENCY_KEY_REUSED.
//! - [`start_reopen`] (api): `payroll.run.reopen` and the reason (400 LENGTH) first; the written reason goes to the
//!   audit entry [`reopen::REOPEN_REQUESTED`] (once, when the operation is created), never into the queue: the
//!   operation keeps `expected_reopen_count` and `acknowledge_bank_file` only. The same key with another reason is the
//!   same operation (the reason is not compared: it is not stored there).
//! - [`RunActionHandler`] (worker): runs the SAME function as the synchronous endpoint
//!   ([`runs::calculate_run`], [`runs::review_with`], [`runs::lock`], [`reopen::reopen`]) as the member who asked, so his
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
//!
//! The reopening keeps every guard of the synchronous form: the right (403 before it is queued, checked again when it
//! runs), STALE_VERSION, RUN_NOT_LOCKED, the payments, corrections, later sent runs and settled deductions (court holds
//! included), the bank file acknowledgement: they are the function's own.

use std::sync::Arc;

use access::{AccessControl, AccessDenied, Caller, Permission, Principal};
use audit::{Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use jobs::operations::{self, NewOperation, Started};
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind, Retry};
use kernel::{AppError, ErrorCode, UserId};
use serde_json::json;
use uuid::Uuid;

use crate::group_rights::{GroupRight, on_run};
use crate::reopen::{self, PayrollRunReopenInput, ReopenTerms};
use crate::runs::{self, Accepts, RunStatus};
use crate::unconfirmed::MAX_MARK_CHARS;

use crate::{Payroll, RUN_REOPEN, invalid};
pub use jobs::operations::{Operation, OperationStatus};
pub use jobs::{IDEMPOTENCY_KEY_FIELD, IDEMPOTENCY_KEY_REUSED};

/// Calculate a run (right `payroll.run.manage`).
pub const CALCULATE_JOB: JobKind = JobKind::from_static("payroll.run.calculate");
/// Send a run for approval (right `payroll.run.manage`).
pub const REVIEW_JOB: JobKind = JobKind::from_static("payroll.run.review");
/// Lock an approved run (right `payroll.run.lock`).
pub const LOCK_JOB: JobKind = JobKind::from_static("payroll.run.lock");
/// Reopen a locked run (right `payroll.run.reopen`).
pub const REOPEN_JOB: JobKind = JobKind::from_static("payroll.run.reopen");
/// Attempts of one operation's job: PAYROLL_BUSY, a server error or a lost worker take one each.
pub const ATTEMPTS: u8 = 5;

/// The marks an operation keeps of what its caller saw.
const REPEATS: &str = "accept_repeats";
const UNCONFIRMED: &str = "accept_unconfirmed";

/// One long action of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunAction {
    Calculate,
    Review,
    Lock,
    Reopen,
}

impl RunAction {
    pub const ALL: [RunAction; 4] = [
        RunAction::Calculate,
        RunAction::Review,
        RunAction::Lock,
        RunAction::Reopen,
    ];

    pub const fn kind(self) -> JobKind {
        match self {
            RunAction::Calculate => CALCULATE_JOB,
            RunAction::Review => REVIEW_JOB,
            RunAction::Lock => LOCK_JOB,
            RunAction::Reopen => REOPEN_JOB,
        }
    }

    /// The right in the pay group of the run that is enough beside the company's permission; reopening has none.
    const fn group_right(self) -> Option<GroupRight> {
        match self {
            RunAction::Calculate | RunAction::Review => Some(GroupRight::Prepare),
            RunAction::Lock => Some(GroupRight::Lock),
            RunAction::Reopen => None,
        }
    }

    /// The right the synchronous endpoint checks first.
    pub const fn right(self) -> Permission {
        match self.group_right() {
            Some(right) => right.permission(),
            None => RUN_REOPEN,
        }
    }

    pub fn of_kind(kind: &str) -> Option<Self> {
        RunAction::ALL
            .into_iter()
            .find(|action| action.kind().as_str() == kind)
    }
}

/// Queues `action` on `run_id` (see the module docs). `accepts`: the marks of the review (`reviewPayrollRun`); a calculation takes the one
/// of the people whose attendance is not confirmed, and the other actions none. A reopening has a reason: [`start_reopen`].
pub async fn start(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: RunAction,
    run_id: Uuid,
    idempotency_key: Uuid,
    accepts: Accepts<'_>,
) -> Result<Operation, AppError> {
    if action == RunAction::Reopen {
        return Err(invalid("reason", "REQUIRED"));
    }
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    match action.group_right() {
        Some(right) => on_run(&mut tx, caller, right, run_id).await?,
        None => caller.require(&mut tx, action.right()).await?,
    }
    let repeats = accepts.repeats.filter(|_| action == RunAction::Review);
    let sent = [RunAction::Calculate, RunAction::Review].contains(&action);
    let unconfirmed = accepts.unconfirmed.filter(|_| sent);
    let mut request = json!({});
    for (field, mark) in [(REPEATS, repeats), (UNCONFIRMED, unconfirmed)] {
        let Some(mark) = mark else {
            continue;
        };
        if mark.chars().count() > MAX_MARK_CHARS {
            return Err(invalid(field, "OUT_OF_RANGE"));
        }
        request[field] = json!(mark);
    }
    runs::load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let started = queue(
        &mut tx,
        caller,
        meta,
        action.kind(),
        run_id,
        idempotency_key,
        request,
    )
    .await?;
    tx.commit().await?;
    queued(&started.operation, run_id);
    Ok(started.operation)
}

/// Queues the reopening of `run_id` (see the module docs): 403 without `payroll.run.reopen`, 400 `reason` LENGTH,
/// 404 unknown run; every other refusal is the operation's result.
pub async fn start_reopen(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    idempotency_key: Uuid,
    input: &PayrollRunReopenInput,
) -> Result<Operation, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_REOPEN).await?;
    let reason = reopen::checked_reason(&input.reason)?;
    runs::load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let terms = input.terms();
    let request = json!({
        "expected_reopen_count": terms.expected_reopen_count,
        "acknowledge_bank_file": terms.acknowledge_bank_file,
    });
    let started = queue(
        &mut tx,
        caller,
        meta,
        REOPEN_JOB,
        run_id,
        idempotency_key,
        request,
    )
    .await?;
    if started.created {
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: reopen::REOPEN_REQUESTED,
                entity_type: "payroll_run",
                entity_id: Some(run_id),
                before: None,
                after: Some(json!({
                    "operation_id": started.operation.id, "written_reason": reason,
                    "expected_reopen_count": terms.expected_reopen_count,
                    "acknowledge_bank_file": terms.acknowledge_bank_file,
                })),
            },
        )
        .await?;
    }
    tx.commit().await?;
    queued(&started.operation, run_id);
    Ok(started.operation)
}

/// The operation and its job in the caller's transaction (the same key again: the same operation).
pub(crate) async fn queue(
    tx: &mut db::TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    kind: JobKind,
    subject_id: Uuid,
    idempotency_key: Uuid,
    request: serde_json::Value,
) -> Result<Started, AppError> {
    Ok(operations::start_new(
        tx,
        &NewOperation {
            kind,
            idempotency_key,
            subject_id,
            request,
            request_id: meta.request_id,
            requested_by_membership_id: caller.principal.membership_id,
            retry: Retry::UpTo(ATTEMPTS),
        },
    )
    .await?)
}

fn queued(operation: &Operation, run_id: Uuid) {
    tracing::info!(operation_id = %operation.id, kind = %operation.kind, run_id = %run_id, "payroll run action queued");
}

/// A payroll operation: a run action or the payslip files of a run.
pub(crate) fn is_payroll_kind(kind: &str) -> bool {
    RunAction::of_kind(kind).is_some() || kind == crate::payslip_files::PAYSLIP_FILES_JOB.as_str()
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
        .filter(|operation| is_payroll_kind(&operation.kind))
        .ok_or_else(AppError::not_found)?;
    if operation.requested_by_membership_id != caller.principal.membership_id {
        on_run(&mut tx, caller, GroupRight::View, operation.subject_id)
            .await
            .map_err(|error| match error.code {
                ErrorCode::Forbidden => AppError::not_found(),
                _ => error,
            })?;
    }
    tx.commit().await?;
    Ok(operation)
}

/// The job of [`CALCULATE_JOB`], [`REVIEW_JOB`], [`LOCK_JOB`] and [`REOPEN_JOB`] (registered in `bins/worker`
/// with `access::RoleAccess`).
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
        let mark = |field| {
            let kept = operation.request.get(field);
            kept.and_then(serde_json::Value::as_str)
        };
        let accepts = Accepts {
            repeats: mark(REPEATS),
            unconfirmed: mark(UNCONFIRMED),
        };
        let done = match action {
            RunAction::Calculate => {
                Box::pin(runs::calculate_run_with(
                    &self.module,
                    &caller,
                    &meta,
                    run_id,
                    accepts.unconfirmed,
                ))
                .await
            }
            RunAction::Review => {
                Box::pin(runs::review_with(
                    &self.module,
                    &caller,
                    &meta,
                    run_id,
                    accepts,
                ))
                .await
            }
            RunAction::Lock => Box::pin(runs::lock(&self.module, &caller, &meta, run_id)).await,
            RunAction::Reopen => match reopen_terms(&operation.request) {
                Some(terms) => {
                    Box::pin(reopen::reopen_queued(
                        &self.module,
                        &caller,
                        &meta,
                        run_id,
                        terms,
                        operation.id,
                    ))
                    .await
                }
                None => return Err(JobFailure::permanent("reopen operation without its terms")),
            },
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

/// The terms a queued reopening was asked with ([`start_reopen`]).
fn reopen_terms(request: &serde_json::Value) -> Option<ReopenTerms> {
    Some(ReopenTerms {
        expected_reopen_count: i32::try_from(request.get("expected_reopen_count")?.as_i64()?)
            .ok()?,
        acknowledge_bank_file: request.get("acknowledge_bank_file")?.as_bool()?,
    })
}

/// PAYROLL_BUSY (the pay data kept changing, T-0223) or a server error: the queue tries again.
pub(crate) fn worth_another_attempt(error: &AppError) -> bool {
    error.is_server_error()
        || error
            .details
            .iter()
            .any(|detail| detail.code == loans::PAYROLL_BUSY)
}

/// The member who asked, as he is now. None = he is no longer a member of the company.
/// A suspended member keeps his row: the permission check then finds no grant (403).
pub(crate) async fn requester(
    job: &JobContext,
    membership_id: Uuid,
) -> Result<Option<Principal>, JobFailure> {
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
    let row: Option<(String, bool, bool, bool, bool)> = sqlx::query_as(
        "SELECT status, COALESCE(calculated_at >= $3, false), COALESCE(reviewed_at >= $3, false), \
                COALESCE(locked_at >= $3, false), COALESCE(reopened_at >= $3, false) \
         FROM payroll_runs WHERE tenant_id = $1 AND id = $2",
    )
    .bind(job.tenant.tenant_id.as_uuid())
    .bind(run_id)
    .bind(asked_at)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| JobFailure::from(db::DbError::from(error)))?;
    tx.commit().await?;
    let Some((status, calculated, reviewed, locked, reopened)) = row else {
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
        // Reopened since it was asked: whatever the run became after that (calculated, sent, locked again).
        RunAction::Reopen => reopened,
    };
    Ok(done.then_some(status))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RUN_LOCK, RUN_MANAGE};

    #[test]
    fn every_action_has_its_kind_and_right() {
        for action in RunAction::ALL {
            assert_eq!(RunAction::of_kind(action.kind().as_str()), Some(action));
        }
        assert_eq!(RunAction::of_kind("payroll.run.decided"), None);
        assert_eq!(RunAction::Calculate.right(), RUN_MANAGE);
        assert_eq!(RunAction::Review.right(), RUN_MANAGE);
        assert_eq!(RunAction::Lock.right(), RUN_LOCK);
        assert_eq!(RunAction::Reopen.right(), RUN_REOPEN);
        assert!(is_payroll_kind("payroll.run.reopen"));
        assert!(is_payroll_kind("payroll.run.payslip_files"));
        assert!(!is_payroll_kind("files.file.scan"));
    }

    #[test]
    fn a_queued_reopening_keeps_its_terms_and_no_reason() {
        let request = json!({ "expected_reopen_count": 2, "acknowledge_bank_file": true });
        assert_eq!(
            reopen_terms(&request),
            Some(ReopenTerms {
                expected_reopen_count: 2,
                acknowledge_bank_file: true
            })
        );
        assert_eq!(reopen_terms(&json!({ "expected_reopen_count": 2 })), None);
        assert_eq!(
            reopen_terms(
                &json!({ "expected_reopen_count": 1_i64 << 40, "acknowledge_bank_file": false })
            ),
            None
        );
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
