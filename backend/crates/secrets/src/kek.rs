//! Key-encryption keys (KEK): the envelope around the tenant data keys (ADR-0013 point 1 and its
//! 2026-12-11 amendment: **one KMS key per tenant**).
//!
//! Every tenant has its own KEK, named by a `kek_ref` (stored in `tenant_keks`, migration 0014):
//! - created when the tenant gets its first key (or at tenant creation, [`crate::Keyring::provision_tenant`]);
//! - scheduled for deletion after a crypto-shred: once the KMS waiting period ends, the wrapped data
//!   keys in every database BACKUP are unreadable too, because only that tenant key unwraps them.
//!
//! Providers:
//! - [`LocalKek`] — local dev and CI: tenant KEKs derived from one random 256-bit dev key (file or
//!   environment value that the dev setup creates, never committed). It cannot really destroy a
//!   tenant key; the binaries refuse it in staging and production ([`check_kek_allowed`]).
//! - `AwsKmsKek` (feature `aws-kms`) — staging and production: one AWS KMS key per tenant, Encrypt /
//!   Decrypt with an encryption context (tenant, purpose, version), ScheduleKeyDeletion on shred
//!   (T-0040 AC-K4).
//!
//! Every wrap also binds tenant + purpose + version, so a wrapped key copied to another tenant's
//! row, purpose or version does not unwrap.

use std::collections::HashSet;
use std::fmt;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Mutex, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use ring::{digest, hmac};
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
    /// The tenant's KEK is disabled, scheduled for deletion or deleted (after a crypto-shred).
    #[error("the tenant's key-encryption key is no longer usable")]
    Disabled,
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

/// The KEK provider. Object-safe so the binary can hold an `Arc<dyn Kek>`.
pub trait Kek: Send + Sync {
    /// Stable id of the provider (the local key's fingerprint, or the KMS alias prefix). Never secret.
    fn id(&self) -> &str;
    fn kind(&self) -> KekKind;
    /// Whether `kek_ref` names a tenant KEK of THIS provider (otherwise the keyring reports a
    /// configuration error instead of tampering).
    fn owns(&self, kek_ref: &str) -> bool;
    /// Creates (or finds, idempotently) the KEK of `tenant_id` and returns its reference.
    fn create_tenant_kek(&self, tenant_id: Uuid) -> KekFuture<'_, String>;
    /// Schedules the deletion of a tenant KEK (crypto-shred). From now on it cannot be used; it is
    /// gone after the returned number of days (the KMS waiting period, 7..=30). Idempotent.
    fn schedule_tenant_kek_deletion<'a>(&'a self, kek_ref: &'a str) -> KekFuture<'a, u16>;
    fn wrap<'a>(
        &'a self,
        kek_ref: &'a str,
        context: &'a WrapContext,
        key: &'a DataKey,
    ) -> KekFuture<'a, Vec<u8>>;
    fn unwrap<'a>(
        &'a self,
        kek_ref: &'a str,
        context: &'a WrapContext,
        wrapped: &'a [u8],
    ) -> KekFuture<'a, DataKey>;
}

/// The binaries refuse to start with a KEK not allowed in their environment (ADR-0013 A1.3 guard,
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

/// Local dev / CI KEK provider. The KEK of a tenant = HMAC-SHA256(dev key, label ‖ tenant id); wrap =
/// AES-256-GCM under it. Wrapped format: `0x01 ‖ nonce (12) ‖ encrypted key (32) ‖ tag (16)` = 61 bytes.
/// "Deletion" only refuses the tenant in this process (dev semantics; the dev key still derives it).
pub struct LocalKek {
    key: DataKey,
    id: String,
    deleted: Mutex<HashSet<Uuid>>,
}

