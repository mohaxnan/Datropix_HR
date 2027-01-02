//! The signed paper of a loan (T-0208): the agreement, the receipt of the payment. Everyone who sees
//! the loan sees how many files are there ([`crate::loans::Loan::file_count`]). Name and content are
//! for the employee himself and for HR: whoever may request, pay out or change loans for him. A
//! manager who only sees the loans of his team does not open them (they can show the bank account).
//!
//! The employee and HR add papers while the loan waits or is repaid. Only a holder of
//! `loans.loan.manage` removes a wrong one, never on his own loan. The papers of a closed loan stay.

use access::{AccessDenied, Caller, Permission};
use audit::RequestMeta;
use db::TenantTx;
use files::{FileAction, FileOwner, OwnerFuture};
use kernel::{AppError, ErrorCode};
use uuid::Uuid;

use crate::loans::{Loan, LoanStatus};
use crate::{
    LOAN_DISBURSE, LOAN_MANAGE, LOAN_READ, LOAN_REQUEST_ON_BEHALF, conflict, field_error,
    query_failed, require_on_employee,
};

/// The `owner_type` of these files. Stored with every file: never changes.
pub const PAPER_OWNER_TYPE: &str = "loan_paper";
/// The `owner_type` of the files that came with the request (T-0279 S3), such as an invoice; the `owner_id` is the loan. They are
/// never the signed paper, so they are no consent ([`crate::consent`]). Stored with every file: never changes.
pub const REQUEST_FILE_OWNER_TYPE: &str = "loan_request_file";
/// 409 detail code: the loan is repaid, was refused or cancelled.
pub const LOAN_CLOSED: &str = "LOAN_CLOSED";

/// The new loan takes over the files its sender sent before it (T-0279 S3). 400 `file_ids[i]` with `NOT_FOUND`,
/// `NOT_UPLOADED`, `HARMFUL` or `CHECK_FAILED` for a file that cannot go with it.
pub(crate) async fn take(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    loan_id: Uuid,
    file_ids: &[Uuid],
) -> Result<(), AppError> {
    if file_ids.is_empty() {
        return Ok(());
    }
    let by = &caller.principal;
    let refused =
        files::lifecycle::set_of_record(tx, by, meta, REQUEST_FILE_OWNER_TYPE, loan_id, file_ids)
            .await?;
    let mut problems = Vec::new();
    for (index, id) in file_ids.iter().enumerate() {
        if let Some(file) = refused.iter().find(|file| file.file_id == *id) {
            problems.push(field_error(format!("file_ids[{index}]"), file.reason));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// Registered in `api::file_owners()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct LoanPapers;

impl FileOwner for LoanPapers {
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

/// The files of the request ([`REQUEST_FILE_OWNER_TYPE`]), by the rules of [`LoanPapers`]. Registered in `api::file_owners()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct LoanRequestFiles;

impl FileOwner for LoanRequestFiles {
    fn owner_type(&self) -> &'static str {
        REQUEST_FILE_OWNER_TYPE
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

/// 404 for an unknown loan, another company's and a person who may not see it; 403 for one who sees
/// the loan but not its papers, and for a removal without the right.
async fn authorize(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    loan_id: Uuid,
    action: FileAction,
) -> Result<(), AppError> {
    let employee_id: Uuid =
        sqlx::query_scalar("SELECT employee_id FROM loans WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(loan_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("find the loan of a paper"))?
            .ok_or_else(AppError::not_found)?;
    let own = opens(tx, caller, employee_id).await?;
    match action {
        FileAction::Open | FileAction::CheckAgain => return Ok(()),
        FileAction::Attach => {}
        FileAction::Remove => {
            if own || !holds_on(tx, caller, LOAN_MANAGE, employee_id).await? {
                return Err(AccessDenied.into());
            }
        }
    }
    // The loan is not closed until the file's change is committed.
    let status: String =
        sqlx::query_scalar("SELECT status FROM loans WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(loan_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("lock the loan of a paper"))?;
    match LoanStatus::from_db(&status) {
        Some(LoanStatus::Pending | LoanStatus::Active) => Ok(()),
        _ => Err(conflict(
            "The papers of a closed loan no longer change.",
            "loan_id",
            LOAN_CLOSED,
        )),
    }
}

/// Who opens the papers of this employee's loans: he himself (`true`) and HR (`false`). 403 for anybody else who sees the loans,
/// 404 for the rest.
pub(crate) async fn opens(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<bool, AppError> {
    let me = caller.principal.membership_id;
    if people::directory::employee_of_membership(tx, me).await? == Some(employee_id) {
        return Ok(true);
    }
    for right in [LOAN_REQUEST_ON_BEHALF, LOAN_DISBURSE, LOAN_MANAGE] {
        if holds_on(tx, caller, right, employee_id).await? {
            return Ok(false);
        }
    }
    Err(if holds_on(tx, caller, LOAN_READ, employee_id).await? {
        AccessDenied.into()
    } else {
        AppError::not_found()
    })
}

/// Does the caller hold `permission` with this employee in scope?
pub(crate) async fn holds_on(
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

/// Fills the file counts of [`Loan`]: its signed papers and the files of its request.
pub(crate) async fn count_files(tx: &mut TenantTx, loans: &mut [Loan]) -> Result<(), AppError> {
    if loans.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = loans.iter().map(|loan| loan.id).collect();
    let counts = files::lifecycle::count_of_records(tx, PAPER_OWNER_TYPE, &ids).await?;
    let sent = files::lifecycle::count_of_records(tx, REQUEST_FILE_OWNER_TYPE, &ids).await?;
    for loan in loans {
        let with_request = sent.get(&loan.id).copied().unwrap_or_default();
        loan.request_file_count = with_request.usable;
        loan.unusable_request_file_count = with_request.unusable;
        let count = counts.get(&loan.id).copied().unwrap_or_default();
        loan.file_count = count.usable;
        loan.unusable_file_count = count.unusable;
    }
    Ok(())
}
