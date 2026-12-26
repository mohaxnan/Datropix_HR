//! The papers a new hire uploads (`prehire_space_papers`). A file belongs to ONE paper
//! (`owner_type` [`PREHIRE_PAPER`], `owner_id` the paper's id) and goes through the files module
//! like every other file: declared type and size, the type the bytes really have, the scan; nobody
//! opens it before it is clean.
//!
//! Who may do what ([`PrehirePapers::authorize`]):
//! - the person of the space (his membership): add and remove while the space is OPEN and the
//!   privacy notice is accepted; see his files while it is OPEN or SUBMITTED;
//! - HR (`people.employee.write`, whole company): see and have a file checked again, never add or
//!   remove;
//! - anybody else, another new hire included: 404 (he does not learn that the paper exists).

use std::collections::HashMap;

use access::Caller;
use db::TenantTx;
use files::{FileAction, FileOwner, OwnerFuture};
use kernel::{AppError, ErrorCode};
use sqlx::Row;
use uuid::Uuid;

use super::{PRIVACY_NOTICE_VERSION, PrehirePaper, PrehirePaperFiles, PrehireStatus};
use crate::EMPLOYEE_WRITE;
use crate::common::{conflict, query_failed};

/// The `owner_type` of a new hire's paper.
pub const PREHIRE_PAPER: &str = "prehire_paper";

/// The papers of new hires. Registered in `api::file_owners()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct PrehirePapers;

impl FileOwner for PrehirePapers {
    fn owner_type(&self) -> &'static str {
        PREHIRE_PAPER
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

async fn authorize(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    paper_id: Uuid,
    action: FileAction,
) -> Result<(), AppError> {
    let row = sqlx::query(
        "SELECT s.membership_id, s.status, s.privacy_notice_version \
         FROM prehire_space_papers p JOIN prehire_spaces s ON s.tenant_id = p.tenant_id AND s.id = p.space_id \
         WHERE p.tenant_id = $1 AND p.id = $2 FOR SHARE OF s",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(paper_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find pre-hire paper"))?
    .ok_or_else(AppError::not_found)?;
    let decode = || -> Result<(Option<Uuid>, String, Option<String>), sqlx::Error> {
        Ok((
            row.try_get("membership_id")?,
            row.try_get("status")?,
            row.try_get("privacy_notice_version")?,
        ))
    };
    let (membership, status, notice) = decode().map_err(query_failed("decode pre-hire paper"))?;
    let status = PrehireStatus::from_db(&status).map_err(query_failed("decode pre-hire status"))?;
    if membership == Some(caller.principal.membership_id) {
        return own_access(status, notice.as_deref(), action);
    }
    // HR: the right that owns drafts, whole company. Without it the paper does not exist.
    caller
        .require(tx, EMPLOYEE_WRITE)
        .await
        .map_err(|error| match error.code {
            ErrorCode::Forbidden => AppError::not_found(),
            _ => error,
        })?;
    match action {
        FileAction::Open | FileAction::CheckAgain => Ok(()),
        FileAction::Attach | FileAction::Remove => Err(AppError::new(
            ErrorCode::Forbidden,
            "Only the new hire adds or removes his papers.",
        )),
    }
}

/// The person of the space.
fn own_access(
    status: PrehireStatus,
    notice: Option<&str>,
    action: FileAction,
) -> Result<(), AppError> {
    if !status.is_live() {
        return Err(AppError::not_found());
    }
    match action {
        FileAction::Open | FileAction::CheckAgain => Ok(()),
        FileAction::Attach | FileAction::Remove => {
            if status != PrehireStatus::Open {
                return Err(conflict(
                    "space",
                    "SUBMITTED",
                    "Your file was sent; wait for HR's answer.",
                ));
            }
            if notice != Some(PRIVACY_NOTICE_VERSION) {
                return Err(conflict(
                    "privacy",
                    "NOT_ACCEPTED",
                    "Read and accept the privacy notice first.",
                ));
            }
            Ok(())
        }
    }
}

/// The papers of space `space_id`, in order, with their file counts.
pub(crate) async fn of_space(
    tx: &mut TenantTx,
    space_id: Uuid,
) -> Result<Vec<PrehirePaper>, AppError> {
    let rows = sqlx::query(
        "SELECT id, name_ar, name_en, required FROM prehire_space_papers \
         WHERE tenant_id = $1 AND space_id = $2 ORDER BY sort_order, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(space_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list pre-hire papers"))?;
    let mut papers = rows
        .iter()
        .map(|row| {
            Ok(PrehirePaper {
                id: row.try_get("id")?,
                name_ar: row.try_get("name_ar")?,
                name_en: row.try_get("name_en")?,
                required: row.try_get("required")?,
                files: PrehirePaperFiles::default(),
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode pre-hire paper"))?;
    let ids: Vec<Uuid> = papers.iter().map(|paper| paper.id).collect();
    let counts: HashMap<Uuid, files::lifecycle::FileCount> =
        files::lifecycle::count_of_records(tx, PREHIRE_PAPER, &ids).await?;
    for paper in &mut papers {
        if let Some(count) = counts.get(&paper.id) {
            paper.files = PrehirePaperFiles {
                usable: count.usable,
                being_checked: count.being_checked,
                refused: count.unusable,
            };
        }
    }
    Ok(papers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_person_changes_papers_only_while_open_and_after_the_notice() {
        let notice = Some(PRIVACY_NOTICE_VERSION);
        assert!(own_access(PrehireStatus::Open, notice, FileAction::Attach).is_ok());
        assert!(own_access(PrehireStatus::Open, notice, FileAction::Remove).is_ok());
        let before_notice = own_access(PrehireStatus::Open, None, FileAction::Attach).unwrap_err();
        assert_eq!(before_notice.details[0].code, "NOT_ACCEPTED");
        let old_notice =
            own_access(PrehireStatus::Open, Some("old"), FileAction::Attach).unwrap_err();
        assert_eq!(old_notice.details[0].code, "NOT_ACCEPTED");
        let sent = own_access(PrehireStatus::Submitted, notice, FileAction::Attach).unwrap_err();
        assert_eq!(sent.details[0].code, "SUBMITTED");
        assert!(own_access(PrehireStatus::Submitted, notice, FileAction::Open).is_ok());
        for closed in [PrehireStatus::Hired, PrehireStatus::Closed] {
            for action in [FileAction::Open, FileAction::Attach] {
                assert_eq!(
                    own_access(closed, notice, action).unwrap_err().code,
                    ErrorCode::NotFound
                );
            }
        }
    }
}
