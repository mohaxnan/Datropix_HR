//! Layer 1 module `files` (architecture/module-boundaries.md; card T-0111 part F1, migration 0040):
//! one uploaded file, end to end.
//!
//! - [`config`] — the settings `FILES_S3_*` and `FILES_SCANNER` (pure: the binaries read the
//!   environment and refuse to start on an error);
//! - [`storage`] — the S3-compatible object store (crate `object_store`: protocol, signing, retries);
//! - [`content`] — what is accepted: name, type, size, and the type the bytes really have;
//! - [`owner`] — the port the owning module implements: it decides who may attach, open or remove.
//!   Without an owner registered for a type every access is refused;
//! - [`service`] — register, receive, list, link, open, remove;
//! - [`lifecycle`] — what an owning module calls in its own transaction: take over the files sent
//!   before the record, remove the files of a deleted record, retention, legal hold;
//! - [`scan`] — the scanner port and the test scanner of local work;
//! - [`jobs`] — the worker jobs: check a quarantined file, delete bytes that may go;
//! - [`generated`] — a file the server made itself (a rendered PDF): kept like an upload, never scanned;
//! - [`workbook`] — the gate of an uploaded `.xlsx` that is read in memory and never stored: type, size,
//!   unpacked size, no macros.
//!
//! The bytes pass through the API in both directions and are encrypted with the tenant's own key
//! (T-0109) before they reach storage, so there is no public and no presigned storage address. Why
//! not presigned: README.md.
//!
//! Logs and audit carry ids, codes and sizes only: never a file name, a hash or content.

pub mod config;
pub mod content;
pub mod generated;
pub mod jobs;
pub mod lifecycle;
pub mod model;
pub mod owner;
mod sample_pdf;
pub mod scan;
pub mod service;
pub mod storage;
mod store;
pub mod workbook;

pub use config::{FilesConfig, ReadyConfig, S3Settings, SettingError};
pub use generated::{GENERATED_SCANNER, GeneratedFile, store_generated};
pub use model::{
    FileLink, FileList, FileRecord, FileStatus, MAX_FILE_BYTES, MAX_FILES_PER_RECORD,
    MAX_UNSENT_PER_PERSON, NewFileInput,
};
pub use owner::{FileAction, FileOwner, OwnerFuture, Owners, UNSENT};
pub use scan::{Scanner, ScannerKind, TestScanner, Verdict};
pub use service::{Backend, Files, OpenedFile, PendingUpload};
pub use storage::{Storage, StorageError};

use ::jobs::JobKind;
use kernel::{AppError, ErrorCode, FieldError};

/// Checks one quarantined file.
pub const SCAN_JOB: JobKind = JobKind::from_static("files.file.scan");
/// Closes an abandoned upload, removes a file whose request was never sent, deletes bytes that may go.
pub const SWEEP_JOB: JobKind = JobKind::from_static("files.file.sweep");

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = db::DbError::from(error);
        tracing::error!(
            what,
            sqlstate = error.sqlstate().as_deref().unwrap_or("-"),
            "files: statement failed"
        );
        error.into()
    }
}

/// An error with one machine-readable reason the screens translate.
pub(crate) fn refused(code: ErrorCode, message: &str, field: &str, reason: &str) -> AppError {
    let mut error = AppError::new(code, message);
    error.details = vec![FieldError {
        field: field.to_owned(),
        code: reason.to_owned(),
    }];
    error
}

pub(crate) fn unavailable() -> AppError {
    AppError::new(
        ErrorCode::ServiceUnavailable,
        "File storage is unavailable. Retry later.",
    )
}
