//! [`Keyring`]: the tenant data keys in `tenant_data_keys` (migration 0013) — create on first use,
//! wrap/unwrap through the [`Kek`], rotate, crypto-shred — and the field operations on top of them.
//!
//! Every call runs in the CALLER'S tenant transaction (RLS: a tenant only ever sees its own keys), so
//! a key created or rotated by a failed request rolls back with it.
//!
//! **Cache.** Unwrapping a key is a KMS call, so unwrapped keys are cached in memory for
//! [`KeyringConfig::cache_ttl`] (T-0040 AC-K5), keyed by tenant + purpose + version and checked
//! against the stored wrapped bytes. The key ROW is still read on every call: a crypto-shred
//! committed by any process stops every process at once, whatever its cache holds.
//!
//! **Nonce budget.** Each field encryption adds to `encryptions` of the active key; past
//! [`KeyringConfig::max_encryptions_per_key`] the key is rotated (T-0040 AC-K2: random 96-bit nonces
//! stay far below the 2^32 limit). The counter UPDATE holds the active key's row lock until the caller
//! commits, so concurrent encrypting transactions of ONE tenant queue on it (decision T-0109; batch
//! reservation is the fix if this ever shows up in latency).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::{DbError, TenantTx};
use serde_json::json;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::SecretsError;
use crate::cipher::{self, ColumnRef, FieldRef};
use crate::kek::{Kek, KekKind, WrapContext};
use crate::key::{DataKey, KeyPurpose};

/// Audit actions of the key lifecycle (spec platform-core §10 "secret create/read/revoke").
pub const KEY_CREATE: Action = Action::new("secrets.data_key.create");
pub const KEY_ROTATE: Action = Action::new("secrets.data_key.rotate");
/// A crypto-shred is a security alert to the OWNER (spec §9).
pub const KEY_DESTROY: Action = Action::new("security_alert.data_key.destroy");
const ENTITY: &str = "tenant_data_key";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyringConfig {
    /// How long an unwrapped key stays in memory.
    pub cache_ttl: Duration,
    /// Field encryptions under one key version before it is rotated.
    pub max_encryptions_per_key: i64,
}

impl Default for KeyringConfig {
    fn default() -> Self {
        KeyringConfig {
            cache_ttl: Duration::from_secs(300),
            // 2^30: a quarter of the 2^32 random-nonce limit for AES-GCM.
            max_encryptions_per_key: 1 << 30,
        }
    }
}

/// A blind index value: HMAC-SHA256 under the tenant's `blind_index` key. Store `mac` (and the
/// version) in the `…_bidx` column; search with [`Keyring::blind_index_candidates`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BlindIndex {
    pub key_version: i32,
    pub mac: [u8; 32],
}

impl std::fmt::Debug for BlindIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlindIndex")
            .field("key_version", &self.key_version)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct CacheKey {
    tenant_id: Uuid,
    purpose: KeyPurpose,
    version: i32,
}

struct Cached {
    wrapped: Vec<u8>,
    key: Arc<DataKey>,
    loaded: Instant,
}

/// One `tenant_data_keys` row as the keyring reads it.
struct StoredKey {
    version: i32,
    kek_id: String,
    wrapped_key: Vec<u8>,
}

pub struct Keyring {
    kek: Arc<dyn Kek>,
    config: KeyringConfig,
    cache: Mutex<HashMap<CacheKey, Cached>>,
}

impl std::fmt::Debug for Keyring {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keyring")
            .field("kek", &self.kek.id())
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

const ATTEMPTS: usize = 4;

impl Keyring {
    pub fn new(kek: Arc<dyn Kek>) -> Self {
        Self::with_config(kek, KeyringConfig::default())
    }

