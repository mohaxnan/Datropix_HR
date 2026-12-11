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
use kernel::UserId;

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

/// What [`Keyring::shred_tenant`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShredOutcome {
    /// Data key versions destroyed now (0 when the tenant was already shredded).
    pub versions_destroyed: u32,
    /// The tenant has a KMS key whose deletion [`Keyring::schedule_kek_deletion`] must schedule.
    pub kek_scheduled_for_deletion: bool,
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
        check_row(&field)?;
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
        check_row(&field)?;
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

    /// The tenant's KEK reference: created (KMS key per tenant) and registered on first use. The
    /// tenant-create flow calls this so every tenant has its KEK from day one. Idempotent.
    /// [`SecretsError::Shredded`] after a crypto-shred.
    pub async fn provision_tenant(&self, tx: &mut TenantTx) -> Result<String, SecretsError> {
        let tenant_id = tenant_of(tx);
        let row: Option<(String, Option<String>)> =
            sqlx::query_as("SELECT status, kek_ref FROM tenant_keks WHERE tenant_id = $1")
                .bind(tenant_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(db_error)?;
        match row {
            Some((status, Some(kek_ref))) if status == "active" => return Ok(kek_ref),
            Some(_) => return Err(SecretsError::Shredded),
            None => {}
        }
        let created = self.kek.create_tenant_kek(tenant_id).await?;
        // The door returns the STORED reference (a concurrent first use may have won) or NULL when
        // the tenant was shredded meanwhile.
        let stored: Option<String> = sqlx::query_scalar("SELECT secrets_register_tenant_kek($1)")
            .bind(&created)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_error)?;
        stored.ok_or(SecretsError::Shredded)
    }

    /// Crypto-shred of the whole tenant (ADR-0013 point 1), through the ONLY door that can do it
    /// (`secrets_shred_tenant`, EXECUTE for `app_worker` only: the tenant-deletion job). The door
    /// checks that `requested_by` is an active company-wide owner of the tenant
    /// ([`SecretsError::Forbidden`] otherwise), destroys every data key version, marks the tenant
    /// KEK shredded (no key can ever be created again) and writes the audit event
    /// [`KEY_DESTROY`] — all in the caller's transaction.
    ///
    /// What is unreadable when: the LIVE database at once (on commit). BACKUPS only after the
    /// tenant's KMS key is deleted: after commit call [`Keyring::schedule_kek_deletion`]; the key
    /// is unusable from then on and gone after the KMS waiting period (7–30 days).
    pub async fn shred_tenant(
        &self,
        tx: &mut TenantTx,
        requested_by: UserId,
        meta: &RequestMeta,
    ) -> Result<ShredOutcome, SecretsError> {
        let tenant_id = tenant_of(tx);
        let row: Option<(i32, Option<String>)> =
            sqlx::query_as("SELECT versions_destroyed, kek_ref FROM secrets_shred_tenant($1, $2)")
                .bind(requested_by.as_uuid())
                .bind(meta.request_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(db_error)?;
        let Some((destroyed, kek_ref)) = row else {
            tracing::warn!("crypto-shred refused: the requester is not an active owner");
            return Err(SecretsError::Forbidden);
        };
        self.lock_cache()
            .retain(|key, _| key.tenant_id != tenant_id);
        Ok(ShredOutcome {
            versions_destroyed: u32::try_from(destroyed).unwrap_or(0),
            kek_scheduled_for_deletion: kek_ref.is_some(),
        })
    }

    /// After a committed shred: schedules the deletion of the tenant's KMS key and records it
    /// (`secrets_record_kek_deletion`, app_worker). Returns the KMS waiting period in days, or
    /// `None` when there is nothing (left) to schedule. Idempotent: a retry after a failure (KMS
    /// down, process crash) finishes the job.
    pub async fn schedule_kek_deletion(
        &self,
        tx: &mut TenantTx,
    ) -> Result<Option<u16>, SecretsError> {
        let kek_ref: Option<String> = sqlx::query_scalar(
            "SELECT kek_ref FROM tenant_keks WHERE tenant_id = $1 AND status = 'shredded' \
             AND kek_ref IS NOT NULL AND deletion_requested_at IS NULL",
        )
        .bind(tenant_of(tx))
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?;
        let Some(kek_ref) = kek_ref else {
            return Ok(None);
        };
        let days = self.kek.schedule_tenant_kek_deletion(&kek_ref).await?;
        let recorded: bool = sqlx::query_scalar("SELECT secrets_record_kek_deletion($1)")
            .bind(i32::from(days))
            .fetch_one(&mut **tx)
            .await
            .map_err(db_error)?;
        Ok(recorded.then_some(days))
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
            let query = if encryptions > 0 {
                sqlx::query_as(COUNT)
            } else {
                sqlx::query_as(READ)
            };
            let row: Option<(i32, String, Option<Vec<u8>>, i64)> = query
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
        if !self.kek.owns(&stored.kek_id) {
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
        let key = Arc::new(
            self.kek
                .unwrap(&stored.kek_id, &context, &stored.wrapped_key)
                .await?,
        );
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
            "SELECT EXISTS (SELECT 1 FROM tenant_keks WHERE tenant_id = $1 AND status = 'shredded') \
                 OR EXISTS (SELECT 1 FROM tenant_data_keys WHERE tenant_id = $1 AND status = 'destroyed')",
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
        let kek_ref = self.provision_tenant(tx).await?;
        let key = DataKey::generate()?;
        let context = WrapContext {
            tenant_id,
            purpose,
            version,
        };
        let wrapped = self.kek.wrap(&kek_ref, &context, &key).await?;
        let inserted: Option<i32> = sqlx::query_scalar(
            "INSERT INTO tenant_data_keys (tenant_id, purpose, version, status, kek_id, wrapped_key) \
             VALUES ($1, $2, $3, 'active', $4, $5) ON CONFLICT DO NOTHING RETURNING version",
        )
        .bind(tenant_id)
        .bind(purpose.as_str())
        .bind(version_to_db(version)?)
        .bind(&kek_ref)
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

/// A field without a row binding could be swapped with any other row's value (security review).
fn check_row(field: &FieldRef<'_>) -> Result<(), SecretsError> {
    if field.row.is_empty() {
        tracing::error!(
            table = field.table,
            column = field.column,
            "field encryption needs a row binding"
        );
        return Err(SecretsError::Rejected);
    }
    Ok(())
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

pub(crate) fn db_error(error: sqlx::Error) -> SecretsError {
    let error = DbError::from(error);
    tracing::error!(
        sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
        "data key query failed"
    );
    SecretsError::Db(error)
}