const LOCAL_FORMAT: u8 = 0x01;
const LOCAL_DOMAIN: &[u8] = b"datropix.kek.local.v2";
const LOCAL_TENANT_LABEL: &[u8] = b"datropix.kek.local.tenant.v1";
const LOCAL_WRAPPED_LEN: usize = 1 + NONCE_LEN + KEY_LEN + 16;
/// The nominal waiting period the local provider reports (the KMS minimum).
pub const LOCAL_DELETION_DAYS: u16 = 7;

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
        LocalKek {
            key,
            id,
            deleted: Mutex::new(HashSet::new()),
        }
    }

    fn reference(&self, tenant_id: Uuid) -> String {
        format!("{}/tenant/{tenant_id}", self.id)
    }

    /// The tenant of a reference of this provider.
    fn tenant_of(&self, kek_ref: &str) -> Option<Uuid> {
        kek_ref
            .strip_prefix(self.id.as_str())?
            .strip_prefix("/tenant/")?
            .parse()
            .ok()
    }

    /// The usable AEAD key of the tenant named by `kek_ref`, checked against `context`.
    fn tenant_aead(&self, kek_ref: &str, context: &WrapContext) -> Result<LessSafeKey, KekError> {
        let tenant_id = self.tenant_of(kek_ref).ok_or(KekError::Rejected)?;
        if tenant_id != context.tenant_id {
            return Err(KekError::Rejected);
        }
        if self
            .deleted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&tenant_id)
        {
            return Err(KekError::Disabled);
        }
        let mac_key = hmac::Key::new(hmac::HMAC_SHA256, self.key.expose_secret());
        let mut label = Vec::with_capacity(LOCAL_TENANT_LABEL.len() + 16);
        label.extend_from_slice(LOCAL_TENANT_LABEL);
        label.extend_from_slice(tenant_id.as_bytes());
        let tag = hmac::sign(&mac_key, &label);
        let derived = Zeroizing::new(tag.as_ref().to_vec());
        UnboundKey::new(&AES_256_GCM, &derived)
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

    fn owns(&self, kek_ref: &str) -> bool {
        self.tenant_of(kek_ref).is_some()
    }

    fn create_tenant_kek(&self, tenant_id: Uuid) -> KekFuture<'_, String> {
        Box::pin(async move { Ok(self.reference(tenant_id)) })
    }

    fn schedule_tenant_kek_deletion<'a>(&'a self, kek_ref: &'a str) -> KekFuture<'a, u16> {
        Box::pin(async move {
            let tenant_id = self.tenant_of(kek_ref).ok_or(KekError::Rejected)?;
            self.deleted
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(tenant_id);
            Ok(LOCAL_DELETION_DAYS)
        })
    }

    fn wrap<'a>(
        &'a self,
        kek_ref: &'a str,
        context: &'a WrapContext,
        key: &'a DataKey,
    ) -> KekFuture<'a, Vec<u8>> {
        Box::pin(async move {
            let aead = self.tenant_aead(kek_ref, context)?;
            let mut nonce = [0u8; NONCE_LEN];
            SystemRandom::new()
                .fill(&mut nonce)
                .map_err(|_| KekError::Random)?;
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

    fn unwrap<'a>(
        &'a self,
        kek_ref: &'a str,
        context: &'a WrapContext,
        wrapped: &'a [u8],
    ) -> KekFuture<'a, DataKey> {
        Box::pin(async move {
            let aead = self.tenant_aead(kek_ref, context)?;
            if wrapped.len() != LOCAL_WRAPPED_LEN || wrapped[0] != LOCAL_FORMAT {
                return Err(KekError::Rejected);
            }
            let mut nonce = [0u8; NONCE_LEN];
            nonce.copy_from_slice(&wrapped[1..1 + NONCE_LEN]);
            let mut body = Zeroizing::new(wrapped[1 + NONCE_LEN..].to_vec());
            let key = aead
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

    fn context(tenant_id: Uuid) -> WrapContext {
        WrapContext {
            tenant_id,
            purpose: KeyPurpose::FieldEncryption,
            version: 1,
        }
    }

    fn new_kek() -> LocalKek {
        LocalKek::from_base64(&LocalKek::generate_base64().unwrap()).unwrap()
    }

    #[tokio::test]
    async fn wrap_unwrap_and_bound_to_the_context_and_the_tenant_kek() {
        let kek = new_kek();
        let tenant = Uuid::now_v7();
        let kek_ref = kek.create_tenant_kek(tenant).await.unwrap();
        assert!(kek.owns(&kek_ref));
        assert_eq!(kek_ref, kek.create_tenant_kek(tenant).await.unwrap());
        let key = DataKey::generate().unwrap();
        let context = context(tenant);
        let wrapped = kek.wrap(&kek_ref, &context, &key).await.unwrap();
        assert_eq!(wrapped.len(), LOCAL_WRAPPED_LEN);
        assert!(
            !wrapped
                .windows(KEY_LEN)
                .any(|window| window == key.expose_secret())
        );
        let unwrapped = kek.unwrap(&kek_ref, &context, &wrapped).await.unwrap();
        assert_eq!(unwrapped.expose_secret(), key.expose_secret());

        for other in [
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
                kek.unwrap(&kek_ref, &other, &wrapped).await.unwrap_err(),
                KekError::Rejected
            );
        }
        // Another tenant: its own KEK does not open it, and a reference naming another tenant than
        // the context is refused before any crypto.
        let other_tenant = Uuid::now_v7();
        let other_ref = kek.create_tenant_kek(other_tenant).await.unwrap();
        assert_ne!(other_ref, kek_ref);
        assert_eq!(
            kek.unwrap(&other_ref, &context, &wrapped)
                .await
                .unwrap_err(),
            KekError::Rejected
        );
        assert_eq!(
            kek.unwrap(&other_ref, &self::context(other_tenant), &wrapped)
                .await
                .unwrap_err(),
            KekError::Rejected
        );
        // Another dev key does not own the reference and does not open the key.
        let other_kek = new_kek();
        assert_ne!(other_kek.id(), kek.id());
        assert!(!other_kek.owns(&kek_ref));
        assert_eq!(
            other_kek
                .unwrap(&kek_ref, &context, &wrapped)
                .await
                .unwrap_err(),
            KekError::Rejected
        );
    }

    #[tokio::test]
    async fn a_deleted_tenant_kek_is_refused() {
        let kek = new_kek();
        let tenant = Uuid::now_v7();
        let kek_ref = kek.create_tenant_kek(tenant).await.unwrap();
        let key = DataKey::generate().unwrap();
        let wrapped = kek.wrap(&kek_ref, &context(tenant), &key).await.unwrap();
        assert_eq!(
            kek.schedule_tenant_kek_deletion(&kek_ref).await.unwrap(),
            LOCAL_DELETION_DAYS
        );
        assert_eq!(
            kek.unwrap(&kek_ref, &context(tenant), &wrapped)
                .await
                .unwrap_err(),
            KekError::Disabled
        );
        assert_eq!(
            kek.wrap(&kek_ref, &context(tenant), &key)
                .await
                .unwrap_err(),
            KekError::Disabled
        );
        // Idempotent.
        assert!(kek.schedule_tenant_kek_deletion(&kek_ref).await.is_ok());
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
        assert!(!kek.owns("local:0000000000000000/tenant/not-a-uuid"));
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