    pub fn with_config(kek: Arc<dyn Kek>, config: KeyringConfig) -> Self {
        Keyring {
            kek,
            config,
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn kek_kind(&self) -> KekKind {
        self.kek.kind()
    }

    /// Encrypts one value of `field` with the tenant's active `field_enc` key (created on first use).
    pub async fn seal_field(
        &self,
        tx: &mut TenantTx,
        field: FieldRef<'_>,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, SecretsError> {
        let (version, key) = self.active_key(tx, KeyPurpose::FieldEncryption, 1).await?;
        let aad = cipher::field_aad(&tenant_of(tx), &field, version);
        cipher::seal(&key, version, &aad, plaintext)
    }

    /// Decrypts a value sealed for exactly this tenant + `field` (any non-destroyed key version).
    /// [`SecretsError::Rejected`] on any tampering or move; [`SecretsError::Shredded`] when its key
    /// version was destroyed.
    pub async fn open_field(
        &self,
        tx: &mut TenantTx,
        field: FieldRef<'_>,
        ciphertext: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, SecretsError> {
        let version = cipher::key_version(ciphertext)?;
        let key = self
            .key_by_version(tx, KeyPurpose::FieldEncryption, version)
            .await?;
        let aad = cipher::field_aad(&tenant_of(tx), &field, version);
        cipher::open(&key, &aad, ciphertext)
    }

    /// The blind index of a NORMALIZED value (the caller normalizes: digits only, upper case, …)
    /// under the tenant's active `blind_index` key. Exact-match search only (ADR-0013 point 4).
    pub async fn blind_index(
        &self,
        tx: &mut TenantTx,
        column: ColumnRef<'_>,
        normalized_value: &[u8],
    ) -> Result<BlindIndex, SecretsError> {
        let (version, key) = self.active_key(tx, KeyPurpose::BlindIndex, 0).await?;
        Ok(BlindIndex {
            key_version: version_to_db(version)?,
            mac: cipher::blind_index(&key, &tenant_of(tx), &column, normalized_value),
        })
    }

    /// The value's blind index under EVERY readable `blind_index` version, newest first: after a
    /// rotation, rows written before it still match. Search with `(version, mac) IN (...)`.
    pub async fn blind_index_candidates(
        &self,
        tx: &mut TenantTx,
        column: ColumnRef<'_>,
        normalized_value: &[u8],
    ) -> Result<Vec<BlindIndex>, SecretsError> {
        let current = self.blind_index(tx, column, normalized_value).await?;
        let versions: Vec<i32> = sqlx::query_scalar(
            "SELECT version FROM tenant_data_keys \
             WHERE tenant_id = $1 AND purpose = $2 AND status = 'decrypt_only' ORDER BY version DESC",
        )
        .bind(tenant_of(tx))
        .bind(KeyPurpose::BlindIndex.as_str())
        .fetch_all(&mut **tx)
        .await
        .map_err(db_error)?;
        let mut out = vec![current];
        for version in versions {
            let version = version_from_db(version)?;
            let key = self
                .key_by_version(tx, KeyPurpose::BlindIndex, version)
                .await?;
            out.push(BlindIndex {
                key_version: version_to_db(version)?,
                mac: cipher::blind_index(&key, &tenant_of(tx), &column, normalized_value),
            });
        }
        Ok(out)
    }

    /// New `active` version for `purpose`; the old one becomes `decrypt_only` and keeps opening old
    /// data (ADR-0013 point 6; re-encrypting old rows is a background job, see README). Audited.
    pub async fn rotate(
        &self,
        tx: &mut TenantTx,
        purpose: KeyPurpose,
        actor: &Actor,
        meta: &RequestMeta,
    ) -> Result<u32, SecretsError> {
        let version = self.rotate_inner(tx, purpose).await?;
        audit_key_event(tx, actor, meta, KEY_ROTATE, purpose, version).await?;
        Ok(version)
    }

    /// Crypto-shred of the whole tenant (ADR-0013 point 1): every key version of every purpose is
    /// destroyed, so every ciphertext and blind index under them — in the database and in every
    /// backup — is unreadable for good. Final: the tenant can never get a key again (the trigger
    /// refuses it). The caller checks the permission (tenant lifecycle / privacy center). Audited as a
    /// security alert. Returns the number of versions destroyed (0 if already shredded).
    pub async fn shred_tenant(
        &self,
        tx: &mut TenantTx,
        actor: &Actor,
        meta: &RequestMeta,
    ) -> Result<u64, SecretsError> {
        let tenant_id = tenant_of(tx);
        if self.is_shredded(tx).await? {
            return Ok(0);
        }
        // A purpose with no key yet gets one, so its tombstone blocks a later first use.
        for purpose in KeyPurpose::ALL {
            self.active_key(tx, purpose, 0).await?;
        }
        let destroyed = sqlx::query(
            "UPDATE tenant_data_keys SET status = 'destroyed', wrapped_key = NULL, destroyed_at = clock_timestamp() \
             WHERE tenant_id = $1 AND status <> 'destroyed'",
        )
        .bind(tenant_id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?
        .rows_affected();
        self.lock_cache()
            .retain(|key, _| key.tenant_id != tenant_id);
        audit::record(
            tx,
            actor,
            meta,
            AuditEvent {
                action: KEY_DESTROY,
                entity_type: ENTITY,
                entity_id: None,
                before: None,
                after: Some(json!({ "versions_destroyed": destroyed })),
            },
        )
        .await
        .map_err(|_| SecretsError::Audit)?;
        Ok(destroyed)
    }

    /// The active key of `purpose` (created on first use; rotated first when its nonce budget is
    /// spent). `encryptions` = how many AES-GCM encryptions the caller will make with it; 0 (blind
    /// index, shred) reads the row without locking it.
    pub(crate) async fn active_key(
        &self,
        tx: &mut TenantTx,
        purpose: KeyPurpose,
        encryptions: i64,
    ) -> Result<(u32, Arc<DataKey>), SecretsError> {
        const COUNT: &str = "UPDATE tenant_data_keys SET encryptions = encryptions + $3 \
             WHERE tenant_id = $1 AND purpose = $2 AND status = 'active' \
             RETURNING version, kek_id, wrapped_key, encryptions";
        const READ: &str = "SELECT version, kek_id, wrapped_key, encryptions FROM tenant_data_keys \
             WHERE tenant_id = $1 AND purpose = $2 AND status = 'active' AND $3::bigint = 0";
        let tenant_id = tenant_of(tx);
        for _ in 0..ATTEMPTS {
            let row: Option<(i32, String, Option<Vec<u8>>, i64)> =
                sqlx::query_as(if encryptions > 0 { COUNT } else { READ })
                    .bind(tenant_id)
                    .bind(purpose.as_str())
                    .bind(encryptions)
                    .fetch_optional(&mut **tx)
                    .await
                    .map_err(db_error)?;
            let Some((version, kek_id, Some(wrapped_key), used)) = row else {
                if let Some(version) = self.create_first(tx, purpose).await? {
                    audit_key_event(
                        tx,
                        &Actor::System,
                        &RequestMeta::default(),
                        KEY_CREATE,
                        purpose,
                        version,
                    )
                    .await?;
                }
                continue;
            };
            if used > self.config.max_encryptions_per_key {
                let version = self.rotate_inner(tx, purpose).await?;
                audit_key_event(
                    tx,
                    &Actor::System,
                    &RequestMeta::default(),
                    KEY_ROTATE,
                    purpose,
                    version,
                )
                .await?;
                continue;
            }
            let stored = StoredKey {
                version,
                kek_id,
                wrapped_key,
            };
            let key = self.unwrap_cached(tenant_id, purpose, &stored).await?;
            return Ok((version_from_db(version)?, key));
        }
        tracing::error!(
            purpose = purpose.as_str(),
            "active data key kept changing concurrently"
        );
        Err(SecretsError::Busy)
    }

    async fn key_by_version(
        &self,
        tx: &mut TenantTx,
        purpose: KeyPurpose,
        version: u32,
    ) -> Result<Arc<DataKey>, SecretsError> {
        let tenant_id = tenant_of(tx);
        let row: Option<(String, String, Option<Vec<u8>>)> = sqlx::query_as(
            "SELECT status, kek_id, wrapped_key FROM tenant_data_keys \
             WHERE tenant_id = $1 AND purpose = $2 AND version = $3",
        )
        .bind(tenant_id)
        .bind(purpose.as_str())
        .bind(version_to_db(version)?)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?;
        match row {
            // No such version in THIS tenant: the ciphertext is not ours (moved or forged).
            None => Err(SecretsError::Rejected),
            Some((status, _, _)) if status == "destroyed" => Err(SecretsError::Shredded),
            Some((_, kek_id, Some(wrapped_key))) => {
                let stored = StoredKey {
                    version: version_to_db(version)?,
                    kek_id,
                    wrapped_key,
                };
                self.unwrap_cached(tenant_id, purpose, &stored).await
            }
            Some((_, _, None)) => Err(SecretsError::Shredded),
        }
    }

    async fn unwrap_cached(
        &self,
        tenant_id: Uuid,
        purpose: KeyPurpose,
        stored: &StoredKey,
    ) -> Result<Arc<DataKey>, SecretsError> {
        if stored.kek_id != self.kek.id() {
            tracing::error!(
                purpose = purpose.as_str(),
                version = stored.version,
                "data key was wrapped by another key-encryption key"
            );
            return Err(SecretsError::ForeignKek);
        }
        let cache_key = CacheKey {
            tenant_id,
            purpose,
            version: stored.version,
        };
        if let Some(cached) = self.lock_cache().get(&cache_key)
            && cached.wrapped == stored.wrapped_key
            && cached.loaded.elapsed() < self.config.cache_ttl
        {
            return Ok(Arc::clone(&cached.key));
        }
        let context = WrapContext {
            tenant_id,
            purpose,
            version: version_from_db(stored.version)?,
        };
        let key = Arc::new(self.kek.unwrap(&context, &stored.wrapped_key).await?);
        self.remember(cache_key, stored.wrapped_key.clone(), Arc::clone(&key));
        Ok(key)
    }

    fn remember(&self, cache_key: CacheKey, wrapped: Vec<u8>, key: Arc<DataKey>) {
        let ttl = self.config.cache_ttl;
        let mut cache = self.lock_cache();
        cache.retain(|_, cached| cached.loaded.elapsed() < ttl);
        cache.insert(
            cache_key,
            Cached {
                wrapped,
                key,
                loaded: Instant::now(),
            },
        );
    }

    fn lock_cache(&self) -> std::sync::MutexGuard<'_, HashMap<CacheKey, Cached>> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn is_shredded(&self, tx: &mut TenantTx) -> Result<bool, SecretsError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM tenant_data_keys WHERE tenant_id = $1 AND status = 'destroyed')",
        )
        .bind(tenant_of(tx))
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)
    }

    /// Version 1 of `purpose` if the tenant has no key of it yet. `None` if another transaction
    /// created one first (the caller re-reads).
    async fn create_first(
        &self,
        tx: &mut TenantTx,
        purpose: KeyPurpose,
    ) -> Result<Option<u32>, SecretsError> {
        if self.is_shredded(tx).await? {
            return Err(SecretsError::Shredded);
        }
        let any: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM tenant_data_keys WHERE tenant_id = $1 AND purpose = $2)",
        )
        .bind(tenant_of(tx))
        .bind(purpose.as_str())
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
        if any {
            return Ok(None);
        }
        Ok(self.insert_version(tx, purpose, 1).await?.then_some(1))
    }

