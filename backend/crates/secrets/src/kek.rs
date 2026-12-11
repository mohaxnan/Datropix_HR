//! Key-encryption keys (KEK): the envelope around the tenant data keys (ADR-0013 point 1).
//!
//! - [`LocalKek`] — local dev and CI: a random 256-bit key from a file or environment value that the
//!   dev setup creates (never committed). The binary must refuse it in staging and production
//!   ([`check_kek_allowed`]).
//! - `AwsKmsKek` (feature `aws-kms`) — staging and production: AWS KMS Encrypt/Decrypt with an
//!   encryption context (tenant, purpose, version), so a wrapped key only unwraps for its own tenant
//!   and purpose, and CloudTrail shows which tenant a Decrypt was for (T-0040 AC-K4).
//!
//! Every wrap binds tenant + purpose + version, so a wrapped key copied to another tenant's row,
//! purpose or version does not unwrap.

use std::fmt;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::digest;
use ring::rand::{SecureRandom, SystemRandom};
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

use crate::cipher::push_length_prefixed;
use crate::key::{DataKey, KEY_LEN, KeyPurpose};

pub type KekFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, KekError>> + Send + 'a>>;

/// What a wrap is bound to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WrapContext {
    pub tenant_id: Uuid,
    pub purpose: KeyPurpose,
    pub version: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KekError {
    /// The wrapped key does not unwrap under this KEK and context (tampered, moved, or another KEK).
    #[error("the key-encryption key rejected the wrapped key")]
    Rejected,
    /// The KMS could not be reached or refused the call (permissions, throttling).
    #[error("the key-encryption service is unavailable")]
    Unavailable,
    #[error("the system random generator failed")]
    Random,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KekKind {
    Local,
    AwsKms,
}

/// A key-encryption key. Object-safe so the binary can hold an `Arc<dyn Kek>`.
pub trait Kek: Send + Sync {
    /// Stable id stored with every wrapped key (`tenant_data_keys.kek_id`): a key wrapped by another
    /// KEK is reported as such instead of as tampering. Never secret.
    fn id(&self) -> &str;
    fn kind(&self) -> KekKind;
    fn wrap<'a>(&'a self, context: &'a WrapContext, key: &'a DataKey) -> KekFuture<'a, Vec<u8>>;
    fn unwrap<'a>(&'a self, context: &'a WrapContext, wrapped: &'a [u8]) -> KekFuture<'a, DataKey>;
}

