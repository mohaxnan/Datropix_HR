//! What the owning module calls inside its OWN transaction: its record and the files change
//! together or not at all. No permission is checked here: the module has already decided.

use std::collections::HashMap;

use access::Principal;
use audit::{Actor, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, ErrorCode};
use serde_json::json;
use uuid::Uuid;

use crate::model::{FileStatus, MAX_FILES_PER_RECORD};
use crate::owner::UNSENT;
use crate::store::{self, FileRow};
use crate::{query_failed, refused};

/// The files of one record whose bytes arrived and that were not removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FileCount {
    /// Can be opened, or still being checked.
    pub usable: i64,
    /// Of the usable ones: still being checked, so nobody can open them yet.
    pub being_checked: i64,
    /// Nobody can open it: harmful, or the check could not be done.
    pub unusable: i64,
}

/// How many files each record has. A record without one is not in the map.
pub async fn count_of_records(
    tx: &mut TenantTx,
    owner_type: &str,
    owner_ids: &[Uuid],
) -> Result<HashMap<Uuid, FileCount>, AppError> {
    let tenant = store::tenant_of(tx);
    let rows: Vec<(Uuid, i64, i64, i64)> = sqlx::query_as(
        "SELECT owner_id, count(*) FILTER (WHERE status IN ('QUARANTINED', 'CLEAN')), \
         count(*) FILTER (WHERE status = 'QUARANTINED'), \
         count(*) FILTER (WHERE status IN ('INFECTED', 'SCAN_FAILED')) \
         FROM files WHERE tenant_id = $1 AND owner_type = $2 AND owner_id = ANY($3) \
         AND status IN ('QUARANTINED', 'CLEAN', 'INFECTED', 'SCAN_FAILED') GROUP BY owner_id",
    )
    .bind(tenant)
    .bind(owner_type)
    .bind(owner_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count files of records"))?;
    Ok(rows
        .into_iter()
        .map(|(owner_id, usable, being_checked, unusable)| {
            let count = FileCount {
                usable,
                being_checked,
                unusable,
            };
            (owner_id, count)
        })
        .collect())
}

/// A file that cannot go with a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefusedFile {
    pub file_id: Uuid,
    /// `NOT_FOUND` (unknown, removed, somebody else's or another record's), `NOT_UPLOADED`,
    /// `HARMFUL` or `CHECK_FAILED`.
    pub reason: &'static str,
}

/// From now on the record holds exactly `file_ids`: files `sender` sent before it existed
/// ([`UNSENT`]) move to it, files it already has stay, its other files are removed. A file that is
/// still being checked may go along: nobody opens it before it is clean.
///
/// Returns the files that cannot go; then nothing was changed, and the module refuses the request.
/// At most [`MAX_FILES_PER_RECORD`] (the module checks it with its own message).
pub async fn set_of_record(
    tx: &mut TenantTx,
    sender: &Principal,
    meta: &RequestMeta,
    owner_type: &str,
    owner_id: Uuid,
    file_ids: &[Uuid],
) -> Result<Vec<RefusedFile>, AppError> {
    // Always locked in the same order, so two requests with the same files never wait in a circle.
    let mut wanted = file_ids.to_vec();
    wanted.sort_unstable();
    wanted.dedup();
    if i64::try_from(wanted.len()).unwrap_or(i64::MAX) > MAX_FILES_PER_RECORD {
        return Err(refused(
            ErrorCode::ValidationFailed,
            "A record cannot hold this many files.",
            "files",
            "TOO_MANY_FILES",
        ));
    }
    let mut refusals = Vec::new();
    let mut arriving = Vec::new();
    for file_id in &wanted {
        let reason = match store::lock(tx, *file_id).await? {
            Some(row) => {
                let here = row.owner_type == owner_type && row.owner_id == owner_id;
                let own_unsent =
                    row.is_unsent() && row.uploaded_by_membership_id == sender.membership_id;
                match row.status() {
                    _ if !here && !own_unsent => Some("NOT_FOUND"),
                    FileStatus::Removed => Some("NOT_FOUND"),
                    FileStatus::AwaitingUpload => Some("NOT_UPLOADED"),
                    FileStatus::Infected => Some("HARMFUL"),
                    FileStatus::ScanFailed => Some("CHECK_FAILED"),
                    FileStatus::Quarantined | FileStatus::Clean => {
                        if own_unsent {
                            arriving.push(row);
                        }
                        None
                    }
                }
            }
            None => Some("NOT_FOUND"),
        };
        if let Some(reason) = reason {
            refusals.push(RefusedFile {
                file_id: *file_id,
                reason,
            });
        }
    }
    if !refusals.is_empty() {
        return Ok(refusals);
    }
    let actor = Actor::from_principal(sender);
    for dropped in store::of_record(tx, owner_type, owner_id).await? {
        if !wanted.contains(&dropped.id) {
            remove_one(tx, &actor, Some(sender.membership_id), meta, dropped.id).await?;
        }
    }
    for row in arriving {
        attach_one(tx, &actor, meta, &row, owner_type, owner_id).await?;
    }
    Ok(Vec::new())
}

/// Moves a locked [`UNSENT`] file to its record.
async fn attach_one(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    row: &FileRow,
    owner_type: &str,
    owner_id: Uuid,
) -> Result<(), AppError> {
    let tenant = store::tenant_of(tx);
    let moved = sqlx::query(
        "UPDATE files SET owner_type = $3, owner_id = $4 WHERE tenant_id = $1 AND id = $2 AND owner_type = $5",
    )
    .bind(tenant)
    .bind(row.id)
    .bind(owner_type)
    .bind(owner_id)
    .bind(UNSENT)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("attach file to its record"))?;
    if moved.rows_affected() != 1 {
        return Err(AppError::internal());
    }
    let mut attached = row.clone();
    attached.owner_type = owner_type.to_owned();
    attached.owner_id = owner_id;
    store::record_event(
        tx,
        actor,
        meta,
        store::ATTACH,
        row.id,
        Some(row.facts(row.status())),
        Some(attached.facts(attached.status())),
    )
    .await
}

