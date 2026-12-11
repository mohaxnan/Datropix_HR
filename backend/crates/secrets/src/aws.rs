//! AWS KMS key-encryption key (feature `aws-kms`; staging and production, ADR-0004 KSA region).
//!
//! Wrap = KMS `Encrypt`, unwrap = KMS `Decrypt`, both with the key id and the encryption context
//! `{tenant_id, purpose, key_version}` (T-0040 AC-K4): a wrapped key moved to another tenant or
//! purpose does not decrypt, and CloudTrail records the tenant of every Decrypt. The KMS key, its
//! policy (Decrypt for the runtime principal only, `kms:EncryptionContextKeys` condition) and its
//! rotation belong to claude-devops (IaC). Not called by any test: tests use `LocalKek`.
//!
//! The binary builds the `aws_sdk_kms::Client` (region, credentials, HTTP client) and passes it in.

use std::collections::HashMap;

use aws_sdk_kms::Client;
use aws_sdk_kms::error::ProvideErrorMetadata;
use aws_sdk_kms::primitives::Blob;
use zeroize::Zeroize;

use crate::kek::{Kek, KekError, KekFuture, KekKind, WrapContext};
use crate::key::DataKey;

pub struct AwsKmsKek {
    client: Client,
    key_id: String,
}

impl AwsKmsKek {
    /// `key_id` = key ARN or alias ARN (`arn:aws:kms:<region>:<account>:alias/...`). It is stored
    /// with every wrapped key, so keep it stable (an alias survives key material rotation).
    pub fn new(client: Client, key_id: impl Into<String>) -> Self {
        AwsKmsKek {
            client,
            key_id: key_id.into(),
        }
    }
}

impl std::fmt::Debug for AwsKmsKek {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AwsKmsKek")
            .field("key_id", &self.key_id)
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
        _ => KekError::Unavailable,
    }
}

impl Kek for AwsKmsKek {
    fn id(&self) -> &str {
        &self.key_id
    }

    fn kind(&self) -> KekKind {
        KekKind::AwsKms
    }

    fn wrap<'a>(&'a self, context: &'a WrapContext, key: &'a DataKey) -> KekFuture<'a, Vec<u8>> {
        Box::pin(async move {
            let output = self
                .client
                .encrypt()
                .key_id(&self.key_id)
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

    fn unwrap<'a>(&'a self, context: &'a WrapContext, wrapped: &'a [u8]) -> KekFuture<'a, DataKey> {
        Box::pin(async move {
            let output = self
                .client
                .decrypt()
                .key_id(&self.key_id)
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