/// The binary refuses to start with a KEK not allowed in its environment (ADR-0013 A1.3 guard,
/// kept for the tenant keys): [`LocalKek`] only in `local` and `test`. `app_env` is
/// `runtime::AppEnv::as_str()`; an unknown name is treated as deployed.
pub fn check_kek_allowed(kind: KekKind, app_env: &str) -> Result<(), KekNotAllowed> {
    match (kind, app_env) {
        (KekKind::AwsKms, _) | (KekKind::Local, "local" | "test") => Ok(()),
        (KekKind::Local, _) => Err(KekNotAllowed),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the local key-encryption key is not allowed in this environment")]
pub struct KekNotAllowed;

/// Local dev / CI KEK: AES-256-GCM key wrapping under a 256-bit key held in memory.
/// Wrapped format: `0x01 ‖ nonce (12) ‖ encrypted key (32) ‖ tag (16)` = 61 bytes.
pub struct LocalKek {
    key: DataKey,
    id: String,
}

const LOCAL_FORMAT: u8 = 0x01;
const LOCAL_DOMAIN: &[u8] = b"datropix.kek.local.v1";
const LOCAL_WRAPPED_LEN: usize = 1 + NONCE_LEN + KEY_LEN + 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LocalKekError {
    /// Not standard base64 of exactly 32 bytes (the message never contains the input).
    #[error("the local key-encryption key must be base64 of 32 random bytes")]
    Malformed,
    #[error("the local key-encryption key file cannot be read")]
    Unreadable,
    #[error("the system random generator failed")]
    Random,
}

impl LocalKek {
    /// From standard base64 of 32 bytes (surrounding whitespace ignored).
    pub fn from_base64(text: &str) -> Result<Self, LocalKekError> {
        let bytes = Zeroizing::new(
            STANDARD
                .decode(text.trim())
                .map_err(|_| LocalKekError::Malformed)?,
        );
        let key = DataKey::from_slice(&bytes).ok_or(LocalKekError::Malformed)?;
        Ok(Self::from_key(key))
    }

    /// From a file holding the base64 text (the dev setup writes it outside the repository).
    pub fn from_key_file(path: &Path) -> Result<Self, LocalKekError> {
        let text =
            Zeroizing::new(std::fs::read_to_string(path).map_err(|_| LocalKekError::Unreadable)?);
        Self::from_base64(&text)
    }

    /// A new random key as base64, for the dev setup to store. Never log it.
    pub fn generate_base64() -> Result<Zeroizing<String>, LocalKekError> {
        let key = DataKey::generate().map_err(|_| LocalKekError::Random)?;
        Ok(Zeroizing::new(STANDARD.encode(key.expose_secret())))
    }

    /// A fixed, PUBLIC, synthetic key for tests only (`seed` tells test KEKs apart).
    #[cfg(feature = "test-util")]
    pub fn for_tests(seed: u8) -> Self {
        Self::from_key(DataKey::from_slice(&[seed; KEY_LEN]).unwrap_or_else(|| unreachable!()))
    }

    fn from_key(key: DataKey) -> Self {
        // A short fingerprint of the key (SHA-256 with a domain label), so a different dev key is
        // reported as "another KEK" rather than as tampering. It reveals nothing about the key.
        let digest = digest::digest(
            &digest::SHA256,
            &[b"datropix.kek.local.id".as_slice(), key.expose_secret()].concat(),
        );
        let id = digest.as_ref()[..8]
            .iter()
            .fold(String::from("local:"), |mut id, byte| {
                id.push_str(&format!("{byte:02x}"));
                id
            });
        LocalKek { key, id }
    }

    fn aead(&self) -> Result<LessSafeKey, KekError> {
        UnboundKey::new(&AES_256_GCM, self.key.expose_secret())
            .map(LessSafeKey::new)
            .map_err(|_| KekError::Rejected)
    }
}

fn local_aad(context: &WrapContext) -> Vec<u8> {
    let mut aad = Vec::with_capacity(64);
    aad.extend_from_slice(LOCAL_DOMAIN);
    aad.extend_from_slice(context.tenant_id.as_bytes());
    push_length_prefixed(&mut aad, context.purpose.as_str().as_bytes());
    aad.extend_from_slice(&context.version.to_be_bytes());
    aad
}

impl fmt::Debug for LocalKek {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalKek")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl Kek for LocalKek {
    fn id(&self) -> &str {
        &self.id
    }

    fn kind(&self) -> KekKind {
        KekKind::Local
    }

    fn wrap<'a>(&'a self, context: &'a WrapContext, key: &'a DataKey) -> KekFuture<'a, Vec<u8>> {
        Box::pin(async move {
            let mut nonce = [0u8; NONCE_LEN];
            SystemRandom::new()
                .fill(&mut nonce)
                .map_err(|_| KekError::Random)?;
            let aead = self.aead()?;
            // Encrypted in place: after a successful seal `body` holds no plaintext.
            let mut body = key.expose_secret().to_vec();
            if aead
                .seal_in_place_append_tag(
                    Nonce::assume_unique_for_key(nonce),
                    Aad::from(local_aad(context)),
                    &mut body,
                )
                .is_err()
            {
                body.zeroize();
                return Err(KekError::Rejected);
            }
            let mut out = Vec::with_capacity(LOCAL_WRAPPED_LEN);
            out.push(LOCAL_FORMAT);
            out.extend_from_slice(&nonce);
            out.extend_from_slice(&body);
            Ok(out)
        })
    }

    fn unwrap<'a>(&'a self, context: &'a WrapContext, wrapped: &'a [u8]) -> KekFuture<'a, DataKey> {
        Box::pin(async move {
            if wrapped.len() != LOCAL_WRAPPED_LEN || wrapped[0] != LOCAL_FORMAT {
                return Err(KekError::Rejected);
            }
            let mut nonce = [0u8; NONCE_LEN];
            nonce.copy_from_slice(&wrapped[1..1 + NONCE_LEN]);
            let mut body = Zeroizing::new(wrapped[1 + NONCE_LEN..].to_vec());
            let key = self
                .aead()?
                .open_in_place(
                    Nonce::assume_unique_for_key(nonce),
                    Aad::from(local_aad(context)),
                    &mut body,
                )
                .map_err(|_| KekError::Rejected)?;
            DataKey::from_slice(key).ok_or(KekError::Rejected)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> WrapContext {
        WrapContext {
            tenant_id: Uuid::now_v7(),
            purpose: KeyPurpose::FieldEncryption,
            version: 1,
        }
    }

    #[tokio::test]
    async fn wrap_unwrap_and_bound_to_the_context() {
        let kek = LocalKek::from_base64(&LocalKek::generate_base64().unwrap()).unwrap();
        let key = DataKey::generate().unwrap();
        let context = context();
        let wrapped = kek.wrap(&context, &key).await.unwrap();
        assert_eq!(wrapped.len(), LOCAL_WRAPPED_LEN);
        assert!(
            !wrapped
                .windows(KEY_LEN)
                .any(|window| window == key.expose_secret())
        );
        let unwrapped = kek.unwrap(&context, &wrapped).await.unwrap();
        assert_eq!(unwrapped.expose_secret(), key.expose_secret());

        for other in [
            WrapContext {
                tenant_id: Uuid::now_v7(),
                ..context
            },
            WrapContext {
                purpose: KeyPurpose::BlindIndex,
                ..context
            },
            WrapContext {
                version: 2,
                ..context
            },
        ] {
            assert_eq!(
                kek.unwrap(&other, &wrapped).await.unwrap_err(),
                KekError::Rejected
            );
        }
        let other_kek = LocalKek::from_base64(&LocalKek::generate_base64().unwrap()).unwrap();
        assert_ne!(other_kek.id(), kek.id());
        assert_eq!(
            other_kek.unwrap(&context, &wrapped).await.unwrap_err(),
            KekError::Rejected
        );
    }

    #[test]
    fn malformed_keys_are_refused_without_echoing_them() {
        for bad in ["", "not base64!", "AAAA", &STANDARD.encode([1u8; 31])] {
            let error = LocalKek::from_base64(bad).unwrap_err();
            assert_eq!(error, LocalKekError::Malformed);
        }
        assert_eq!(
            LocalKek::from_key_file(Path::new("does-not-exist.key")).unwrap_err(),
            LocalKekError::Unreadable
        );
    }

    #[test]
    fn debug_shows_the_id_only() {
        let text = LocalKek::generate_base64().unwrap();
        let kek = LocalKek::from_base64(&format!("  {}\n", text.as_str())).unwrap();
        let printed = format!("{kek:?}");
        assert!(printed.contains(kek.id()));
        assert!(!printed.contains(text.as_str()));
        assert!(kek.id().starts_with("local:") && kek.id().len() == 6 + 16);
    }

    #[test]
    fn the_local_kek_is_refused_when_deployed() {
        assert!(check_kek_allowed(KekKind::Local, "local").is_ok());
        assert!(check_kek_allowed(KekKind::Local, "test").is_ok());
        for deployed in ["staging", "production", "anything-else"] {
            assert_eq!(
                check_kek_allowed(KekKind::Local, deployed),
                Err(KekNotAllowed)
            );
            assert!(check_kek_allowed(KekKind::AwsKms, deployed).is_ok());
        }
    }
}
