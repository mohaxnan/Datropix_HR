//! AWS KMS key-encryption keys (feature `aws-kms`; staging and production, ADR-0004 KSA region):
//! **one KMS key per tenant** (ADR-0013 amendment, Owner decision 2026-12-11).
//!
//! - Tenant KEK = a symmetric KMS key with the alias `<alias_prefix><tenant uuid>` (the `kek_ref`),
//!   tagged `tenant_id`, automatic key rotation on. Created on the tenant's first key (or at tenant
//!   creation); found again by its alias, so a retry never creates a second one.
//! - Wrap = KMS `Encrypt`, unwrap = KMS `Decrypt`, both with the encryption context
//!   `{tenant_id, purpose, key_version}` (T-0040 AC-K4): CloudTrail records the tenant of every call.
//! - Crypto-shred = `ScheduleKeyDeletion` with the configured waiting period (7..=30 days): the key is
//!   unusable at once and gone at the end of the period, and with it every wrapped data key of the
//!   tenant in every database backup.
//!
//! The key policy template, the runtime principal's permissions (no `kms:CancelKeyDeletion`, no
//! `kms:DisableKeyRotation`), the alias prefix and the deletion alarms belong to claude-devops (IaC).
//! Not called by any test: tests use `LocalKek`. The binary builds the `aws_sdk_kms::Client`.

use std::collections::HashMap;

use aws_sdk_kms::Client;
use aws_sdk_kms::error::ProvideErrorMetadata;
use aws_sdk_kms::primitives::Blob;
use aws_sdk_kms::types::{KeySpec, KeyState, KeyUsageType, Tag};
use uuid::Uuid;
use zeroize::Zeroize;

use crate::kek::{Kek, KekError, KekFuture, KekKind, WrapContext};
use crate::key::DataKey;

pub struct AwsKmsKek {
    client: Client,
    alias_prefix: String,
    deletion_window_days: u16,
}

/// The alias prefix must look like `alias/<name>-` or `alias/<path>/`: tenant aliases are
/// `<prefix><tenant uuid>` and no other alias may start with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AwsKmsConfigError {
    #[error("the KMS alias prefix must start with 'alias/' and end with '-' or '/'")]
    AliasPrefix,
    #[error("the KMS deletion waiting period must be 7..=30 days")]
    DeletionWindow,
}

impl AwsKmsKek {
    /// `alias_prefix` e.g. `alias/datropix-production-tenant-`; `deletion_window_days` 7..=30
    /// (recommended 30: the last chance to undo a mistaken shred, by a human with IaC rights).
    pub fn new(
        client: Client,
        alias_prefix: impl Into<String>,
        deletion_window_days: u16,
    ) -> Result<Self, AwsKmsConfigError> {
        let alias_prefix = alias_prefix.into();
        let valid = alias_prefix.starts_with("alias/")
            && alias_prefix.len() > "alias/".len() + 1
            && (alias_prefix.ends_with('-') || alias_prefix.ends_with('/'))
            && !alias_prefix.starts_with("alias/aws/");
        if !valid {
            return Err(AwsKmsConfigError::AliasPrefix);
        }
        if !(7..=30).contains(&deletion_window_days) {
            return Err(AwsKmsConfigError::DeletionWindow);
        }
        Ok(AwsKmsKek {
            client,
            alias_prefix,
            deletion_window_days,
        })
    }

    fn alias(&self, tenant_id: Uuid) -> String {
        format!("{}{tenant_id}", self.alias_prefix)
    }

    /// The KMS key id and state behind an alias; `None` if the alias does not exist.
    async fn describe(
        &self,
        kek_ref: &str,
    ) -> Result<Option<(String, Option<KeyState>)>, KekError> {
        match self.client.describe_key().key_id(kek_ref).send().await {
            Ok(output) => {
                let metadata = output
                    .key_metadata
                    .ok_or_else(|| failed("DescribeKey", Some("EmptyMetadata")))?;
                Ok(Some((metadata.key_id, metadata.key_state)))
            }
            Err(error) if error.code() == Some("NotFoundException") => Ok(None),
            Err(error) => Err(failed("DescribeKey", error.code())),
        }
    }
}

impl std::fmt::Debug for AwsKmsKek {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AwsKmsKek")
            .field("alias_prefix", &self.alias_prefix)
            .field("deletion_window_days", &self.deletion_window_days)
            .finish_non_exhaustive()
    }
}

fn encryption_context(context: &WrapContext) -> HashMap<String, String> {
    HashMap::from([
        ("tenant_id".to_owned(), context.tenant_id.to_string()),
        ("purpose".to_owned(), context.purpose.as_str().to_owned()),
        ("key_version".to_owned(), context.version.to_string()),
    ])
}

/// Logs the AWS error code only (never a message, which may echo request data).
fn failed(operation: &'static str, code: Option<&str>) -> KekError {
    tracing::error!(
        operation,
        code = code.unwrap_or("none"),
        "AWS KMS call failed"
    );
    match code {
        Some("InvalidCiphertextException" | "IncorrectKeyException") => KekError::Rejected,
        Some("KMSInvalidStateException" | "DisabledException" | "NotFoundException") => {
            KekError::Disabled
        }
        _ => KekError::Unavailable,
    }
}

