//! The paper of a decision (T-0208): the letter behind a move (an [`EmploymentChange`]) or behind a
//! change of pay or contract (its line in the employment history, which is never changed or deleted).
//!
//! The rights are those of the employee file: `people.employee.read` opens, `people.employee.write`
//! as well adds and removes, never on one's own record. A move that was cancelled or could not be
//! done keeps its papers, closed to changes.
//!
//! [`EmploymentChange`]: crate::employment_changes::EmploymentChange

use std::collections::HashMap;

use access::Caller;
use db::TenantTx;
use files::{FileAction, FileOwner, OwnerFuture};
use kernel::{AppError, ErrorCode};
use uuid::Uuid;

use crate::common::{conflict, query_failed};
use crate::employment_changes::{EmploymentChangeStatus, refuse_own_record};
use crate::{EMPLOYEE_READ, EMPLOYEE_WRITE};

/// The `owner_type` of the papers of a move. Stored with every file: never changes.
pub const CHANGE_PAPER: &str = "employment_change_paper";
/// The `owner_type` of the papers of a change of pay or contract. Never changes.
pub const EVENT_PAPER: &str = "employment_event_paper";
/// 409 detail code: the move was cancelled or could not be done.
pub const CHANGE_CLOSED: &str = "CHANGE_CLOSED";

/// The papers of moves. Registered in `api::file_owners()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ChangePapers;

impl FileOwner for ChangePapers {
    fn owner_type(&self) -> &'static str {
        CHANGE_PAPER
    }

    fn authorize<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        caller: &'a Caller<'a>,
        owner_id: Uuid,
        action: FileAction,
    ) -> OwnerFuture<'a> {
        Box::pin(authorize_change(tx, caller, owner_id, action))
    }
}

/// The papers of changes of pay and contract. Registered in `api::file_owners()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct EventPapers;

impl FileOwner for EventPapers {
    fn owner_type(&self) -> &'static str {
        EVENT_PAPER
    }

    fn authorize<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        caller: &'a Caller<'a>,
        owner_id: Uuid,
        action: FileAction,
    ) -> OwnerFuture<'a> {
        Box::pin(authorize_event(tx, caller, owner_id, action))
    }
}

async fn authorize_change(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    change_id: Uuid,
    action: FileAction,
) -> Result<(), AppError> {
    may_read(tx, caller).await?;
    let employee_id: Uuid = sqlx::query_scalar(
        "SELECT employee_id FROM employment_changes WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(change_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the change of a paper"))?
    .ok_or_else(AppError::not_found)?;
    if matches!(action, FileAction::Open | FileAction::CheckAgain) {
        return Ok(());
    }
    may_write(tx, caller, employee_id).await?;
    // The change is not cancelled until the file's change is committed.
    let status: String = sqlx::query_scalar(
        "SELECT status FROM employment_changes WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(change_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("lock the change of a paper"))?;
    match EmploymentChangeStatus::from_db(&status)
        .map_err(query_failed("decode the change of a paper"))?
    {
        EmploymentChangeStatus::Scheduled | EmploymentChangeStatus::Applied => Ok(()),
        EmploymentChangeStatus::Cancelled | EmploymentChangeStatus::Failed => Err(conflict(
            "employment_change_id",
            CHANGE_CLOSED,
            "The papers of a change that was not done no longer change.",
        )),
    }
}

/// Only a line of pay or contract has papers of its own: those of a move belong to the move.
async fn authorize_event(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    event_id: Uuid,
    action: FileAction,
) -> Result<(), AppError> {
    may_read(tx, caller).await?;
    let employee_id: Uuid = sqlx::query_scalar(
        "SELECT employee_id FROM employment_events WHERE tenant_id = $1 AND id = $2 \
         AND event_type IN ('SALARY_CHANGE', 'CONTRACT_CHANGE')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(event_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the history line of a paper"))?
    .ok_or_else(AppError::not_found)?;
    if matches!(action, FileAction::Open | FileAction::CheckAgain) {
        return Ok(());
    }
    may_write(tx, caller, employee_id).await
}

/// Who may not view employees does not learn that the record exists.
async fn may_read(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<(), AppError> {
    caller
        .require(tx, EMPLOYEE_READ)
        .await
        .map_err(|error| match error.code {
            ErrorCode::Forbidden => AppError::not_found(),
            _ => error,
        })
}

async fn may_write(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<(), AppError> {
    caller.require(tx, EMPLOYEE_WRITE).await?;
    refuse_own_record(tx, caller, employee_id).await
}

/// (can be opened or still being checked, cannot be opened) per record; a record without a paper is
/// not in the map.
pub(crate) async fn counts(
    tx: &mut TenantTx,
    owner_type: &str,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, (i64, i64)>, AppError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let found = files::lifecycle::count_of_records(tx, owner_type, ids).await?;
    Ok(found
        .into_iter()
        .map(|(id, count)| (id, (count.usable, count.unusable)))
        .collect())
}
