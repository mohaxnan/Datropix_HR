//! Objects in S3-compatible storage. Protocol, signing, checksums and retries are the Apache
//! `object_store` crate; this file only sets limits and turns its errors into two outcomes. An
//! object key is `<tenant_id>/<file_id>`, always derived, never stored and never shown.
//!
//! Never creates a bucket and never changes a bucket setting (infra/docker/storage/README.md).

use std::sync::Arc;
use std::time::Duration;

use kernel::TenantId;
use object_store::aws::{AmazonS3Builder, AmazonS3ConfigKey};
use object_store::path::Path;
use object_store::{BackoffConfig, ClientOptions, ObjectStore, ObjectStoreExt, RetryConfig};
use uuid::Uuid;

use crate::config::{ENDPOINT, S3Settings, SettingError};
use crate::model::MAX_FILE_BYTES;

/// One try may take this long (10 MiB on a slow link).
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// Tries after the first one, and how long after the first one a new try may still start.
const MAX_RETRIES: usize = 2;
const RETRY_WINDOW: Duration = Duration::from_secs(20);
/// What encryption adds to the plain bytes, with room to spare.
const SEALED_OVERHEAD: u64 = 4096;

/// Why an object could not be read or written. The cause is logged by kind only: the library's own
/// text contains addresses and keys of objects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StorageError {
    #[error("the object does not exist")]
    NotFound,
    #[error("object storage is unavailable")]
    Unavailable,
}

#[derive(Clone)]
pub struct Storage {
    objects: Arc<dyn ObjectStore>,
}

impl std::fmt::Debug for Storage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Storage")
    }
}

impl Storage {
    /// Prepares the client. No connection is made here, so a process starts while storage is down.
    pub fn s3(settings: &S3Settings) -> Result<Self, SettingError> {
        // The HTTP client needs a process-wide TLS provider (its own default, aws-lc-rs, is not
        // built in). An error only means that one is installed already.
        #[expect(
            deprecated,
            reason = "deprecated for its missing post-quantum key exchange; the successor is a \
                      second crypto library with a C toolchain (README, open points)"
        )]
        let _ = rustls::crypto::ring::default_provider().install_default();

        let client = ClientOptions::new()
            .with_timeout(REQUEST_TIMEOUT)
            .with_connect_timeout(CONNECT_TIMEOUT)
            // The settings allow http for loopback only.
            .with_allow_http(
                settings
                    .endpoint
                    .as_ref()
                    .is_some_and(|endpoint| endpoint.starts_with("http://")),
            );
        let mut builder = AmazonS3Builder::new()
            .with_region(&settings.region)
            .with_bucket_name(&settings.bucket)
            .with_client_options(client)
            // One object at a time: the plain DELETE, which every S3-compatible server has.
            .with_disable_bulk_delete(true)
            .with_retry(RetryConfig {
                backoff: BackoffConfig {
                    init_backoff: Duration::from_millis(200),
                    max_backoff: Duration::from_secs(2),
                    base: 2.0,
                },
                max_retries: MAX_RETRIES,
                retry_timeout: RETRY_WINDOW,
            });
        if let Some(endpoint) = &settings.endpoint {
            builder = builder
                .with_endpoint(endpoint.trim_end_matches('/'))
                .with_virtual_hosted_style_request(false);
        } else {
            builder = builder.with_virtual_hosted_style_request(true);
        }
        if let Some((id, secret)) = &settings.access_key {
            builder = builder
                .with_access_key_id(id)
                .with_secret_access_key(secret);
        } else if let Some(uri) = &settings.container_credentials {
            builder = builder.with_config(AmazonS3ConfigKey::ContainerCredentialsRelativeUri, uri);
        }
        let objects = builder.build().map_err(|error| {
            tracing::error!(
                kind = kind(&error),
                "file storage client refused its settings"
            );
            SettingError {
                name: ENDPOINT,
                reason: "or another FILES_S3_* setting was refused by the storage client",
            }
        })?;
        Ok(Storage {
            objects: Arc::new(objects),
        })
    }

    /// Objects in memory, for tests.
    #[cfg(any(test, feature = "test-util"))]
    pub fn in_memory() -> Self {
        Storage {
            objects: Arc::new(object_store::memory::InMemory::new()),
        }
    }

    /// Writes the (sealed) object; a second write of the same file replaces it.
    pub async fn put(
        &self,
        tenant: TenantId,
        file_id: Uuid,
        sealed: Vec<u8>,
    ) -> Result<(), StorageError> {
        self.objects
            .put(&key(tenant, file_id), sealed.into())
            .await
            .map(|_| ())
            .map_err(failed("put"))
    }

    /// Reads the (sealed) object, never more than a sealed file can be.
    pub async fn get(&self, tenant: TenantId, file_id: Uuid) -> Result<Vec<u8>, StorageError> {
        let object = self
            .objects
            .get(&key(tenant, file_id))
            .await
            .map_err(failed("get"))?;
        if object.meta.size > MAX_FILE_BYTES + SEALED_OVERHEAD {
            tracing::error!(file_id = %file_id, "stored object is larger than any file can be");
            return Err(StorageError::Unavailable);
        }
        let bytes = object.bytes().await.map_err(failed("read"))?;
        Ok(bytes.into())
    }

    /// Deletes the object. An object that is already gone is a success.
    pub async fn delete(&self, tenant: TenantId, file_id: Uuid) -> Result<(), StorageError> {
        match self
            .objects
            .delete(&key(tenant, file_id))
            .await
            .map_err(failed("delete"))
        {
            Err(StorageError::NotFound) => Ok(()),
            other => other,
        }
    }
}

