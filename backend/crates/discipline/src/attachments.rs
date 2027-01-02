//! The files of a violation (T-0299): discipline's answer to the `files` module, which asks it before every access.
//! Who reads the violation opens them, and so do the steps of its approval path. The employee it is about opens them only
//! when the company chose to show him what was written. Whoever may record on him adds files, never to his own case,
//! while the penalty waits or stands; he takes one away only before the decision, so what it rests on stays.

use access::Caller;
use approvals::Approvals;
use audit::RequestMeta;
use db::TenantTx;
use files::{FileAction, FileOwner, OwnerFuture};
use kernel::AppError;
use uuid::Uuid;

use crate::violations::{ViolationStatus, forbid_own_record};
use crate::{VIOLATION_READ, VIOLATION_RECORD, conflict, field_error, holds_on, query_failed};

/// The `owner_type` of these files. Stored with every file: never changes.
pub const OWNER_TYPE: &str = "discipline_violation";
/// 409 detail code (field `owner_id`): the files of this case no longer change.
pub const VIOLATION_CLOSED: &str = "VIOLATION_CLOSED";

/// The new record takes over the files its sender sent before it. 400 `attachment_file_ids[i]` with `NOT_FOUND`,
/// `NOT_UPLOADED`, `HARMFUL` or `CHECK_FAILED` for a file that cannot go with it.
pub(crate) async fn take(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    owner_id: Uuid,
    file_ids: &[Uuid],
) -> Result<(), AppError> {
    if file_ids.is_empty() {
        return Ok(());
    }
    let refused = files::lifecycle::set_of_record(
        tx,
        &caller.principal,
        meta,
        OWNER_TYPE,
        owner_id,
        file_ids,
    )
    .await?;
    if refused.is_empty() {
        return Ok(());
    }
    let problems = file_ids
        .iter()
        .enumerate()
        .filter_map(|(index, id)| {
            let file = refused.iter().find(|file| file.file_id == *id)?;
            Some(field_error(
                format!("attachment_file_ids[{index}]"),
                file.reason,
            ))
        })
        .collect();
    Err(AppError::validation(problems))
}

/// Registered in `api::file_owners()`.
#[derive(Clone)]
pub struct ViolationFiles(pub Approvals);

impl FileOwner for ViolationFiles {
    fn owner_type(&self) -> &'static str {
        OWNER_TYPE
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

struct Case {
    employee_id: Uuid,
    status: ViolationStatus,
    approval: Option<Uuid>,
    shared: bool,
    exempted: bool,
}

/// 404 for an unknown case and for everyone who may not read it.
async fn authorize(
    engine: &Approvals,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    owner_id: Uuid,
    action: FileAction,
) -> Result<(), AppError> {
    let case = case_of(tx, owner_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let me = caller.principal.membership_id;
    if people::directory::employee_of_membership(tx, me).await? == Some(case.employee_id) {
        let opens = matches!(action, FileAction::Open) && case.shared;
        return if opens {
            Ok(())
        } else {
            Err(AppError::not_found())
        };
    }
    let reads = holds_on(tx, caller, VIOLATION_READ, case.employee_id).await?
        || match case.approval {
            Some(request) => {
                approvals::requests::is_in_path(engine, tx, &caller.principal, request).await?
            }
            None => false,
        };
    if !reads {
        return Err(AppError::not_found());
    }
    if matches!(action, FileAction::Open | FileAction::CheckAgain) {
        return Ok(());
    }
    crate::require_on_employee(tx, caller, VIOLATION_RECORD, case.employee_id).await?;
    forbid_own_record(tx, caller, case.employee_id).await?;
    // Read again under the lock: the case is not decided or exempted until the file's change is committed.
    crate::case::lock_violation(tx, owner_id).await?;
    let case = case_of(tx, owner_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let open = match action {
        FileAction::Remove => case.status == ViolationStatus::PendingApproval,
        _ => matches!(
            case.status,
            ViolationStatus::PendingApproval | ViolationStatus::Approved
        ),
    };
    if open && !case.exempted {
        Ok(())
    } else {
        Err(conflict(
            "The files of this case no longer change.",
            "owner_id",
            VIOLATION_CLOSED,
        ))
    }
}

async fn case_of(tx: &mut TenantTx, id: Uuid) -> Result<Option<Case>, AppError> {
    let row: Option<(Uuid, String, Option<Uuid>, bool, bool)> = sqlx::query_as(
        "SELECT v.employee_id, v.status, v.approval_request_id, v.share_with_employee, x.violation_id IS NOT NULL \
         FROM discipline_violations v \
         LEFT JOIN discipline_exemptions x ON x.tenant_id = v.tenant_id AND x.violation_id = v.id \
         WHERE v.tenant_id = $1 AND v.id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the case of a file"))?;
    row.map(|(employee_id, status, approval, shared, exempted)| {
        Ok(Case {
            employee_id,
            status: ViolationStatus::from_db(&status).ok_or_else(AppError::internal)?,
            approval,
            shared,
            exempted,
        })
    })
    .transpose()
}
