//! What the API does with files. Two rules hold everywhere: the owning module answers first
//! ([`crate::owner`]), and no database connection is held while storage is asked (a slow storage
//! must not use up the pool and stop the rest of the API).

use std::sync::Arc;
use std::time::Duration;

use access::Caller;
use audit::{Actor, RequestMeta};
use chrono::{DateTime, TimeDelta, Utc};
use db::{Database, TenantTx};
use kernel::{AppError, ErrorCode};
use ring::rand::{SecureRandom, SystemRandom};
use secrets::{FieldRef, Keyring};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

use crate::content::{check_bytes, check_declaration, sha256_of};
use crate::model::{
    FileLink, FileList, FileRecord, FileStatus, LINK_SECONDS, MAX_FILES_PER_RECORD,
    MAX_UNSENT_PER_PERSON, NewFileInput,
};
use crate::owner::{FileAction, Owners, UNSENT};
use crate::storage::{Storage, StorageError};
use crate::store::{self, FileRow};
use crate::{query_failed, refused, unavailable};

/// Transfers at the same time in one process: each one holds a whole file in memory, twice while
/// it is encrypted. More callers wait [`TRANSFER_WAIT`], then get 503.
const MAX_TRANSFERS: usize = 8;
const TRANSFER_WAIT: Duration = Duration::from_secs(10);
/// An upload that was registered and never finished is closed after this time, and so is a file that
/// no record took.
pub(crate) const ABANDONED_AFTER_HOURS: i32 = 24;

/// What files need to work; built by the binaries when everything is set.
#[derive(Clone)]
pub struct Backend {
    pub storage: Storage,
    pub keyring: Arc<Keyring>,
}

impl Backend {
    /// Encrypts with the tenant's own key and commits at once: the key row stays locked until the
    /// commit, so nothing slow may follow in this transaction.
    pub(crate) async fn seal(
        &self,
        mut tx: TenantTx,
        file_id: Uuid,
        bytes: &[u8],
    ) -> Result<Vec<u8>, AppError> {
        let sealed = self
            .keyring
            .seal_field(&mut tx, sealed_field(&file_id), bytes)
            .await?;
        tx.commit().await?;
        Ok(sealed)
    }

    /// Decrypts and compares with the declared SHA-256.
    pub(crate) async fn unseal(
        &self,
        tx: &mut TenantTx,
        row: &FileRow,
        sealed: &[u8],
    ) -> Result<Vec<u8>, AppError> {
        let mut bytes = self
            .keyring
            .open_field(tx, sealed_field(&row.id), sealed)
            .await?;
        if sha256_of(&bytes) != row.sha256 {
            tracing::error!(file_id = %row.id, "a stored file does not match its checksum");
            return Err(AppError::internal());
        }
        Ok(std::mem::take(&mut *bytes))
    }
}

/// The encryption binds the bytes to this table, column and file.
fn sealed_field(file_id: &Uuid) -> FieldRef<'_> {
    FieldRef {
        table: "files",
        column: "content",
        row: file_id.as_bytes(),
    }
}

/// The file service of the API.
#[derive(Clone)]
pub struct Files {
    database: Database,
    owners: Owners,
    backend: Option<Backend>,
    transfers: Arc<Semaphore>,
}

/// An upload that may proceed: the caller reads at most [`PendingUpload::size`] bytes and calls
/// [`Files::finish_upload`]. Holds one of the transfer places.
#[derive(Debug)]
pub struct PendingUpload {
    file_id: Uuid,
    owner_type: String,
    owner_id: Uuid,
    size_bytes: i64,
    content_type: String,
    sha256: Vec<u8>,
    _place: OwnedSemaphorePermit,
}

impl PendingUpload {
    /// The declared size (1 byte to 10 MiB).
    pub fn size(&self) -> usize {
        usize::try_from(self.size_bytes).unwrap_or(0)
    }
}

