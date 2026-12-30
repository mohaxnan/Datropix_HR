//! Files beside a one-off entry (T-0111 F3): payroll's answer to the `files` module, which asks it
//! before every access. The rights are those of the entry itself: who reads the run's entries opens
//! their files; who may add and delete entries adds and removes files, while the run is open. No
//! employee reads entries, so no employee reaches these files.
//!
//! The files go with their entry ([`crate::runs::delete_entry`], same transaction). `files` owns its
//! tables; nothing here reads them directly.

use access::Caller;
use db::TenantTx;
use files::{FileAction, FileOwner, OwnerFuture};
use kernel::{AppError, ErrorCode};
use uuid::Uuid;

use crate::group_rights::{GroupRight, on_run};
use crate::query_failed;
use crate::runs::{RunEntry, lock_status, not_open};

/// The `owner_type` of these files. Stored with every file: never changes.
pub const ENTRY_OWNER_TYPE: &str = "payroll_run_entry";

/// Registered in `api::file_owners()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct EntryFiles;

impl FileOwner for EntryFiles {
    fn owner_type(&self) -> &'static str {
        ENTRY_OWNER_TYPE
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

/// 404 for an unknown entry, another company's entry and a person who may not read entries. A
/// change needs `payroll.run.edit_amounts` too (403) and an open run (409 RUN_NOT_OPEN).
async fn authorize(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    entry_id: Uuid,
    action: FileAction,
) -> Result<(), AppError> {
    let run_id = run_of(tx, entry_id).await?;
    on_run(tx, caller, GroupRight::View, run_id)
        .await
        .map_err(|error| match error.code {
            ErrorCode::Forbidden => AppError::not_found(),
            _ => error,
        })?;
    if action == FileAction::Open {
        return Ok(());
    }
    on_run(tx, caller, GroupRight::EditAmounts, run_id).await?;
    // The run stays locked until the file's change is committed, as for a change of the entry: the
    // run is not sent for approval, and the entry is not deleted, in between.
    let run = lock_status(tx, run_id).await?;
    if !run.status.is_open() {
        return Err(not_open());
    }
    // It may have been deleted while this waited for the lock.
    run_of(tx, entry_id).await.map(|_| ())
}

async fn run_of(tx: &mut TenantTx, entry_id: Uuid) -> Result<Uuid, AppError> {
    let run_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT run_id FROM payroll_run_entries WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entry_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the entry of a file"))?;
    run_id.ok_or_else(AppError::not_found)
}

/// Fills [`RunEntry::file_count`] and [`RunEntry::unusable_file_count`].
pub(crate) async fn count_files(
    tx: &mut TenantTx,
    entries: &mut [RunEntry],
) -> Result<(), AppError> {
    if entries.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = entries.iter().map(|entry| entry.id).collect();
    let counts = files::lifecycle::count_of_records(tx, ENTRY_OWNER_TYPE, &ids).await?;
    for entry in entries {
        let count = counts.get(&entry.id).copied().unwrap_or_default();
        entry.file_count = count.usable;
        entry.unusable_file_count = count.unusable;
    }
    Ok(())
}
