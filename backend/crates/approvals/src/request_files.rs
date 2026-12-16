//! The files of a request's file fields (T-0208): approvals' answer to the `files` module, which asks
//! it before every access, and the take-over of the files when the request is sent.
//!
//! The person sends a file before the request exists (`files::UNSENT`) and names its id as the answer.
//! Sending the request moves the file to it, in one transaction: a request that is refused leaves the
//! file where it was, and a file no request takes is removed after 24 hours. From then on the files
//! change only with the answers: a returned request is sent again with other files. They stay with a
//! request that was refused or withdrawn, as its answers do.

use access::{AccessDenied, Caller};
use audit::RequestMeta;
use db::TenantTx;
use files::{FileAction, FileOwner, OwnerFuture};
use kernel::{AppError, ErrorCode};
use uuid::Uuid;

use crate::requests::sees_answers;
use crate::{Approvals, engine, field_error};

/// The `owner_type` of these files. Stored with every file: never changes.
pub const REQUEST_OWNER_TYPE: &str = "approval_request";

/// Registered in `api::file_owners()`.
#[derive(Clone)]
pub struct RequestFiles(pub Approvals);

impl FileOwner for RequestFiles {
    fn owner_type(&self) -> &'static str {
        REQUEST_OWNER_TYPE
    }

    fn authorize<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        caller: &'a Caller<'a>,
        owner_id: Uuid,
        action: FileAction,
    ) -> OwnerFuture<'a> {
        Box::pin(authorize(&self.0, tx, caller, owner_id, action))
    }
}

/// Who sees the answers opens the files and may have a failed check repeated. 404 for an unknown
/// request, another company's and a person who may not see it; 403 for the person it is about when
/// somebody else sent it (he sees the request, not its answers). Nobody adds or removes a file alone.
async fn authorize(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    request_id: Uuid,
    action: FileAction,
) -> Result<(), AppError> {
    crate::require_module_access(tx, caller).await?;
    let request = engine::load(tx, request_id, false)
        .await?
        .ok_or_else(AppError::not_found)?;
    let sees = sees_answers(engine, tx, caller, &request)
        .await
        .map_err(|error| match error.code {
            ErrorCode::Forbidden => AppError::not_found(),
            _ => error,
        })?;
    match action {
        FileAction::Open | FileAction::CheckAgain if sees => Ok(()),
        _ => Err(AccessDenied.into()),
    }
}

/// The request holds exactly these files (field key, file id) from now on. 400 `answers.{key}` with
/// `NOT_FOUND`, `NOT_UPLOADED`, `HARMFUL` or `CHECK_FAILED` for a file that cannot go with it.
pub(crate) async fn take(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    request_id: Uuid,
    sent: &[(String, Uuid)],
) -> Result<(), AppError> {
    let ids: Vec<Uuid> = sent.iter().map(|(_, id)| *id).collect();
    let refused = files::lifecycle::set_of_record(
        tx,
        &caller.principal,
        meta,
        REQUEST_OWNER_TYPE,
        request_id,
        &ids,
    )
    .await?;
    if refused.is_empty() {
        return Ok(());
    }
    let mut problems = Vec::new();
    for (key, id) in sent {
        if let Some(file) = refused.iter().find(|file| file.file_id == *id) {
            problems.push(field_error(format!("answers.{key}"), file.reason));
        }
    }
    Err(AppError::validation(problems))
}
