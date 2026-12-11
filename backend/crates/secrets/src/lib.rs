//! Layer 1 `secrets` (architecture/module-boundaries.md): per-tenant envelope encryption
//! (ADR-0013 points 1–6, T-0040 AC-K1..K5, card T-0109).
//!
//! - Every tenant has data keys (DEKs) per [`KeyPurpose`], stored only WRAPPED by a key-encryption
//!   key ([`Kek`]: AWS KMS in staging/production, [`LocalKek`] in local/test) in `tenant_data_keys`.
//! - [`Keyring::seal_field`] / [`Keyring::open_field`] — AES-256-GCM with AAD = tenant + table +
//!   column + row binding + key version ([`FieldRef`]): a value moved to another tenant, column or
//!   row does not decrypt.
//! - [`Keyring::blind_index`] — HMAC-SHA256 search key under a SEPARATE per-tenant key.
//! - [`Keyring::rotate`] — new active version; old versions keep opening old data.
//! - [`Keyring::shred_tenant`] — crypto-shred: destroys every key version of the tenant.
//! - `impl audit::pii::PiiCipher for Keyring` — the encryption hook of the audit crate (PII
//!   before/after values).
//!
//! Plaintext keys live only in memory ([`DataKey`]: zeroized on drop, redacted in `Debug`).
//! Nothing in this crate logs a key, a plaintext or a ciphertext.

mod audit_pii;
#[cfg(feature = "aws-kms")]
pub mod aws;
pub mod cipher;
pub mod kek;
pub mod key;
mod keyring;

use kernel::AppError;

pub use cipher::{ColumnRef, FieldRef};
pub use kek::{Kek, KekError, KekKind, KekNotAllowed, LocalKek, check_kek_allowed};
pub use key::{DataKey, KeyPurpose};
pub use keyring::{BlindIndex, KEY_CREATE, KEY_DESTROY, KEY_ROTATE, Keyring, KeyringConfig};

#[derive(Debug, thiserror::Error)]
pub enum SecretsError {
    /// The tenant's key (version) was destroyed: the data is gone for good.
    #[error("the tenant's data key was destroyed")]
    Shredded,
    /// The ciphertext is malformed, tampered with, or belongs to another tenant / column / row.
    #[error("the ciphertext was rejected")]
    Rejected,
    /// The stored key was wrapped by a different key-encryption key (configuration error).
    #[error("the data key was wrapped by another key-encryption key")]
    ForeignKek,
    #[error(transparent)]
    Kek(#[from] KekError),
    /// The active key kept changing under concurrent rotations; the caller may retry.
    #[error("the data key changed concurrently")]
    Busy,
    #[error("the audit row could not be written")]
    Audit,
    #[error("the system random generator failed")]
    Random,
    #[error("database error")]
    Db(#[from] db::DbError),
}

impl SecretsError {
    /// A stable code for logs (never contains data).
    pub fn kind(&self) -> &'static str {
        match self {
            SecretsError::Shredded => "shredded",
            SecretsError::Rejected => "rejected",
            SecretsError::ForeignKek => "foreign_kek",
            SecretsError::Kek(KekError::Rejected) => "kek_rejected",
            SecretsError::Kek(KekError::Unavailable) => "kek_unavailable",
            SecretsError::Kek(KekError::Random) | SecretsError::Random => "random",
            SecretsError::Busy => "busy",
            SecretsError::Audit => "audit",
            SecretsError::Db(_) => "db",
        }
    }
}

/// Every secrets failure is a server error for the API: the details stay in the log (kind only).
impl From<SecretsError> for AppError {
    fn from(error: SecretsError) -> Self {
        tracing::error!(kind = error.kind(), "secrets operation failed");
        match error {
            SecretsError::Db(error) => AppError::from(error),
            _ => AppError::internal(),
        }
    }
}
