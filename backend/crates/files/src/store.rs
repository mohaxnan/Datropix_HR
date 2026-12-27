//! The statements on `files` and `file_links` shared by the service, the lifecycle calls and the
//! jobs. Every one runs in a tenant transaction and names the tenant besides RLS.

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use jobs::{NewJob, Retry, enqueue};
use kernel::{AppError, Timestamp};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::model::{FileRecord, FileStatus};
use crate::owner::UNSENT;
use crate::{SCAN_JOB, SWEEP_JOB, query_failed};

pub(crate) const REGISTER: Action = Action::new("files.file.register");
pub(crate) const UPLOAD: Action = Action::new("files.file.upload");
/// A file the server made itself was kept (T-0244 S4, [`crate::generated`]).
pub(crate) const GENERATE: Action = Action::new("files.file.generate");
pub(crate) const SCAN: Action = Action::new("files.file.scan");
pub(crate) const CHECK_AGAIN: Action = Action::new("files.file.check_again");
pub(crate) const OPEN: Action = Action::new("files.file.open");
/// A file sent before its record now belongs to it.
pub(crate) const ATTACH: Action = Action::new("files.file.attach");
pub(crate) const REMOVE: Action = Action::new("files.file.remove");
pub(crate) const RETAIN: Action = Action::new("files.file.retain");
pub(crate) const PURGE: Action = Action::new("files.file.purge");

/// Tries of one job; the last one has its own answer (see [`crate::jobs`]).
const ATTEMPTS: u8 = 5;

/// The columns of a [`FileRow`]; every statement adds its own condition.
macro_rules! select_file {
    () => {
        "SELECT id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, status, \
         uploaded_by_membership_id, uploaded_at, retain_until, legal_hold, purge_started_at, purged_at, \
         created_at FROM files WHERE tenant_id = $1 "
    };
}

const LOCK_FILE: &str = concat!(select_file!(), "AND id = $2 FOR UPDATE");
const FIND_FILE: &str = concat!(select_file!(), "AND id = $2 AND status <> 'REMOVED'");
const FILES_OF_RECORD: &str = concat!(
    select_file!(),
    "AND owner_type = $2 AND owner_id = $3 AND status <> 'REMOVED' ORDER BY created_at, id"
);

#[derive(Clone, sqlx::FromRow)]
pub(crate) struct FileRow {
    pub id: Uuid,
    pub owner_type: String,
    pub owner_id: Uuid,
    pub file_name: String,
    pub content_type: String,
    pub size_bytes: i64,
    pub sha256: Vec<u8>,
    status: String,
    pub uploaded_by_membership_id: Uuid,
    uploaded_at: Option<DateTime<Utc>>,
    pub retain_until: Option<NaiveDate>,
    pub legal_hold: bool,
    pub purge_started_at: Option<DateTime<Utc>>,
    pub purged_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl FileRow {
    /// A value this version does not know is treated as closed.
    pub fn status(&self) -> FileStatus {
        FileStatus::from_db(&self.status).unwrap_or(FileStatus::ScanFailed)
    }

    /// Sent before its record exists, and the record has not taken it yet.
    pub fn is_unsent(&self) -> bool {
        self.owner_type == UNSENT
    }

    /// The file as `viewer` (a membership) sees it.
    pub fn record(&self, viewer: Uuid) -> FileRecord {
        let waits_for_viewer =
            self.status() == FileStatus::AwaitingUpload && self.uploaded_by_membership_id == viewer;
        FileRecord {
            id: self.id,
            owner_type: self.owner_type.clone(),
            owner_id: self.owner_id,
            file_name: self.file_name.clone(),
            content_type: self.content_type.clone(),
            size_bytes: self.size_bytes,
            status: self.status(),
            uploaded_by_membership_id: self.uploaded_by_membership_id,
            uploaded_at: self.uploaded_at.map(Timestamp::from),
            sha256: waits_for_viewer.then(|| hex(&self.sha256)),
            created_at: self.created_at.into(),
        }
    }

    /// What the audit trail may know: no name, no hash.
    pub fn facts(&self, status: FileStatus) -> Value {
        json!({
            "owner_type": self.owner_type,
            "owner_id": self.owner_id,
            "content_type": self.content_type,
            "size_bytes": self.size_bytes,
            "status": status.db_value(),
        })
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn tenant_of(tx: &TenantTx) -> Uuid {
    *tx.tenant().tenant_id.as_uuid()
}

/// One file, whatever its status; the row stays locked until the transaction ends.
pub(crate) async fn lock(tx: &mut TenantTx, file_id: Uuid) -> Result<Option<FileRow>, AppError> {
    let tenant = tenant_of(tx);
    sqlx::query_as(LOCK_FILE)
        .bind(tenant)
        .bind(file_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("lock file"))
}

/// One file that was not removed.
pub(crate) async fn find(tx: &mut TenantTx, file_id: Uuid) -> Result<FileRow, AppError> {
    let tenant = tenant_of(tx);
    let row: Option<FileRow> = sqlx::query_as(FIND_FILE)
        .bind(tenant)
        .bind(file_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read file"))?;
    row.ok_or_else(AppError::not_found)
}

/// The files of one record that were not removed, oldest first.
pub(crate) async fn of_record(
    tx: &mut TenantTx,
    owner_type: &str,
    owner_id: Uuid,
) -> Result<Vec<FileRow>, AppError> {
    let tenant = tenant_of(tx);
    sqlx::query_as(FILES_OF_RECORD)
        .bind(tenant)
        .bind(owner_type)
        .bind(owner_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("list files"))
}

/// Marks a locked file removed and ends its links. The bytes go later (sweep job).
pub(crate) async fn mark_removed(
    tx: &mut TenantTx,
    file_id: Uuid,
    removed_by: Option<Uuid>,
) -> Result<(), AppError> {
    let tenant = tenant_of(tx);
    sqlx::query(
        "UPDATE files SET status = 'REMOVED', removed_at = now(), removed_by_membership_id = $3 \
         WHERE tenant_id = $1 AND id = $2 AND status <> 'REMOVED'",
    )
    .bind(tenant)
    .bind(file_id)
    .bind(removed_by)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("remove file"))?;
    sqlx::query("DELETE FROM file_links WHERE tenant_id = $1 AND file_id = $2")
        .bind(tenant)
        .bind(file_id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("remove file links"))?;
    Ok(())
}

pub(crate) async fn record_event(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    action: Action,
    file_id: Uuid,
    before: Option<Value>,
    after: Option<Value>,
) -> Result<(), AppError> {
    let event = AuditEvent {
        action,
        entity_type: "file",
        entity_id: Some(file_id),
        before,
        after,
    };
    audit::record(tx, actor, meta, event).await.map(|_| ())
}

pub(crate) async fn enqueue_scan(tx: &mut TenantTx, file_id: Uuid) -> Result<(), AppError> {
    let job = NewJob::new(SCAN_JOB, json!({ "file_id": file_id })).retry(Retry::UpTo(ATTEMPTS));
    enqueue(tx, job).await?;
    Ok(())
}

pub(crate) async fn enqueue_sweep(
    tx: &mut TenantTx,
    file_id: Uuid,
    run_at: Option<DateTime<Utc>>,
) -> Result<(), AppError> {
    let mut job =
        NewJob::new(SWEEP_JOB, json!({ "file_id": file_id })).retry(Retry::UpTo(ATTEMPTS));
    if let Some(run_at) = run_at {
        job = job.run_at(run_at);
    }
    enqueue(tx, job).await?;
    Ok(())
}