/// The files of one record go to another record of the owning module, which has decided that the
/// papers change hands (T-0264: a new hire's paper becomes a paper of his employee file). Files
/// that can be opened or are still being checked move; harmful, unchecked or removed ones stay
/// behind. Download links already given out for a moved file end. Returns how many moved.
pub async fn move_of_record(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    from: (&str, Uuid),
    to: (&str, Uuid),
) -> Result<usize, AppError> {
    let tenant = store::tenant_of(tx);
    let mut moved = 0;
    for found in store::of_record(tx, from.0, from.1).await? {
        let Some(row) = store::lock(tx, found.id).await? else {
            continue;
        };
        let still_here = row.owner_type == from.0 && row.owner_id == from.1;
        if !still_here || !matches!(row.status(), FileStatus::Quarantined | FileStatus::Clean) {
            continue;
        }
        sqlx::query(
            "UPDATE files SET owner_type = $3, owner_id = $4 WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant)
        .bind(row.id)
        .bind(to.0)
        .bind(to.1)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("move file to another record"))?;
        sqlx::query("DELETE FROM file_links WHERE tenant_id = $1 AND file_id = $2")
            .bind(tenant)
            .bind(row.id)
            .execute(&mut **tx)
            .await
            .map_err(query_failed("end links of a moved file"))?;
        let mut arrived = row.clone();
        arrived.owner_type = to.0.to_owned();
        arrived.owner_id = to.1;
        store::record_event(
            tx,
            actor,
            meta,
            store::ATTACH,
            row.id,
            Some(row.facts(row.status())),
            Some(arrived.facts(arrived.status())),
        )
        .await?;
        moved += 1;
    }
    Ok(moved)
}

/// The record is being deleted: its files go with it. Bytes under retention or a legal hold stay
/// in storage, unreachable, until they may go. Returns how many files were removed.
pub async fn remove_of_record(
    tx: &mut TenantTx,
    actor: &Actor,
    removed_by: Option<Uuid>,
    meta: &RequestMeta,
    owner_type: &str,
    owner_id: Uuid,
) -> Result<usize, AppError> {
    let mut removed = 0;
    for found in store::of_record(tx, owner_type, owner_id).await? {
        if remove_one(tx, actor, removed_by, meta, found.id).await? {
            removed += 1;
        }
    }
    Ok(removed)
}

/// `false` = it was removed already.
async fn remove_one(
    tx: &mut TenantTx,
    actor: &Actor,
    removed_by: Option<Uuid>,
    meta: &RequestMeta,
    file_id: Uuid,
) -> Result<bool, AppError> {
    let locked = store::lock(tx, file_id).await?;
    let Some(row) = locked.filter(|row| row.status() != FileStatus::Removed) else {
        return Ok(false);
    };
    store::mark_removed(tx, row.id, removed_by).await?;
    store::enqueue_sweep(tx, row.id, None).await?;
    store::record_event(
        tx,
        actor,
        meta,
        store::REMOVE,
        row.id,
        Some(row.facts(row.status())),
        Some(row.facts(FileStatus::Removed)),
    )
    .await?;
    Ok(true)
}

/// The last day (Saudi calendar) the bytes must be kept; `None` = no period. The period itself is
/// the company's policy (not decided, card T-0111).
pub async fn set_retention(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    file_id: Uuid,
    retain_until: Option<NaiveDate>,
) -> Result<(), AppError> {
    let row = keepable(tx, file_id).await?;
    let tenant = store::tenant_of(tx);
    sqlx::query("UPDATE files SET retain_until = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tenant)
        .bind(file_id)
        .bind(retain_until)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("write retention"))?;
    record_keeping(tx, actor, meta, &row, retain_until, row.legal_hold).await
}

/// While a hold is on, nobody removes the file and its bytes are never deleted.
pub async fn set_legal_hold(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    file_id: Uuid,
    hold: bool,
) -> Result<(), AppError> {
    let row = keepable(tx, file_id).await?;
    let tenant = store::tenant_of(tx);
    sqlx::query("UPDATE files SET legal_hold = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tenant)
        .bind(file_id)
        .bind(hold)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("write legal hold"))?;
    record_keeping(tx, actor, meta, &row, row.retain_until, hold).await
}

/// The locked file, unless its bytes are already being deleted.
async fn keepable(tx: &mut TenantTx, file_id: Uuid) -> Result<FileRow, AppError> {
    let row = store::lock(tx, file_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if row.purge_started_at.is_some() {
        return Err(refused(
            ErrorCode::Conflict,
            "The content of this file has already been deleted.",
            "file",
            "ALREADY_PURGED",
        ));
    }
    Ok(row)
}

async fn record_keeping(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    row: &FileRow,
    retain_until: Option<NaiveDate>,
    legal_hold: bool,
) -> Result<(), AppError> {
    // A file nobody can reach any more may be waiting for exactly this change.
    if matches!(row.status(), FileStatus::Removed | FileStatus::Infected) {
        store::enqueue_sweep(tx, row.id, None).await?;
    }
    let before = json!({ "retain_until": row.retain_until, "legal_hold": row.legal_hold });
    let after = json!({ "retain_until": retain_until, "legal_hold": legal_hold });
    store::record_event(
        tx,
        actor,
        meta,
        store::RETAIN,
        row.id,
        Some(before),
        Some(after),
    )
    .await
}
