//! Layer 1 `secrets` (architecture/module-boundaries.md): per-tenant envelope encryption
//! (ADR-0013 points 1–6 and its 2026-12-11 amendment "one KMS key per tenant", T-0040 AC-K1..K5,
//! card T-0109).
//!
//! - Every tenant has its own key-encryption key ([`Kek`]: an AWS KMS key per tenant in
//!   staging/production, a key derived from the [`LocalKek`] dev key in local/test), registered in
//!   `tenant_keks`, and data keys (DEKs) per [`KeyPurpose`], stored only WRAPPED by that KEK in
//!   `tenant_data_keys`.
//! - [`Keyring::seal_field`] / [`Keyring::open_field`] — AES-256-GCM with AAD = tenant + table +
//!   column + row binding + key version ([`FieldRef`]): a value moved to another tenant, column or
//!   row does not decrypt.
//! - [`Keyring::blind_index`] — HMAC-SHA256 search key under a SEPARATE per-tenant key.
//! - [`Keyring::rotate`] — new active version; old versions keep opening old data.
//! - [`Keyring::shred_tenant`] + [`Keyring::schedule_kek_deletion`] — crypto-shred through the one
//!   database door (owner permission check, audited): the live database at once, backups when the
//!   tenant's KMS key is deleted (end of the KMS waiting period).
//! - [`Keyring::put_secret`] / [`Keyring::get_secret`] / [`Keyring::revoke_secret`] — the tenant
//!   secrets store (connector sessions, credentials), audited.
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
mod store;

use kernel::{AppError, ErrorCode};

pub use cipher::{ColumnRef, FieldRef};
pub use kek::{Kek, KekError, KekKind, KekNotAllowed, LocalKek, check_kek_allowed};
pub use key::{DataKey, KeyPurpose};
pub use keyring::{
    BlindIndex, KEY_CREATE, KEY_DESTROY, KEY_ROTATE, Keyring, KeyringConfig, ShredOutcome,
};
pub use store::{MAX_SECRET_LEN, SECRET_PUT, SECRET_READ, SECRET_REVOKE, SecretName};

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
    /// The crypto-shred door refused: the requester is not an active owner of the tenant.
    #[error("the operation is not permitted")]
    Forbidden,
    /// A secret name or value outside the store's rules.
    #[error("invalid secret name or value")]
    Invalid,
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
            SecretsError::Kek(KekError::Disabled) => "kek_disabled",
            SecretsError::Kek(KekError::Unavailable) => "kek_unavailable",
            SecretsError::Kek(KekError::Random) | SecretsError::Random => "random",
            SecretsError::Busy => "busy",
            SecretsError::Forbidden => "forbidden",
            SecretsError::Invalid => "invalid",
            SecretsError::Audit => "audit",
            SecretsError::Db(_) => "db",
        }
    }
}

/// Secrets failures are server errors for the API (details stay in the log, kind only), except a
/// refused shred (403).
impl From<SecretsError> for AppError {
    fn from(error: SecretsError) -> Self {
        tracing::error!(kind = error.kind(), "secrets operation failed");
        match error {
            SecretsError::Db(error) => AppError::from(error),
            SecretsError::Forbidden => {
                AppError::new(ErrorCode::Forbidden, "This action is not permitted.")
            }
            _ => AppError::internal(),
        }
    }
}