/// A checked file, decrypted, for the person who holds the link.
#[derive(Clone, PartialEq, Eq)]
pub struct OpenedFile {
    pub file_name: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

// Never print a name or content.
impl std::fmt::Debug for OpenedFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenedFile")
            .field("size", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

impl Files {
    /// `backend: None` = files are not set up here: every call answers 503.
    pub fn new(database: Database, owners: Owners, backend: Option<Backend>) -> Self {
        Files {
            database,
            owners,
            backend,
            transfers: Arc::new(Semaphore::new(MAX_TRANSFERS)),
        }
    }

    fn backend(&self) -> Result<&Backend, AppError> {
        self.backend.as_ref().ok_or_else(unavailable)
    }

    async fn place(&self) -> Result<OwnedSemaphorePermit, AppError> {
        match tokio::time::timeout(TRANSFER_WAIT, self.transfers.clone().acquire_owned()).await {
            Ok(Ok(place)) => Ok(place),
            _ => Err(unavailable()),
        }
    }

    async fn begin(&self, caller: &Caller<'_>) -> Result<TenantTx, AppError> {
        Ok(self.database.begin_tenant(&caller.principal.tenant).await?)
    }

    /// Step 1: name, type, size and hash. No byte is sent before these are accepted.
    pub async fn register(
        &self,
        caller: &Caller<'_>,
        meta: &RequestMeta,
        input: &NewFileInput,
    ) -> Result<FileRecord, AppError> {
        self.backend()?;
        let declared = check_declaration(input)?;
        let (owner_type, owner_id) = (input.owner_type.as_str(), input.owner_id);
        let mut tx = self.begin(caller).await?;
        self.owners
            .authorize(&mut tx, caller, owner_type, owner_id, FileAction::Attach)
            .await?;
        let tenant = store::tenant_of(&tx);
        let unsent = owner_type == UNSENT;
        let me = caller.principal.membership_id;
        // Two registrations for one record wait for each other, so the limit holds; before there is
        // a record, those of one person do.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text || $2::text, 0))")
            .bind(tenant)
            .bind(if unsent { me } else { owner_id })
            .execute(&mut *tx)
            .await
            .map_err(query_failed("lock record files"))?;
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM files WHERE tenant_id = $1 AND owner_type = $2 AND owner_id = $3 \
             AND status <> 'REMOVED' AND ($4::uuid IS NULL OR uploaded_by_membership_id = $4)",
        )
        .bind(tenant)
        .bind(owner_type)
        .bind(owner_id)
        .bind(unsent.then_some(me))
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("count files"))?;
        if count >= MAX_FILES_PER_RECORD {
            return Err(refused(
                ErrorCode::Conflict,
                "The record already holds the largest number of files.",
                "owner_id",
                "TOO_MANY_FILES",
            ));
        }
        if unsent {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM files WHERE tenant_id = $1 AND owner_type = $2 \
                 AND uploaded_by_membership_id = $3 AND status NOT IN ('REMOVED', 'INFECTED')",
            )
            .bind(tenant)
            .bind(UNSENT)
            .bind(me)
            .fetch_one(&mut *tx)
            .await
            .map_err(query_failed("count unsent files"))?;
            if waiting >= MAX_UNSENT_PER_PERSON {
                return Err(refused(
                    ErrorCode::Conflict,
                    "Too many files are waiting for a request that was not sent.",
                    "owner_id",
                    "TOO_MANY_UNSENT",
                ));
            }
        }
        let file_id: Uuid = sqlx::query_scalar(
            "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
             uploaded_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
        )
        .bind(tenant)
        .bind(owner_type)
        .bind(owner_id)
        .bind(&declared.file_name)
        .bind(declared.content_type)
        .bind(declared.size_bytes)
        .bind(&declared.sha256)
        .bind(caller.principal.membership_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("register file"))?;
        let row = store::find(&mut tx, file_id).await?;
        // A little after the limit, so that the job finds it passed.
        let closes_at = row.created_at
            + TimeDelta::hours(i64::from(ABANDONED_AFTER_HOURS))
            + TimeDelta::minutes(5);
        store::enqueue_sweep(&mut tx, file_id, Some(closes_at)).await?;
        store::record_event(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            store::REGISTER,
            file_id,
            None,
            Some(row.facts(FileStatus::AwaitingUpload)),
        )
        .await?;
        tx.commit().await?;
        Ok(row.record(caller.principal.membership_id))
    }

    /// Step 2a: may this person send the bytes of this file now? Only who registered it, while it
    /// waits. A lost connection leaves it waiting, so sending again is allowed.
    pub async fn begin_upload(
        &self,
        caller: &Caller<'_>,
        file_id: Uuid,
    ) -> Result<PendingUpload, AppError> {
        self.backend()?;
        let mut tx = self.begin(caller).await?;
        let row = store::find(&mut tx, file_id).await?;
        if row.uploaded_by_membership_id != caller.principal.membership_id {
            return Err(AppError::not_found());
        }
        self.authorize_row(&mut tx, caller, &row, FileAction::Attach)
            .await?;
        tx.commit().await?;
        if row.status() != FileStatus::AwaitingUpload {
            return Err(already_uploaded());
        }
        Ok(PendingUpload {
            file_id,
            owner_type: row.owner_type,
            owner_id: row.owner_id,
            size_bytes: row.size_bytes,
            content_type: row.content_type,
            sha256: row.sha256,
            _place: self.place().await?,
        })
    }

    /// Step 2b: checks the bytes, encrypts them, stores them, and puts the file in quarantine.
    pub async fn finish_upload(
        &self,
        caller: &Caller<'_>,
        meta: &RequestMeta,
        pending: PendingUpload,
        bytes: &[u8],
    ) -> Result<FileRecord, AppError> {
        let backend = self.backend()?;
        check_bytes(
            bytes,
            pending.size_bytes,
            &pending.sha256,
            &pending.content_type,
        )?;
        let tenant = caller.principal.tenant.tenant_id;
        let file_id = pending.file_id;
        let sealed = backend
            .seal(self.begin(caller).await?, file_id, bytes)
            .await?;
        backend
            .storage
            .put(tenant, file_id, sealed)
            .await
            .map_err(|_| unavailable())?;

        let mut tx = self.begin(caller).await?;
        // Again: the record may have been closed or deleted while the bytes were on their way. The
        // owner is asked before the file is locked, in the order every other change uses.
        let allowed = self
            .owners
            .authorize_existing(
                &mut tx,
                caller,
                &pending.owner_type,
                pending.owner_id,
                FileAction::Attach,
            )
            .await;
        let row = store::lock(&mut tx, file_id)
            .await?
            .ok_or_else(AppError::not_found)?;
        match row.status() {
            // Refused: the file keeps waiting, and the sweep job deletes it with its bytes.
            FileStatus::AwaitingUpload => allowed?,
            // Removed while the bytes were on their way: delete them (again).
            FileStatus::Removed => {
                store::enqueue_sweep(&mut tx, file_id, None).await?;
                tx.commit().await?;
                return Err(AppError::not_found());
            }
            // A second, equal upload of the same file won; the bytes are the same by checksum.
            _ => return Err(already_uploaded()),
        }
        sqlx::query(
            "UPDATE files SET status = 'QUARANTINED', uploaded_at = now() WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant.as_uuid())
        .bind(file_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("quarantine file"))?;
        store::enqueue_scan(&mut tx, file_id).await?;
        store::record_event(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            store::UPLOAD,
            file_id,
            Some(row.facts(FileStatus::AwaitingUpload)),
            Some(row.facts(FileStatus::Quarantined)),
        )
        .await?;
        let stored = store::find(&mut tx, file_id).await?;
        tx.commit().await?;
        tracing::info!(file_id = %file_id, size = row.size_bytes, "file received");
        Ok(stored.record(caller.principal.membership_id))
    }

    /// The files of one record. Files without a record yet: the caller's own only.
    pub async fn list(
        &self,
        caller: &Caller<'_>,
        owner_type: &str,
        owner_id: Uuid,
    ) -> Result<FileList, AppError> {
        self.backend()?;
        let mut tx = self.begin(caller).await?;
        self.owners
            .authorize(&mut tx, caller, owner_type, owner_id, FileAction::Open)
            .await?;
        let rows = store::of_record(&mut tx, owner_type, owner_id).await?;
        tx.commit().await?;
        Ok(FileList {
            items: rows
                .iter()
                .filter(|row| seen_by_kind(row, caller))
                .map(|row| row.record(caller.principal.membership_id))
                .collect(),
        })
    }

    /// One file (a screen asks again while it is being checked).
    pub async fn get(&self, caller: &Caller<'_>, file_id: Uuid) -> Result<FileRecord, AppError> {
        self.backend()?;
        let mut tx = self.begin(caller).await?;
        let row = store::find(&mut tx, file_id).await?;
        self.authorize_row(&mut tx, caller, &row, FileAction::Open)
            .await?;
        tx.commit().await?;
        Ok(row.record(caller.principal.membership_id))
    }

    /// A download link for this person and this file, for [`LINK_SECONDS`].
    pub async fn create_link(
        &self,
        caller: &Caller<'_>,
        file_id: Uuid,
    ) -> Result<FileLink, AppError> {
        self.link(caller, file_id, None).await
    }

    /// [`Self::create_link`] for a caller who may open only the files of one kind of record
    /// (`owner_type`; a new hire: his papers, T-0264). Any other file is not found, before its
    /// owning module is asked; the owning module of that kind still decides.
    pub async fn create_link_of(
        &self,
        caller: &Caller<'_>,
        file_id: Uuid,
        owner_type: &str,
    ) -> Result<FileLink, AppError> {
        self.link(caller, file_id, Some(owner_type)).await
    }

    async fn link(
        &self,
        caller: &Caller<'_>,
        file_id: Uuid,
        only: Option<&str>,
    ) -> Result<FileLink, AppError> {
        self.backend()?;
        let mut tx = self.begin(caller).await?;
        let row = store::find(&mut tx, file_id).await?;
        if !of_kind(&row, only) {
            return Err(AppError::not_found());
        }
        self.authorize_row(&mut tx, caller, &row, FileAction::Open)
            .await?;
        let closed = match row.status() {
            FileStatus::Clean => None,
            FileStatus::AwaitingUpload => Some("NOT_UPLOADED"),
            FileStatus::Quarantined => Some("BEING_CHECKED"),
            FileStatus::Infected => Some("HARMFUL"),
            FileStatus::ScanFailed => Some("CHECK_FAILED"),
            FileStatus::Removed => return Err(AppError::not_found()),
        };
        if let Some(reason) = closed {
            return Err(refused(
                ErrorCode::Conflict,
                "The file cannot be opened in its present state.",
                "status",
                reason,
            ));
        }
        let token = new_token()?;
        let tenant = store::tenant_of(&tx);
        let expires_at: DateTime<Utc> = sqlx::query_scalar(
            "INSERT INTO file_links (tenant_id, file_id, membership_id, token_hash, expires_at) \
             VALUES ($1, $2, $3, $4, now() + make_interval(secs => $5)) RETURNING expires_at",
        )
        .bind(tenant)
        .bind(file_id)
        .bind(caller.principal.membership_id)
        .bind(sha256_of(token.as_bytes()))
        .bind(f64::from(LINK_SECONDS))
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("create file link"))?;
        tx.commit().await?;
        Ok(FileLink {
            url: format!("/v1/files/links/{token}"),
            expires_at: expires_at.into(),
        })
    }

    /// Opens a link. Another person, another company, an expired link and an unknown one all look
    /// the same: not found. The owning module is asked again, so a right that was taken away in
    /// the meantime counts.
    pub async fn open_link(
        &self,
        caller: &Caller<'_>,
        meta: &RequestMeta,
        token: &str,
    ) -> Result<OpenedFile, AppError> {
        self.open(caller, meta, token, None).await
    }

    /// [`Self::open_link`] for a caller who may open only the files of one kind of record (see
    /// [`Self::create_link_of`]).
    pub async fn open_link_of(
        &self,
        caller: &Caller<'_>,
        meta: &RequestMeta,
        token: &str,
        owner_type: &str,
    ) -> Result<OpenedFile, AppError> {
        self.open(caller, meta, token, Some(owner_type)).await
    }

    async fn open(
        &self,
        caller: &Caller<'_>,
        meta: &RequestMeta,
        token: &str,
        only: Option<&str>,
    ) -> Result<OpenedFile, AppError> {
        let backend = self.backend()?;
        let mut tx = self.begin(caller).await?;
        let tenant = store::tenant_of(&tx);
        let file_id: Option<Uuid> = sqlx::query_scalar(
            "SELECT file_id FROM file_links WHERE tenant_id = $1 AND token_hash = $2 AND membership_id = $3 \
             AND expires_at > now()",
        )
        .bind(tenant)
        .bind(sha256_of(token.as_bytes()))
        .bind(caller.principal.membership_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(query_failed("read file link"))?;
        let file_id = file_id.ok_or_else(AppError::not_found)?;
        self.openable(&mut tx, caller, file_id, only).await?;
        tx.commit().await?;

        let _place = self.place().await?;
        let sealed = backend
            .storage
            .get(caller.principal.tenant.tenant_id, file_id)
            .await
            .map_err(|error| {
                if error == StorageError::NotFound {
                    tracing::error!(file_id = %file_id, "the stored bytes of a file are missing");
                }
                unavailable()
            })?;

        let mut tx = self.begin(caller).await?;
        // Again: it may have been removed while storage answered.
        let row = self.openable(&mut tx, caller, file_id, only).await?;
        let bytes = backend.unseal(&mut tx, &row, &sealed).await?;
        store::record_event(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            store::OPEN,
            file_id,
            None,
            Some(row.facts(FileStatus::Clean)),
        )
        .await?;
        tx.commit().await?;
        Ok(OpenedFile {
            file_name: row.file_name,
            content_type: row.content_type,
            bytes,
        })
    }

    /// Has a file checked again whose check could not be done, for example while the scanner was down
    /// (T-0222). The owning module decides who may ask ([`FileAction::CheckAgain`]). The file stays closed: it goes back to quarantine and
    /// only the scanner opens it. Pressed again while it is checked, or after it passed: the file as it
    /// is. A harmful file is never checked again.
    pub async fn check_again(
        &self,
        caller: &Caller<'_>,
        meta: &RequestMeta,
        file_id: Uuid,
    ) -> Result<FileRecord, AppError> {
        self.backend()?;
        let mut tx = self.begin(caller).await?;
        let found = store::find(&mut tx, file_id).await?;
        // As in `remove`: who may not see it learns nothing, who may see it gets the module's answer.
        self.authorize_row(&mut tx, caller, &found, FileAction::Open)
            .await?;
        self.owners
            .authorize(
                &mut tx,
                caller,
                &found.owner_type,
                found.owner_id,
                FileAction::CheckAgain,
            )
            .await?;
        let row = store::lock(&mut tx, file_id)
            .await?
            .ok_or_else(AppError::not_found)?;
        let viewer = caller.principal.membership_id;
        let closed = match row.status() {
            FileStatus::ScanFailed => None,
            FileStatus::Quarantined | FileStatus::Clean => {
                tx.commit().await?;
                return Ok(row.record(viewer));
            }
            FileStatus::AwaitingUpload => Some("NOT_UPLOADED"),
            FileStatus::Infected => Some("HARMFUL"),
            FileStatus::Removed => return Err(AppError::not_found()),
        };
        if let Some(reason) = closed {
            return Err(refused(
                ErrorCode::Conflict,
                "The file cannot be checked again in its present state.",
                "status",
                reason,
            ));
        }
        // By name: `status()` also answers ScanFailed for a value this version does not know.
        let tenant = store::tenant_of(&tx);
        let moved = sqlx::query(
            "UPDATE files SET status = 'QUARANTINED' WHERE tenant_id = $1 AND id = $2 AND status = 'SCAN_FAILED'",
        )
        .bind(tenant)
        .bind(file_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("check file again"))?;
        if moved.rows_affected() != 1 {
            return Err(AppError::internal());
        }
        store::enqueue_scan(&mut tx, file_id).await?;
        store::record_event(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            store::CHECK_AGAIN,
            file_id,
            Some(row.facts(FileStatus::ScanFailed)),
            Some(row.facts(FileStatus::Quarantined)),
        )
        .await?;
        let waiting = store::find(&mut tx, file_id).await?;
        tx.commit().await?;
        tracing::info!(file_id = %file_id, "file is checked again");
        Ok(waiting.record(viewer))
    }

    /// Removes a file: gone from every answer at once; the bytes follow when nothing holds them.
    pub async fn remove(
        &self,
        caller: &Caller<'_>,
        meta: &RequestMeta,
        file_id: Uuid,
    ) -> Result<(), AppError> {
        self.backend()?;
        let mut tx = self.begin(caller).await?;
        let found = store::find(&mut tx, file_id).await?;
        // Who may not even see it learns nothing; who may see it gets the module's own answer
        // (not allowed, or a locked month).
        self.authorize_row(&mut tx, caller, &found, FileAction::Open)
            .await?;
        self.owners
            .authorize(
                &mut tx,
                caller,
                &found.owner_type,
                found.owner_id,
                FileAction::Remove,
            )
            .await?;
        let row = store::lock(&mut tx, file_id)
            .await?
            .filter(|row| row.status() != FileStatus::Removed)
            .ok_or_else(AppError::not_found)?;
        if row.legal_hold {
            return Err(refused(
                ErrorCode::Conflict,
                "The file is under a legal hold.",
                "file",
                "LEGAL_HOLD",
            ));
        }
        store::mark_removed(&mut tx, file_id, Some(caller.principal.membership_id)).await?;
        store::enqueue_sweep(&mut tx, file_id, None).await?;
        store::record_event(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            store::REMOVE,
            file_id,
            Some(row.facts(row.status())),
            Some(row.facts(FileStatus::Removed)),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn openable(
        &self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        file_id: Uuid,
        only: Option<&str>,
    ) -> Result<FileRow, AppError> {
        let row = store::find(tx, file_id).await?;
        if !of_kind(&row, only) {
            return Err(AppError::not_found());
        }
        self.authorize_row(tx, caller, &row, FileAction::Open)
            .await?;
        if row.status() != FileStatus::Clean {
            return Err(AppError::not_found());
        }
        Ok(row)
    }

    async fn authorize_row(
        &self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        row: &FileRow,
        action: FileAction,
    ) -> Result<(), AppError> {
        if !seen_by_kind(row, caller) {
            return Err(AppError::not_found());
        }
        self.owners
            .authorize_existing(tx, caller, &row.owner_type, row.owner_id, action)
            .await
    }
}

/// Whether the file belongs to the one kind of record the caller may reach (`None`: any kind).
fn of_kind(row: &FileRow, only: Option<&str>) -> bool {
    only.is_none_or(|owner_type| row.owner_type == owner_type)
}

/// A file without a record is seen only by the person who sent it, whoever else may open the record
/// later. For every other file the owning module decides.
fn seen_by_kind(row: &FileRow, caller: &Caller<'_>) -> bool {
    !row.is_unsent() || row.uploaded_by_membership_id == caller.principal.membership_id
}

fn already_uploaded() -> AppError {
    refused(
        ErrorCode::Conflict,
        "The content of this file has already arrived.",
        "status",
        "ALREADY_UPLOADED",
    )
}

/// 256 random bits as hex.
fn new_token() -> Result<String, AppError> {
    let mut bytes = [0_u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| AppError::internal())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_long_and_never_repeat() {
        let (a, b) = (new_token().unwrap(), new_token().unwrap());
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
    }

    #[test]
    fn nothing_personal_is_printed() {
        let opened = OpenedFile {
            file_name: "synthetic-name.pdf".into(),
            content_type: "application/pdf".into(),
            bytes: b"synthetic-content".to_vec(),
        };
        let link = FileLink {
            url: "/v1/files/links/synthetic-token".into(),
            expires_at: DateTime::<Utc>::UNIX_EPOCH.into(),
        };
        let text = format!("{opened:?} {link:?}");
        assert!(!text.contains("synthetic"), "{text}");
    }
}