impl Kek for AwsKmsKek {
    fn id(&self) -> &str {
        &self.alias_prefix
    }

    fn kind(&self) -> KekKind {
        KekKind::AwsKms
    }

    fn owns(&self, kek_ref: &str) -> bool {
        kek_ref
            .strip_prefix(self.alias_prefix.as_str())
            .is_some_and(|rest| rest.parse::<Uuid>().is_ok())
    }

    fn create_tenant_kek(&self, tenant_id: Uuid) -> KekFuture<'_, String> {
        Box::pin(async move {
            let alias = self.alias(tenant_id);
            if self.describe(&alias).await?.is_some() {
                return Ok(alias);
            }
            let tag = Tag::builder()
                .tag_key("tenant_id")
                .tag_value(tenant_id.to_string())
                .build()
                .map_err(|_| failed("CreateKey", Some("InvalidTag")))?;
            let created = self
                .client
                .create_key()
                .key_usage(KeyUsageType::EncryptDecrypt)
                .key_spec(KeySpec::SymmetricDefault)
                .description("Datropix HR tenant key-encryption key")
                .tags(tag)
                .send()
                .await
                .map_err(|error| failed("CreateKey", error.code()))?;
            let key_id = created
                .key_metadata
                .map(|metadata| metadata.key_id)
                .ok_or_else(|| failed("CreateKey", Some("EmptyMetadata")))?;
            if let Err(error) = self
                .client
                .create_alias()
                .alias_name(&alias)
                .target_key_id(&key_id)
                .send()
                .await
            {
                // Lost a race with another process: keep its key, retire the one created here.
                let code = error.code().map(str::to_owned);
                let _ = self
                    .client
                    .schedule_key_deletion()
                    .key_id(&key_id)
                    .pending_window_in_days(7)
                    .send()
                    .await;
                if code.as_deref() == Some("AlreadyExistsException") {
                    return Ok(alias);
                }
                return Err(failed("CreateAlias", code.as_deref()));
            }
            self.client
                .enable_key_rotation()
                .key_id(&key_id)
                .send()
                .await
                .map_err(|error| failed("EnableKeyRotation", error.code()))?;
            Ok(alias)
        })
    }

    fn schedule_tenant_kek_deletion<'a>(&'a self, kek_ref: &'a str) -> KekFuture<'a, u16> {
        Box::pin(async move {
            if !self.owns(kek_ref) {
                return Err(KekError::Rejected);
            }
            let Some((key_id, state)) = self.describe(kek_ref).await? else {
                // Alias gone: the key was already deleted.
                return Ok(self.deletion_window_days);
            };
            if matches!(state, Some(KeyState::PendingDeletion)) {
                return Ok(self.deletion_window_days);
            }
            self.client
                .schedule_key_deletion()
                .key_id(&key_id)
                .pending_window_in_days(i32::from(self.deletion_window_days))
                .send()
                .await
                .map_err(|error| failed("ScheduleKeyDeletion", error.code()))?;
            Ok(self.deletion_window_days)
        })
    }

    fn wrap<'a>(
        &'a self,
        kek_ref: &'a str,
        context: &'a WrapContext,
        key: &'a DataKey,
    ) -> KekFuture<'a, Vec<u8>> {
        Box::pin(async move {
            if !self.owns(kek_ref) {
                return Err(KekError::Rejected);
            }
            let output = self
                .client
                .encrypt()
                .key_id(kek_ref)
                .plaintext(Blob::new(key.expose_secret().to_vec()))
                .set_encryption_context(Some(encryption_context(context)))
                .send()
                .await
                .map_err(|error| failed("Encrypt", error.code()))?;
            output
                .ciphertext_blob
                .map(Blob::into_inner)
                .ok_or_else(|| failed("Encrypt", Some("EmptyCiphertext")))
        })
    }

    fn unwrap<'a>(
        &'a self,
        kek_ref: &'a str,
        context: &'a WrapContext,
        wrapped: &'a [u8],
    ) -> KekFuture<'a, DataKey> {
        Box::pin(async move {
            if !self.owns(kek_ref) {
                return Err(KekError::Rejected);
            }
            let output = self
                .client
                .decrypt()
                .key_id(kek_ref)
                .ciphertext_blob(Blob::new(wrapped.to_vec()))
                .set_encryption_context(Some(encryption_context(context)))
                .send()
                .await
                .map_err(|error| failed("Decrypt", error.code()))?;
            let mut plaintext = output
                .plaintext
                .map(Blob::into_inner)
                .ok_or_else(|| failed("Decrypt", Some("EmptyPlaintext")))?;
            let key = DataKey::from_slice(&plaintext);
            plaintext.zeroize();
            key.ok_or(KekError::Rejected)
        })
    }
}
