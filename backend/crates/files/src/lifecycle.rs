//! What the owning module calls inside its OWN transaction: its record and the files change
//! together or not at all. No permission is checked here: the module has already decided.

use std::collections::HashMap;

use audit::{Actor, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, ErrorCode};
use serde_json::json;
use uuid::Uuid;

use crate::model::FileStatus;
use crate::store::{self, FileRow};
use crate::{query_failed, refused};

/// The files of one record whose bytes arrived and that were not removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FileCount {
    /// Can be opened, or still being checked.
    pub usable: i64,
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
    let rows: Vec<(Uuid, i64, i64)> = sqlx::query_as(
        "SELECT owner_id, count(*) FILTER (WHERE status IN ('QUARANTINED', 'CLEAN')), \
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
        .map(|(owner_id, usable, unusable)| (owner_id, FileCount { usable, unusable }))
        .collect())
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
        let locked = store::lock(tx, found.id).await?;
        let Some(row) = locked.filter(|row| row.status() != FileStatus::Removed) else {
            continue;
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
        removed += 1;
    }
    Ok(removed)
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
