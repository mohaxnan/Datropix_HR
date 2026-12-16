//! Wire types and limits.

use kernel::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The largest accepted file. A phone photo or a scanned contract fits; the whole file is in
/// memory while it is encrypted, so this also bounds the API's memory. Equal to the CHECK of
/// migration 0040.
pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// Files one record can hold at a time (removed ones do not count).
pub const MAX_FILES_PER_RECORD: i64 = 10;
/// Files one person can have waiting for a request he has not sent yet (T-0208).
pub const MAX_UNSENT_PER_PERSON: i64 = 30;
/// How long a download link works.
pub const LINK_SECONDS: i32 = 60;

/// Where a file is in its life (wire value = DB value).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FileStatus {
    /// Registered; the bytes have not arrived. Send them (again).
    AwaitingUpload,
    /// Received, being checked. Cannot be opened.
    Quarantined,
    /// Checked: can be opened.
    Clean,
    /// Found harmful: never opens, the bytes are deleted.
    Infected,
    /// The check could not decide. Cannot be opened: have it checked again, or remove it and send
    /// another file.
    ScanFailed,
    /// Removed. Never returned by the API.
    Removed,
}

impl FileStatus {
    pub const ALL: [FileStatus; 6] = [
        FileStatus::AwaitingUpload,
        FileStatus::Quarantined,
        FileStatus::Clean,
        FileStatus::Infected,
        FileStatus::ScanFailed,
        FileStatus::Removed,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            FileStatus::AwaitingUpload => "AWAITING_UPLOAD",
            FileStatus::Quarantined => "QUARANTINED",
            FileStatus::Clean => "CLEAN",
            FileStatus::Infected => "INFECTED",
            FileStatus::ScanFailed => "SCAN_FAILED",
            FileStatus::Removed => "REMOVED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|status| status.db_value() == value)
    }
}

/// Registers a file before its bytes are sent.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NewFileInput {
    /// Code of the kind of record the file belongs to; `unsent` while the record does not exist yet
    /// (the paper of a request that is still being written).
    pub owner_type: String,
    /// Id of that record; for `unsent` a new random id of the screen's choice, one per field.
    pub owner_id: Uuid,
    /// 1–200 characters, with the extension of `content_type`.
    pub file_name: String,
    /// `application/pdf`, `image/jpeg` or `image/png`.
    pub content_type: String,
    /// 1 to 10485760 (10 MiB).
    pub size_bytes: i64,
    /// SHA-256 of the bytes, 64 lower-case hex characters.
    pub sha256: String,
}

/// One file of a record (never its content).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FileRecord {
    pub id: Uuid,
    pub owner_type: String,
    pub owner_id: Uuid,
    pub file_name: String,
    pub content_type: String,
    pub size_bytes: i64,
    pub status: FileStatus,
    pub uploaded_by_membership_id: Uuid,
    /// When the bytes arrived; null while they have not.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub uploaded_at: Option<Timestamp>,
    /// The declared SHA-256 (64 hex characters), only while the bytes have not arrived and only for the
    /// person who registered the file: after a lost answer his screen finds this registration again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    pub created_at: Timestamp,
}

/// The files of one record, oldest first (at most 10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FileList {
    pub items: Vec<FileRecord>,
}

/// A download link for the person who asked for it.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FileLink {
    /// Path on this API, `/v1/files/links/{token}`. Only the signed-in person who asked for it can open it.
    pub url: String,
    pub expires_at: Timestamp,
}

// The URL carries the token: never print it.
impl std::fmt::Debug for FileLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileLink")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_value_equals_db_value() {
        for status in FileStatus::ALL {
            assert_eq!(
                serde_json::to_value(status).unwrap(),
                serde_json::json!(status.db_value())
            );
            assert_eq!(FileStatus::from_db(status.db_value()), Some(status));
        }
        assert_eq!(FileStatus::from_db("OPEN"), None);
    }
}
