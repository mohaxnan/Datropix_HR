//! Plaintext key material in memory (T-0040 AC-K5): zeroized on drop, never printed.

use std::fmt;

use ring::rand::{SecureRandom, SystemRandom};
use zeroize::Zeroizing;

use crate::SecretsError;

/// Length of every key in this crate: 256 bits.
pub const KEY_LEN: usize = 32;

/// A plaintext 256-bit key (a tenant data key, or the local key-encryption key). No `Clone`, no
/// `Display`; `Debug` prints a placeholder; the bytes are overwritten when the value is dropped.
pub struct DataKey(Zeroizing<[u8; KEY_LEN]>);

impl DataKey {
    /// A fresh random key from the OS CSPRNG.
    pub fn generate() -> Result<Self, SecretsError> {
        let mut bytes = Zeroizing::new([0u8; KEY_LEN]);
        SystemRandom::new()
            .fill(bytes.as_mut())
            .map_err(|_| SecretsError::Random)?;
        Ok(DataKey(bytes))
    }

    /// `None` unless `bytes` is exactly [`KEY_LEN`] long. For key-encryption key implementations
    /// that unwrap a key.
    pub fn from_slice(bytes: &[u8]) -> Option<Self> {
        let mut key = Zeroizing::new([0u8; KEY_LEN]);
        if bytes.len() != KEY_LEN {
            return None;
        }
        key.copy_from_slice(bytes);
        Some(DataKey(key))
    }

    /// The raw key, for a key-encryption key implementation that wraps it. Never log or store it.
    pub fn expose_secret(&self) -> &[u8; KEY_LEN] {
        &self.0
    }
}

impl fmt::Debug for DataKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DataKey([REDACTED])")
    }
}

/// What a tenant key is for. A key is never used for two purposes (T-0040 TM-43, AC-K3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyPurpose {
    /// AES-256-GCM for encrypted columns (`enc`) and audit PII values.
    FieldEncryption,
    /// HMAC-SHA256 for exact-match search columns (`bidx`).
    BlindIndex,
}

impl KeyPurpose {
    pub const ALL: [KeyPurpose; 2] = [KeyPurpose::FieldEncryption, KeyPurpose::BlindIndex];

    /// The `tenant_data_keys.purpose` value.
    pub const fn as_str(self) -> &'static str {
        match self {
            KeyPurpose::FieldEncryption => "field_enc",
            KeyPurpose::BlindIndex => "blind_index",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_prints_a_placeholder_and_keys_are_random() {
        let key = DataKey::generate().unwrap();
        assert_eq!(format!("{key:?}"), "DataKey([REDACTED])");
        assert_ne!(
            key.expose_secret(),
            DataKey::generate().unwrap().expose_secret()
        );
    }

    #[test]
    fn from_slice_checks_the_length() {
        assert!(DataKey::from_slice(&[7u8; KEY_LEN]).is_some());
        assert!(DataKey::from_slice(&[7u8; KEY_LEN - 1]).is_none());
        assert!(DataKey::from_slice(&[7u8; KEY_LEN + 1]).is_none());
    }
}
