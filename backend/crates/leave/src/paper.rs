//! The paper of a leave request (T-0208): for sick leave usually a medical one, so its circle is
//! narrower than the request's. Everyone who sees the request sees THAT a paper is there
//! ([`LeavePaper`]); its name and content are for the employee himself and for the holders of
//! `leave.paper.open` with him in scope (HR). A manager who approves the leave is not one of them.
//!
//! A paper goes with the request ([`take`]) or comes later, while the request waits or after it was
//! approved. The employee only adds: taking one away (a wrong paper) is HR's, never for his own leave,
//! and audited. The papers of a request that was refused, withdrawn or taken back stay with it.

use std::collections::HashMap;

use access::{AccessDenied, Caller, Permission};
use audit::RequestMeta;
use db::TenantTx;
use files::{FileAction, FileOwner, OwnerFuture};
use kernel::{AppError, ErrorCode};
use serde::Serialize;
use uuid::Uuid;

use crate::requests::LeaveStatus;
use crate::{LEAVE_READ, PAPER_OPEN, conflict, field_error, query_failed, require_on_employee};

/// The `owner_type` of these files. Stored with every file: never changes.
pub const PAPER_OWNER_TYPE: &str = "leave_request_paper";
/// 409 detail code: the request was refused, withdrawn or taken back.
pub const REQUEST_CLOSED: &str = "REQUEST_CLOSED";

/// What everyone who sees the request is told about its paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeavePaper {
    /// There, checked, and HR can open it.
    Attached,
    /// There, still being checked: nobody can open it yet.
    BeingChecked,
    /// Something was sent, but nobody can open it: harmful, or it could not be checked.
    Unusable,
}

/// The papers of these requests. A request without one is not in the map.
pub(crate) async fn of_requests(
    tx: &mut TenantTx,
    request_ids: &[Uuid],
) -> Result<HashMap<Uuid, LeavePaper>, AppError> {
    if request_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let counts = files::lifecycle::count_of_records(tx, PAPER_OWNER_TYPE, request_ids).await?;
    Ok(counts
        .into_iter()
        .map(|(id, count)| {
            let paper = if count.being_checked > 0 {
                LeavePaper::BeingChecked
            } else if count.usable > 0 {
                LeavePaper::Attached
            } else {
                LeavePaper::Unusable
            };
            (id, paper)
        })
        .collect())
}

/// Does a request of `days` counted days need a paper? `after_days` is the type's rule.
pub(crate) fn is_required(after_days: Option<i32>, days: i64) -> bool {
    after_days.is_some_and(|after| days > i64::from(after))
}

/// The new request takes over the files its sender sent before it. 400 `paper_file_ids[i]` with
/// `NOT_FOUND`, `NOT_UPLOADED`, `HARMFUL` or `CHECK_FAILED` for a file that cannot go with it.
pub(crate) async fn take(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    request_id: Uuid,
    file_ids: &[Uuid],
) -> Result<(), AppError> {
    if file_ids.is_empty() {
        return Ok(());
    }
    let refused = files::lifecycle::set_of_record(
        tx,
        &caller.principal,
        meta,
        PAPER_OWNER_TYPE,
        request_id,
        file_ids,
    )
    .await?;
    if refused.is_empty() {
        return Ok(());
    }
    let mut problems = Vec::new();
    for (index, id) in file_ids.iter().enumerate() {
        if let Some(file) = refused.iter().find(|file| file.file_id == *id) {
            problems.push(field_error(format!("paper_file_ids[{index}]"), file.reason));
        }
    }
    Err(AppError::validation(problems))
}

/// Registered in `api::file_owners()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct LeavePapers;

impl FileOwner for LeavePapers {
    fn owner_type(&self) -> &'static str {
        PAPER_OWNER_TYPE
    }

    fn authorize<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        caller: &'a Caller<'a>,
        owner_id: Uuid,
        action: FileAction,
    ) -> OwnerFuture<'a> {
        Box::pin(authorize(tx, caller, owner_id, action))
    }
}

/// 404 for an unknown request, another company's and a person who may not see it; 403 for one who may
/// see it but not its paper (the manager).
async fn authorize(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    request_id: Uuid,
    action: FileAction,
) -> Result<(), AppError> {
    let (employee_id, _) = request_of(tx, request_id).await?;
    let me = caller.principal.membership_id;
    let own = people::directory::employee_of_membership(tx, me).await? == Some(employee_id);
    let hr = holds_on(tx, caller, PAPER_OPEN, employee_id).await?;
    if !own && !hr {
        return Err(if holds_on(tx, caller, LEAVE_READ, employee_id).await? {
            AccessDenied.into()
        } else {
            AppError::not_found()
        });
    }
    match action {
        FileAction::Open | FileAction::CheckAgain => return Ok(()),
        FileAction::Remove if own || !hr => return Err(AccessDenied.into()),
        FileAction::Attach | FileAction::Remove => {}
    }
    // Read again under the lock: the request is not decided or taken back until the file's change is
    // committed.
    let (_, status) = lock_request(tx, request_id).await?;
    match LeaveStatus::from_db(&status) {
        Some(LeaveStatus::Pending | LeaveStatus::Approved) => Ok(()),
        _ => Err(conflict(
            "The papers of a closed leave request no longer change.",
            "leave_request_id",
            REQUEST_CLOSED,
        )),
    }
}

/// Does the caller hold `permission` with this employee in scope?
async fn holds_on(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
    employee_id: Uuid,
) -> Result<bool, AppError> {
    match require_on_employee(tx, caller, permission, employee_id).await {
        Ok(_) => Ok(true),
        Err(error) if matches!(error.code, ErrorCode::Forbidden | ErrorCode::NotFound) => Ok(false),
        Err(error) => Err(error),
    }
}

async fn request_of(tx: &mut TenantTx, id: Uuid) -> Result<(Uuid, String), AppError> {
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT employee_id, status FROM leave_requests WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the leave request of a paper"))?;
    row.ok_or_else(AppError::not_found)
}

async fn lock_request(tx: &mut TenantTx, id: Uuid) -> Result<(Uuid, String), AppError> {
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT employee_id, status FROM leave_requests WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock the leave request of a paper"))?;
    row.ok_or_else(AppError::not_found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paper_is_required_after_the_days_of_the_type() {
        for (after, days, required) in [
            (None, 366, false),
            (Some(0), 1, true),
            (Some(2), 2, false),
            (Some(2), 3, true),
        ] {
            assert_eq!(is_required(after, days), required, "{after:?} {days}");
        }
    }
}