    async fn rotate_inner(
        &self,
        tx: &mut TenantTx,
        purpose: KeyPurpose,
    ) -> Result<u32, SecretsError> {
        for _ in 0..ATTEMPTS {
            let old: Option<i32> = sqlx::query_scalar(
                "UPDATE tenant_data_keys SET status = 'decrypt_only' \
                 WHERE tenant_id = $1 AND purpose = $2 AND status = 'active' RETURNING version",
            )
            .bind(tenant_of(tx))
            .bind(purpose.as_str())
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_error)?;
            match old {
                Some(old) => {
                    let next = version_from_db(old)?
                        .checked_add(1)
                        .ok_or(SecretsError::Busy)?;
                    if self.insert_version(tx, purpose, next).await? {
                        return Ok(next);
                    }
                    return Err(SecretsError::Busy);
                }
                None => {
                    if let Some(first) = self.create_first(tx, purpose).await? {
                        return Ok(first);
                    }
                }
            }
        }
        Err(SecretsError::Busy)
    }

    /// Generates, wraps and inserts a new active version. `false` when a concurrent transaction won.
    async fn insert_version(
        &self,
        tx: &mut TenantTx,
        purpose: KeyPurpose,
        version: u32,
    ) -> Result<bool, SecretsError> {
        let tenant_id = tenant_of(tx);
        let key = DataKey::generate()?;
        let context = WrapContext {
            tenant_id,
            purpose,
            version,
        };
        let wrapped = self.kek.wrap(&context, &key).await?;
        let inserted: Option<i32> = sqlx::query_scalar(
            "INSERT INTO tenant_data_keys (tenant_id, purpose, version, status, kek_id, wrapped_key) \
             VALUES ($1, $2, $3, 'active', $4, $5) ON CONFLICT DO NOTHING RETURNING version",
        )
        .bind(tenant_id)
        .bind(purpose.as_str())
        .bind(version_to_db(version)?)
        .bind(self.kek.id())
        .bind(&wrapped)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?;
        if inserted.is_some() {
            let cache_key = CacheKey {
                tenant_id,
                purpose,
                version: version_to_db(version)?,
            };
            self.remember(cache_key, wrapped, Arc::new(key));
        }
        Ok(inserted.is_some())
    }
}

async fn audit_key_event(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    action: Action,
    purpose: KeyPurpose,
    version: u32,
) -> Result<(), SecretsError> {
    audit::record(
        tx,
        actor,
        meta,
        AuditEvent {
            action,
            entity_type: ENTITY,
            entity_id: None,
            before: None,
            after: Some(json!({ "purpose": purpose.as_str(), "version": version })),
        },
    )
    .await
    .map(|_| ())
    .map_err(|_| SecretsError::Audit)
}

pub(crate) fn tenant_of(tx: &TenantTx) -> Uuid {
    *tx.tenant().tenant_id.as_uuid()
}

fn version_from_db(version: i32) -> Result<u32, SecretsError> {
    u32::try_from(version).map_err(|_| SecretsError::Rejected)
}

pub(crate) fn version_to_db(version: u32) -> Result<i32, SecretsError> {
    i32::try_from(version).map_err(|_| SecretsError::Rejected)
}

fn db_error(error: sqlx::Error) -> SecretsError {
    let error = DbError::from(error);
    tracing::error!(
        sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
        "data key query failed"
    );
    SecretsError::Db(error)
}
