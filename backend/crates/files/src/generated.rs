//! A file the server made itself (a rendered payslip PDF, T-0244 S4), kept like an uploaded one: a row of `files`
//! owned by a record of the module that made it, the bytes encrypted with the tenant's own key in the same object
//! store, opened only through the short-lived link of [`crate::Files::create_link`] after the owning module said yes.
//!
//! What differs from an upload: nobody sends bytes, so there is no declaration step and no transfer place; the bytes
//! are checked against the accepted types like an upload (name, type from the content, size); and they never pass the
//! virus scanner, because they never came from outside: the file is CLEAN at once, with the scanner code
//! [`GENERATED_SCANNER`] saying why. The owning module decides who opens it ([`crate::FileOwner`]), exactly as for an
//! uploaded file. Its removal is the owning module's call ([`crate::lifecycle::remove_of_record`]); a file whose
//! record was never written (the module's transaction failed) is closed by the sweep job a day later, bytes included.

use audit::{Actor, RequestMeta};
use chrono::TimeDelta;
use db::{Database, TenantTx};
use kernel::{AppError, TenantContext};
use uuid::Uuid;

use crate::content::{check_bytes, check_declaration, sha256_of};
use crate::model::{FileStatus, NewFileInput};
use crate::service::{ABANDONED_AFTER_HOURS, Backend};
use crate::{query_failed, store, unavailable};

/// The `scanner` of a file the server made: no scan, it never came from outside.
pub const GENERATED_SCANNER: &str = "generated";

/// One file to keep.
#[derive(Clone, Copy)]
pub struct GeneratedFile<'a> {
    /// The owning module's record type (registered as a [`crate::FileOwner`] in the api).
    pub owner_type: &'a str,
    pub owner_id: Uuid,
    /// 1-200 characters, with the extension of `content_type`.
    pub file_name: &'a str,
    pub content_type: &'a str,
    pub bytes: &'a [u8],
    /// The member it was made for: the file's `uploaded_by`.
    pub made_for_membership_id: Uuid,
}

// Never print a name or content.
impl std::fmt::Debug for GeneratedFile<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GeneratedFile")
            .field("owner_type", &self.owner_type)
            .field("size", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

/// Keeps `file`: the row and its encryption commit first (with the sweep that closes it if no record takes it), then
/// the bytes go to storage, then the file is CLEAN in the transaction returned, which the caller commits with its own
/// record of the file. Returns that transaction and the file's id. 503 when storage does not answer.
pub async fn store_generated(
    backend: &Backend,
    database: &Database,
    tenant: &TenantContext,
    actor: &Actor,
    meta: &RequestMeta,
    file: &GeneratedFile<'_>,
) -> Result<(TenantTx, Uuid), AppError> {
    let sha256 = sha256_of(file.bytes);
    let declared = check_declaration(&NewFileInput {
        owner_type: file.owner_type.to_owned(),
        owner_id: file.owner_id,
        file_name: file.file_name.to_owned(),
        content_type: file.content_type.to_owned(),
        size_bytes: i64::try_from(file.bytes.len()).map_err(|_| crate::content::too_large())?,
        sha256: sha256.iter().map(|byte| format!("{byte:02x}")).collect(),
    })?;
    check_bytes(
        file.bytes,
        declared.size_bytes,
        &declared.sha256,
        declared.content_type,
    )?;

    let mut tx = database.begin_tenant(tenant).await?;
    let tenant_id = store::tenant_of(&tx);
    let file_id: Uuid = sqlx::query_scalar(
        "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
         uploaded_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(tenant_id)
    .bind(file.owner_type)
    .bind(file.owner_id)
    .bind(&declared.file_name)
    .bind(declared.content_type)
    .bind(declared.size_bytes)
    .bind(&declared.sha256)
    .bind(file.made_for_membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("register generated file"))?;
    let row = store::find(&mut tx, file_id).await?;
    let closes_at =
        row.created_at + TimeDelta::hours(i64::from(ABANDONED_AFTER_HOURS)) + TimeDelta::minutes(5);
    store::enqueue_sweep(&mut tx, file_id, Some(closes_at)).await?;
    let sealed = backend.seal(tx, file_id, file.bytes).await?;
    backend
        .storage
        .put(tenant.tenant_id, file_id, sealed)
        .await
        .map_err(|_| unavailable())?;

    let mut tx = database.begin_tenant(tenant).await?;
    // AWAITING_UPLOAD -> QUARANTINED -> CLEAN: the moves of 0040, with the reason for the verdict as its scanner.
    sqlx::query(
        "UPDATE files SET status = 'QUARANTINED', uploaded_at = now() \
         WHERE tenant_id = $1 AND id = $2 AND status = 'AWAITING_UPLOAD'",
    )
    .bind(tenant_id)
    .bind(file_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("store generated file"))?;
    sqlx::query(
        "UPDATE files SET status = 'CLEAN', scanned_at = now(), scanner = $3 \
         WHERE tenant_id = $1 AND id = $2 AND status = 'QUARANTINED'",
    )
    .bind(tenant_id)
    .bind(file_id)
    .bind(GENERATED_SCANNER)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("store generated file"))?;
    store::record_event(
        &mut tx,
        actor,
        meta,
        store::GENERATE,
        file_id,
        None,
        Some(row.facts(FileStatus::Clean)),
    )
    .await?;
    tracing::info!(file_id = %file_id, size = row.size_bytes, "generated file stored");
    Ok((tx, file_id))
}