/// The object key. The tenant is always the first segment.
fn key(tenant: TenantId, file_id: Uuid) -> Path {
    Path::from(format!("{}/{file_id}", tenant.as_uuid()))
}

fn failed(operation: &'static str) -> impl FnOnce(object_store::Error) -> StorageError {
    move |error| {
        tracing::warn!(
            operation,
            kind = kind(&error),
            "file storage request failed"
        );
        match error {
            object_store::Error::NotFound { .. } => StorageError::NotFound,
            _ => StorageError::Unavailable,
        }
    }
}

fn kind(error: &object_store::Error) -> &'static str {
    use object_store::Error;
    match error {
        Error::NotFound { .. } => "not_found",
        Error::PermissionDenied { .. } => "permission_denied",
        Error::Unauthenticated { .. } => "unauthenticated",
        Error::AlreadyExists { .. } | Error::Precondition { .. } | Error::NotModified { .. } => {
            "precondition"
        }
        Error::Generic { .. } => "request_failed",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn objects_of_two_companies_are_apart() {
        let storage = Storage::in_memory();
        let (a, b) = (TenantId::generate(), TenantId::generate());
        let file = Uuid::now_v7();
        storage.put(a, file, b"sealed".to_vec()).await.unwrap();
        assert_eq!(storage.get(a, file).await.unwrap(), b"sealed");
        assert_eq!(storage.get(b, file).await, Err(StorageError::NotFound));
        assert!(key(a, file).as_ref().starts_with(&a.as_uuid().to_string()));
    }

    #[tokio::test]
    async fn delete_twice_is_fine() {
        let storage = Storage::in_memory();
        let tenant = TenantId::generate();
        let file = Uuid::now_v7();
        storage.put(tenant, file, vec![1]).await.unwrap();
        storage.delete(tenant, file).await.unwrap();
        storage.delete(tenant, file).await.unwrap();
        assert_eq!(storage.get(tenant, file).await, Err(StorageError::NotFound));
    }

    #[tokio::test]
    async fn a_server_that_is_down_is_unavailable_and_not_a_panic() {
        // Port 1 on loopback: nothing listens there.
        let storage = Storage::s3(&S3Settings {
            endpoint: Some("http://127.0.0.1:1".into()),
            region: "us-east-1".into(),
            bucket: "synthetic".into(),
            access_key: Some(("synthetic-id".into(), "synthetic-secret".into())),
            container_credentials: None,
        })
        .unwrap();
        let put = storage
            .put(TenantId::generate(), Uuid::now_v7(), vec![1])
            .await;
        assert_eq!(put, Err(StorageError::Unavailable));
    }
}
