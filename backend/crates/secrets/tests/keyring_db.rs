//! Keyring + audit hook against a real PostgreSQL (db::testing harness, real `app_user` / `app_worker`
//! roles, real RLS). Synthetic values only. Card T-0109 acceptance: tamper/move detection, shred makes
//! data unreadable, rotation keeps old data readable, lifecycle guarded in the database.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{DefaultRole, Principal, Registry};
use audit::pii::{AuditPii, PiiChange};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::testing::TestDb;
use kernel::{TenantContext, TenantId, UserId};
use secrets::kek::WrapContext;
use secrets::{
    ColumnRef, FieldRef, Kek, KekError, KeyPurpose, Keyring, KeyringConfig, LocalKek, SecretName,
    SecretsError, ShredOutcome, cipher,
};
use serde_json::json;
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS]);

const PEOPLE_ID: &str = "national_id_enc";
const PEOPLE_IBAN: &str = "iban_enc";
const VALUE: &[u8] = b"SYNTHETIC-1000000001";

fn keyring(seed: u8) -> Keyring {
    Keyring::new(Arc::new(LocalKek::for_tests(seed)))
}

fn field<'a>(column: &'a str, row: &'a Uuid) -> FieldRef<'a> {
    FieldRef {
        table: "synthetic_people",
        column,
        row: row.as_bytes(),
    }
}

async fn make_tenant(db: &TestDb) -> TenantContext {
    let tenant_id = TenantId::generate();
    sqlx::query("INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, 'Synthetic', 'Synthetic')")
        .bind(tenant_id.as_uuid())
        .execute(db.migrator())
        .await
        .unwrap();
    TenantContext { tenant_id }
}

async fn seal(db: &TestDb, keys: &Keyring, tenant: &TenantContext, row: &Uuid) -> Vec<u8> {
    let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
    let sealed = keys
        .seal_field(&mut tx, field(PEOPLE_ID, row), VALUE)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sealed
}

async fn open(
    db: &TestDb,
    keys: &Keyring,
    tenant: &TenantContext,
    field: FieldRef<'_>,
    ciphertext: &[u8],
) -> Result<Vec<u8>, SecretsError> {
    let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
    let result = keys
        .open_field(&mut tx, field, ciphertext)
        .await
        .map(|plaintext| plaintext.to_vec());
    tx.rollback().await.unwrap();
    result
}

/// (purpose, version, status, wrapped_key is null) rows of the tenant, read through RLS.
async fn key_rows(db: &TestDb, tenant: &TenantContext) -> Vec<(String, i32, String, bool)> {
    let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
    let rows = sqlx::query_as(
        "SELECT purpose, version, status, wrapped_key IS NULL FROM tenant_data_keys ORDER BY purpose, version",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows
}

async fn audit_actions(db: &TestDb, tenant: &TenantContext) -> Vec<String> {
    let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
    let rows = sqlx::query_scalar("SELECT action FROM audit_events ORDER BY occurred_at, id")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    rows
}

/// A tenant with its default roles and one active company-wide owner (the shred requester).
async fn tenant_with_owner(db: &TestDb) -> (TenantContext, Principal) {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    (tenant, owner)
}

/// Crypto-shred as the tenant-deletion job does it: worker role, requested by `requester`.
async fn shred(
    db: &TestDb,
    keys: &Keyring,
    tenant: &TenantContext,
    requester: UserId,
) -> Result<ShredOutcome, SecretsError> {
    let mut tx = db.app_worker().begin_tenant(tenant).await.unwrap();
    let result = keys
        .shred_tenant(&mut tx, requester, &RequestMeta::default())
        .await;
    tx.commit().await.unwrap();
    result
}

fn sqlstate(error: &sqlx::Error) -> String {
    error
        .as_database_error()
        .and_then(|error| error.code())
        .map(|code| code.into_owned())
        .unwrap_or_default()
}

fn admin() -> (Actor, RequestMeta) {
    (
        Actor::User {
            user_id: UserId::generate(),
            membership_id: Some(Uuid::now_v7()),
        },
        RequestMeta::default(),
    )
}

#[tokio::test]
async fn first_use_creates_a_wrapped_key_and_the_round_trip_works() {
    let db = TestDb::create().await;
    let tenant = make_tenant(&db).await;
    let keys = keyring(1);
    let row = Uuid::now_v7();

    let sealed = seal(&db, &keys, &tenant, &row).await;
    assert!(!sealed.windows(VALUE.len()).any(|w| w == VALUE));
    assert_eq!(cipher::key_version(&sealed).unwrap(), 1);
    assert_eq!(
        open(&db, &keys, &tenant, field(PEOPLE_ID, &row), &sealed)
            .await
            .unwrap(),
        VALUE
    );
    // A second keyring (another process) with the same KEK opens it too: nothing lives only in memory.
    assert_eq!(
        open(&db, &keyring(1), &tenant, field(PEOPLE_ID, &row), &sealed)
            .await
            .unwrap(),
        VALUE
    );
    assert_eq!(
        key_rows(&db, &tenant).await,
        vec![("field_enc".to_owned(), 1, "active".to_owned(), false)]
    );
    assert_eq!(
        audit_actions(&db, &tenant).await,
        vec!["secrets.data_key.create"]
    );

    // The stored row holds only the wrapped key: 61 bytes of LocalKek format, counter = 1.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let (len, encryptions, kek_id): (i32, i64, String) = sqlx::query_as(
        "SELECT octet_length(wrapped_key), encryptions, kek_id FROM tenant_data_keys",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!((len, encryptions), (61, 1));
    // Wrapped by the tenant's own KEK, registered once in tenant_keks.
    assert!(kek_id.starts_with("local:") && kek_id.ends_with(&tenant.tenant_id.to_string()));
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    assert_eq!(keys.provision_tenant(&mut tx).await.unwrap(), kek_id);
    let registered: Vec<(String, String)> =
        sqlx::query_as("SELECT kek_ref, status FROM tenant_keks")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(registered, vec![(kek_id, "active".to_owned())]);
    // A field without a row binding is refused.
    assert!(matches!(
        keys.seal_field(
            &mut tx,
            FieldRef {
                table: "synthetic_people",
                column: PEOPLE_ID,
                row: b"",
            },
            VALUE
        )
        .await,
        Err(SecretsError::Rejected)
    ));
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn tampered_or_moved_ciphertexts_are_rejected() {
    let db = TestDb::create().await;
    let tenant_a = make_tenant(&db).await;
    let tenant_b = make_tenant(&db).await;
    let keys = keyring(1);
    let row = Uuid::now_v7();
    let sealed = seal(&db, &keys, &tenant_a, &row).await;
    // Tenant B has its own key version 1, so "version 1" exists there too.
    seal(&db, &keys, &tenant_b, &Uuid::now_v7()).await;

    let other_row = Uuid::now_v7();
    for (tenant, target) in [
        (&tenant_a, field(PEOPLE_IBAN, &row)),     // other column
        (&tenant_a, field(PEOPLE_ID, &other_row)), // other row
        (&tenant_b, field(PEOPLE_ID, &row)),       // other tenant
    ] {
        assert!(matches!(
            open(&db, &keys, tenant, target, &sealed).await,
            Err(SecretsError::Rejected)
        ));
    }
    let mut tampered = sealed.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x80;
    assert!(matches!(
        open(&db, &keys, &tenant_a, field(PEOPLE_ID, &row), &tampered).await,
        Err(SecretsError::Rejected)
    ));
    // A forged header naming a version the tenant does not have.
    let mut forged = sealed.clone();
    forged[1..5].copy_from_slice(&9u32.to_be_bytes());
    assert!(matches!(
        open(&db, &keys, &tenant_a, field(PEOPLE_ID, &row), &forged).await,
        Err(SecretsError::Rejected)
    ));
    // A wrapped key copied from tenant A's row into tenant B's row does not unwrap there.
    let mut tx = db.app_user().begin_tenant(&tenant_a).await.unwrap();
    let a_wrapped: Vec<u8> =
        sqlx::query_scalar("SELECT wrapped_key FROM tenant_data_keys WHERE version = 1")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &tenant_b)
        .await
        .unwrap();
    sqlx::query("ALTER TABLE tenant_data_keys DISABLE TRIGGER tenant_data_keys_lifecycle_row")
        .execute(&mut *owner)
        .await
        .unwrap();
    sqlx::query("UPDATE tenant_data_keys SET wrapped_key = $1 WHERE version = 1")
        .bind(&a_wrapped)
        .execute(&mut *owner)
        .await
        .unwrap();
    sqlx::query("ALTER TABLE tenant_data_keys ENABLE TRIGGER tenant_data_keys_lifecycle_row")
        .execute(&mut *owner)
        .await
        .unwrap();
    owner.commit().await.unwrap();
    let b_value = {
        let mut tx = db.app_user().begin_tenant(&tenant_b).await.unwrap();
        let result = keyring(1)
            .seal_field(&mut tx, field(PEOPLE_ID, &row), VALUE)
            .await;
        tx.rollback().await.unwrap();
        result
    };
    assert!(matches!(
        b_value,
        Err(SecretsError::Kek(secrets::KekError::Rejected))
    ));
    db.drop_database().await;
}

#[tokio::test]
async fn another_kek_is_reported_as_a_configuration_error() {
    let db = TestDb::create().await;
    let tenant = make_tenant(&db).await;
    let row = Uuid::now_v7();
    let sealed = seal(&db, &keyring(1), &tenant, &row).await;
    assert!(matches!(
        open(&db, &keyring(2), &tenant, field(PEOPLE_ID, &row), &sealed).await,
        Err(SecretsError::ForeignKek)
    ));
    db.drop_database().await;
}

#[tokio::test]
async fn rotation_keeps_old_data_readable_and_new_data_uses_the_new_version() {
    let db = TestDb::create().await;
    let tenant = make_tenant(&db).await;
    let keys = keyring(1);
    let (actor, meta) = admin();
    let old_row = Uuid::now_v7();
    let old = seal(&db, &keys, &tenant, &old_row).await;

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let version = keys
        .rotate(&mut tx, KeyPurpose::FieldEncryption, &actor, &meta)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(version, 2);

    let new_row = Uuid::now_v7();
    let new = seal(&db, &keys, &tenant, &new_row).await;
    assert_eq!(cipher::key_version(&new).unwrap(), 2);
    for (row, sealed) in [(&old_row, &old), (&new_row, &new)] {
        // A fresh keyring: nothing comes from the cache.
        assert_eq!(
            open(&db, &keyring(1), &tenant, field(PEOPLE_ID, row), sealed)
                .await
                .unwrap(),
            VALUE
        );
    }
    assert_eq!(
        key_rows(&db, &tenant).await,
        vec![
            ("field_enc".to_owned(), 1, "decrypt_only".to_owned(), false),
            ("field_enc".to_owned(), 2, "active".to_owned(), false),
        ]
    );
    assert_eq!(
        audit_actions(&db, &tenant).await,
        vec!["secrets.data_key.create", "secrets.data_key.rotate"]
    );
    db.drop_database().await;
}

#[tokio::test]
async fn the_nonce_budget_forces_a_rotation() {
    let db = TestDb::create().await;
    let tenant = make_tenant(&db).await;
    let keys = Keyring::with_config(
        Arc::new(LocalKek::for_tests(1)),
        KeyringConfig {
            max_encryptions_per_key: 2,
            ..KeyringConfig::default()
        },
    );
    let versions = {
        let mut versions = Vec::new();
        for _ in 0..5 {
            let sealed = seal(&db, &keys, &tenant, &Uuid::now_v7()).await;
            versions.push(cipher::key_version(&sealed).unwrap());
        }
        versions
    };
    assert_eq!(versions, vec![1, 1, 2, 2, 3]);
    db.drop_database().await;
}

#[tokio::test]
async fn shredding_makes_every_value_unreadable_for_good() {
    let db = TestDb::create().await;
    let (tenant, owner) = tenant_with_owner(&db).await;
    let other = make_tenant(&db).await;
    let kek = Arc::new(LocalKek::for_tests(1));
    let keys = Keyring::new(kek.clone());
    let row = Uuid::now_v7();
    let sealed = seal(&db, &keys, &tenant, &row).await;
    let other_row = Uuid::now_v7();
    let other_sealed = seal(&db, &keys, &other, &other_row).await;
    // The keyring has the key cached; a second process has it cached too.
    let second = keyring(1);
    open(&db, &second, &tenant, field(PEOPLE_ID, &row), &sealed)
        .await
        .unwrap();
    // A "backup" taken before the shred: the wrapped key and the tenant KEK reference.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let (kek_ref, backup_wrapped): (String, Vec<u8>) =
        sqlx::query_as("SELECT kek_id, wrapped_key FROM tenant_data_keys WHERE version = 1")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    let backup_context = WrapContext {
        tenant_id: *tenant.tenant_id.as_uuid(),
        purpose: KeyPurpose::FieldEncryption,
        version: 1,
    };

    let outcome = shred(&db, &keys, &tenant, owner.user_id).await.unwrap();
    assert_eq!(
        outcome,
        ShredOutcome {
            versions_destroyed: 1,
            kek_scheduled_for_deletion: true
        }
    );

    for keyring in [&keys, &second] {
        assert!(matches!(
            open(&db, keyring, &tenant, field(PEOPLE_ID, &row), &sealed).await,
            Err(SecretsError::Shredded)
        ));
    }
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    assert!(matches!(
        keys.seal_field(&mut tx, field(PEOPLE_ID, &row), VALUE)
            .await,
        Err(SecretsError::Shredded)
    ));
    assert!(matches!(
        keys.blind_index(
            &mut tx,
            ColumnRef {
                table: "synthetic_people",
                column: "national_id_bidx"
            },
            b"1000000001"
        )
        .await,
        Err(SecretsError::Shredded)
    ));
    tx.rollback().await.unwrap();
    assert!(
        key_rows(&db, &tenant)
            .await
            .iter()
            .all(|(_, _, status, gone)| status == "destroyed" && *gone)
    );
    // Idempotent (no second audit row), and the other tenant is untouched.
    assert_eq!(
        shred(&db, &keys, &tenant, owner.user_id)
            .await
            .unwrap()
            .versions_destroyed,
        0
    );
    assert_eq!(
        audit_actions(&db, &tenant)
            .await
            .iter()
            .filter(|action| *action == "security_alert.data_key.destroy")
            .count(),
        1
    );
    assert_eq!(
        open(
            &db,
            &keys,
            &other,
            field(PEOPLE_ID, &other_row),
            &other_sealed
        )
        .await
        .unwrap(),
        VALUE
    );

    // Backups: until the tenant KEK is deleted, the backup copy still unwraps (the honest limit of
    // a DB-only shred) ...
    assert!(
        kek.unwrap(&kek_ref, &backup_context, &backup_wrapped)
            .await
            .is_ok()
    );
    // ... then the worker schedules the KMS deletion (once) and the backup copy is dead too.
    let mut tx = db.app_worker().begin_tenant(&tenant).await.unwrap();
    assert_eq!(keys.schedule_kek_deletion(&mut tx).await.unwrap(), Some(7));
    tx.commit().await.unwrap();
    assert_eq!(
        kek.unwrap(&kek_ref, &backup_context, &backup_wrapped)
            .await
            .unwrap_err(),
        KekError::Disabled
    );
    let mut tx = db.app_worker().begin_tenant(&tenant).await.unwrap();
    assert_eq!(keys.schedule_kek_deletion(&mut tx).await.unwrap(), None);
    let (status, waiting_days): (String, f64) = sqlx::query_as(
        "SELECT status, extract(epoch FROM deletion_due_at - deletion_requested_at)::float8 / 86400 \
         FROM tenant_keks",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!((status.as_str(), waiting_days), ("shredded", 7.0));
    db.drop_database().await;
}

#[tokio::test]
async fn only_the_door_shreds_and_only_for_an_active_owner() {
    let db = TestDb::create().await;
    let (tenant, owner) = tenant_with_owner(&db).await;
    let hr_admin =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let keys = keyring(1);
    let row = Uuid::now_v7();
    let sealed = seal(&db, &keys, &tenant, &row).await;

    // H1: no runtime role can destroy a key or touch the KEK row directly, nor call the door as app_user.
    let refused = [
        "UPDATE tenant_data_keys SET status = 'destroyed', wrapped_key = NULL, destroyed_at = clock_timestamp()",
        "UPDATE tenant_data_keys SET wrapped_key = NULL",
        "UPDATE tenant_data_keys SET status = 'destroyed'",
        "UPDATE tenant_keks SET status = 'shredded', shredded_at = clock_timestamp()",
        "INSERT INTO tenant_keks (tenant_id, kek_ref) VALUES (current_setting('app.tenant_id')::uuid, 'x')",
        "DELETE FROM tenant_keks",
        "SELECT secrets_record_kek_deletion(7)",
    ];
    for (name, role_db) in [("app_user", db.app_user()), ("app_worker", db.app_worker())] {
        for sql in refused {
            let mut tx = role_db.begin_tenant(&tenant).await.unwrap();
            let error = sqlx::query(sql).execute(&mut *tx).await;
            tx.rollback().await.unwrap();
            let error = match error {
                Err(error) => error,
                Ok(_) if sql.starts_with("SELECT") && name == "app_worker" => continue,
                Ok(_) => panic!("{name}: {sql} must be refused"),
            };
            assert_eq!(sqlstate(&error), "42501", "{name}: {sql}");
        }
    }
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let error = sqlx::query("SELECT * FROM secrets_shred_tenant($1, NULL)")
        .bind(owner.user_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap_err();
    tx.rollback().await.unwrap();
    assert_eq!(sqlstate(&error), "42501", "app_user may not call the door");

    // The door: only an active company-wide owner of THIS tenant.
    let (other_tenant, other_owner) = tenant_with_owner(&db).await;
    for requester in [hr_admin.user_id, UserId::generate(), other_owner.user_id] {
        assert!(matches!(
            shred(&db, &keys, &tenant, requester).await,
            Err(SecretsError::Forbidden)
        ));
    }
    access::testing::set_membership_status(db.app_user(), &owner, "suspended").await;
    assert!(matches!(
        shred(&db, &keys, &tenant, owner.user_id).await,
        Err(SecretsError::Forbidden)
    ));
    // Nothing was destroyed by the refusals.
    assert_eq!(
        open(&db, &keys, &tenant, field(PEOPLE_ID, &row), &sealed)
            .await
            .unwrap(),
        VALUE
    );
    assert!(
        !audit_actions(&db, &tenant)
            .await
            .contains(&"security_alert.data_key.destroy".to_owned())
    );

    // A tenant shredded before it ever had a key: tombstone without a KMS key, no key ever after.
    let outcome = shred(&db, &keys, &other_tenant, other_owner.user_id)
        .await
        .unwrap();
    assert_eq!(
        outcome,
        ShredOutcome {
            versions_destroyed: 0,
            kek_scheduled_for_deletion: false
        }
    );
    let mut tx = db.app_user().begin_tenant(&other_tenant).await.unwrap();
    assert!(matches!(
        keys.seal_field(&mut tx, field(PEOPLE_ID, &row), VALUE)
            .await,
        Err(SecretsError::Shredded)
    ));
    tx.rollback().await.unwrap();
    let mut tx = db.app_worker().begin_tenant(&other_tenant).await.unwrap();
    assert_eq!(keys.schedule_kek_deletion(&mut tx).await.unwrap(), None);
    tx.rollback().await.unwrap();
    let actions = audit_actions(&db, &other_tenant).await;
    assert!(actions.contains(&"security_alert.data_key.destroy".to_owned()));
    db.drop_database().await;
}

#[tokio::test]
async fn the_database_guards_the_key_lifecycle_for_every_role() {
    let db = TestDb::create().await;
    let (tenant, owner) = tenant_with_owner(&db).await;
    let keys = keyring(1);
    seal(&db, &keys, &tenant, &Uuid::now_v7()).await;

    // Runtime roles: no DELETE, no change of identity columns, no un-destroy, no second active key.
    let refused = [
        "DELETE FROM tenant_data_keys",
        "UPDATE tenant_data_keys SET version = 5",
        "UPDATE tenant_data_keys SET kek_id = 'other'",
        "UPDATE tenant_data_keys SET encryptions = 0",
        "UPDATE tenant_data_keys SET wrapped_key = decode(repeat('00', 61), 'hex')",
        "INSERT INTO tenant_data_keys (tenant_id, purpose, version, status, kek_id, wrapped_key) \
         SELECT tenant_id, 'field_enc', 2, 'active', kek_id, wrapped_key FROM tenant_data_keys",
        "INSERT INTO tenant_data_keys (tenant_id, purpose, version, status, kek_id, wrapped_key) \
         SELECT tenant_id, 'blind_index', 1, 'decrypt_only', kek_id, wrapped_key FROM tenant_data_keys",
        // A data key must be wrapped by the tenant's own KEK.
        "INSERT INTO tenant_data_keys (tenant_id, purpose, version, status, kek_id, wrapped_key) \
         SELECT tenant_id, 'blind_index', 1, 'active', 'local:other/tenant/x', wrapped_key FROM tenant_data_keys",
    ];
    for role_db in [db.app_user(), db.app_worker()] {
        for sql in refused {
            let mut tx = role_db.begin_tenant(&tenant).await.unwrap();
            assert!(
                sqlx::query(sql).execute(&mut *tx).await.is_err(),
                "{sql} must be refused"
            );
            tx.rollback().await.unwrap();
        }
    }

    // After a shred: a destroyed row is final and no new key can be inserted, even by the owner
    // (the table owner, not the tenant owner); the KEK tombstone is final too.
    shred(&db, &keys, &tenant, owner.user_id).await.unwrap();
    for sql in [
        "UPDATE tenant_data_keys SET status = 'active', destroyed_at = NULL, wrapped_key = decode(repeat('00', 61), 'hex')",
        "DELETE FROM tenant_data_keys",
        "INSERT INTO tenant_data_keys (tenant_id, purpose, version, status, kek_id, wrapped_key) \
         VALUES (current_setting('app.tenant_id')::uuid, 'field_enc', 9, 'active', 'x', decode(repeat('00', 61), 'hex'))",
        "UPDATE tenant_keks SET status = 'active', shredded_at = NULL",
        "DELETE FROM tenant_keks",
    ] {
        let mut owner = db::testing::owner_tenant_tx(db.migrator(), &tenant)
            .await
            .unwrap();
        assert!(
            sqlx::query(sql).execute(&mut *owner).await.is_err(),
            "owner: {sql} must be refused"
        );
        owner.rollback().await.unwrap();
    }
    db.drop_database().await;
}

#[tokio::test]
async fn blind_indexes_use_their_own_key_and_survive_a_rotation() {
    let db = TestDb::create().await;
    let tenant_a = make_tenant(&db).await;
    let tenant_b = make_tenant(&db).await;
    let keys = keyring(1);
    let (actor, meta) = admin();
    let column = ColumnRef {
        table: "synthetic_people",
        column: "national_id_bidx",
    };

    let mut tx = db.app_user().begin_tenant(&tenant_a).await.unwrap();
    let first = keys
        .blind_index(&mut tx, column, b"1000000001")
        .await
        .unwrap();
    assert_eq!(
        first,
        keys.blind_index(&mut tx, column, b"1000000001")
            .await
            .unwrap()
    );
    assert_ne!(
        first,
        keys.blind_index(&mut tx, column, b"1000000002")
            .await
            .unwrap()
    );
    tx.commit().await.unwrap();
    // Only a blind_index key exists: it is not the field key.
    assert_eq!(
        key_rows(&db, &tenant_a).await,
        vec![("blind_index".to_owned(), 1, "active".to_owned(), false)]
    );

    let mut tx = db.app_user().begin_tenant(&tenant_b).await.unwrap();
    assert_ne!(
        first.mac,
        keys.blind_index(&mut tx, column, b"1000000001")
            .await
            .unwrap()
            .mac
    );
    tx.commit().await.unwrap();

    let mut tx = db.app_user().begin_tenant(&tenant_a).await.unwrap();
    keys.rotate(&mut tx, KeyPurpose::BlindIndex, &actor, &meta)
        .await
        .unwrap();
    let candidates = keys
        .blind_index_candidates(&mut tx, column, b"1000000001")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(candidates.len(), 2);
    assert_eq!(candidates[0].key_version, 2);
    assert_eq!(
        candidates[1], first,
        "rows indexed before the rotation still match"
    );
    db.drop_database().await;
}

const PII_UPDATE: Action = Action::new("synthetic.person.update");

#[tokio::test]
async fn audit_pii_values_are_stored_encrypted_and_bound_to_their_event() {
    let db = TestDb::create().await;
    let (tenant, principal) = tenant_with_owner(&db).await;
    let keys = keyring(1);
    let actor = Actor::from_principal(&principal);
    let entity = Uuid::now_v7();
    let event = |entity_id| AuditEvent {
        action: PII_UPDATE,
        entity_type: "synthetic_person",
        entity_id: Some(entity_id),
        before: Some(json!({"status": "old"})),
        after: Some(json!({"status": "new"})),
    };
    let pii = PiiChange {
        before: Some(
            json!({"name": "SYNTHETIC-OLD", "city": "same", "api_token": "SYNTHETIC-TOKEN"}),
        ),
        after: Some(
            json!({"name": "SYNTHETIC-NEW", "city": "same", "api_token": "SYNTHETIC-TOKEN-2"}),
        ),
    };

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let id = audit::pii::record_with_pii(
        &mut tx,
        &keys,
        &actor,
        &RequestMeta::default(),
        event(entity),
        pii,
    )
    .await
    .unwrap();
    let other = audit::pii::record_with_pii(
        &mut tx,
        &keys,
        &actor,
        &RequestMeta::default(),
        event(Uuid::now_v7()),
        PiiChange {
            before: None,
            after: Some(json!({"name": "SYNTHETIC-OTHER"})),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    // In the database: ciphertext only, no plaintext anywhere in the row.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let row: String =
        sqlx::query_scalar("SELECT to_jsonb(e)::text FROM audit_events e WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert!(!row.contains("SYNTHETIC"), "{row}");
    let values = audit::pii::read_pii(&mut tx, &keys, id).await.unwrap();
    tx.rollback().await.unwrap();
    // Only changed fields, credentials masked (never stored, even encrypted).
    assert_eq!(
        values,
        AuditPii::Values(PiiChange {
            before: Some(json!({"name": "SYNTHETIC-OLD", "api_token": "[REDACTED]"})),
            after: Some(json!({"name": "SYNTHETIC-NEW", "api_token": "[CHANGED]"})),
        })
    );

    // A ciphertext copied into another event of the same tenant does not open there.
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    let forged: Uuid = sqlx::query_scalar(
        "INSERT INTO audit_events (tenant_id, actor_kind, actor_user_id, action, entity_type, entity_id, \
                                   after_pii_enc, pii_key_version) \
         SELECT tenant_id, actor_kind, actor_user_id, action, entity_type, $2, before_pii_enc, pii_key_version \
         FROM audit_events WHERE id = $1 RETURNING id",
    )
    .bind(id)
    .bind(Uuid::now_v7())
    .fetch_one(&mut *owner)
    .await
    .unwrap();
    owner.commit().await.unwrap();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    assert!(audit::pii::read_pii(&mut tx, &keys, forged).await.is_err());
    assert!(matches!(
        audit::pii::read_pii(&mut tx, &keys, other).await.unwrap(),
        AuditPii::Values(_)
    ));
    // An event without PII.
    let plain = audit::record(
        &mut tx,
        &actor,
        &RequestMeta::default(),
        AuditEvent {
            before: None,
            after: None,
            ..event(entity)
        },
    )
    .await
    .unwrap();
    assert_eq!(
        audit::pii::read_pii(&mut tx, &keys, plain).await.unwrap(),
        AuditPii::NotRecorded
    );
    tx.commit().await.unwrap();

    // Crypto-shred: the skeleton stays, the values are gone.
    shred(&db, &keys, &tenant, principal.user_id).await.unwrap();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    assert_eq!(
        audit::pii::read_pii(&mut tx, &keys, id).await.unwrap(),
        AuditPii::Shredded
    );
    tx.commit().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn tenant_rls_hides_other_tenants_keys() {
    let db = TestDb::create().await;
    let tenant_a = make_tenant(&db).await;
    let tenant_b = make_tenant(&db).await;
    let keys = keyring(1);
    seal(&db, &keys, &tenant_a, &Uuid::now_v7()).await;
    seal(&db, &keys, &tenant_b, &Uuid::now_v7()).await;
    for role_db in [db.app_user(), db.app_worker()] {
        let mut tx = role_db.begin_tenant(&tenant_a).await.unwrap();
        let tenants: Vec<Uuid> =
            sqlx::query_scalar("SELECT DISTINCT tenant_id FROM tenant_data_keys")
                .fetch_all(&mut *tx)
                .await
                .unwrap();
        tx.rollback().await.unwrap();
        assert_eq!(tenants, vec![*tenant_a.tenant_id.as_uuid()]);
    }
    db.drop_database().await;
}

#[tokio::test]
async fn the_secrets_store_puts_gets_and_revokes_with_audit() {
    let db = TestDb::create().await;
    let (tenant, owner) = tenant_with_owner(&db).await;
    let other = make_tenant(&db).await;
    let keys = keyring(1);
    let actor = Actor::from_principal(&owner);
    let meta = RequestMeta::default();
    let name = SecretName::new("jisr.session").unwrap();
    let other_name = SecretName::new("clickup.token").unwrap();

    let mut tx = db.app_worker().begin_tenant(&tenant).await.unwrap();
    assert!(
        keys.get_secret(&mut tx, &name, &actor, &meta)
            .await
            .unwrap()
            .is_none()
    );
    for (value, version) in [(b"SYNTHETIC-SESSION-1", 1), (b"SYNTHETIC-SESSION-2", 2)] {
        assert_eq!(
            keys.put_secret(&mut tx, &name, value, &actor, &meta)
                .await
                .unwrap(),
            version
        );
    }
    keys.put_secret(&mut tx, &other_name, b"SYNTHETIC-TOKEN", &actor, &meta)
        .await
        .unwrap();
    assert_eq!(
        keys.get_secret(&mut tx, &name, &actor, &meta)
            .await
            .unwrap()
            .unwrap()
            .as_slice(),
        b"SYNTHETIC-SESSION-2"
    );
    tx.commit().await.unwrap();

    // Stored: ciphertext only; the old version is erased.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let rows: Vec<(String, i32, String, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT name, version, status, ciphertext FROM tenant_secrets ORDER BY name, version",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!((rows[1].2.as_str(), rows[1].3.is_none()), ("revoked", true));
    for ciphertext in rows.iter().filter_map(|row| row.3.as_ref()) {
        assert!(!ciphertext.windows(9).any(|w| w == b"SYNTHETIC"));
    }
    let moved: Vec<u8> = sqlx::query_scalar(
        "SELECT ciphertext FROM tenant_secrets WHERE name = 'jisr.session' AND status = 'active'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    // A ciphertext moved to another name does not open there (AAD binds name + version).
    let mut owner_tx = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    for sql in [
        "ALTER TABLE tenant_secrets DISABLE TRIGGER tenant_secrets_lifecycle_row",
        "UPDATE tenant_secrets SET ciphertext = $1 WHERE name = 'clickup.token'",
        "ALTER TABLE tenant_secrets ENABLE TRIGGER tenant_secrets_lifecycle_row",
    ] {
        let query = sqlx::query(sql);
        let query = if sql.contains("$1") {
            query.bind(&moved)
        } else {
            query
        };
        query.execute(&mut *owner_tx).await.unwrap();
    }
    owner_tx.commit().await.unwrap();
    let mut tx = db.app_worker().begin_tenant(&tenant).await.unwrap();
    assert!(matches!(
        keys.get_secret(&mut tx, &other_name, &actor, &meta).await,
        Err(SecretsError::Rejected)
    ));
    // Revoke: erased, final; a second revoke finds nothing.
    assert!(
        keys.revoke_secret(&mut tx, &name, &actor, &meta)
            .await
            .unwrap()
    );
    assert!(
        !keys
            .revoke_secret(&mut tx, &name, &actor, &meta)
            .await
            .unwrap()
    );
    assert!(
        keys.get_secret(&mut tx, &name, &actor, &meta)
            .await
            .unwrap()
            .is_none()
    );
    tx.commit().await.unwrap();

    // Another tenant sees nothing of it.
    let mut tx = db.app_worker().begin_tenant(&other).await.unwrap();
    assert!(
        keys.get_secret(&mut tx, &other_name, &actor, &meta)
            .await
            .unwrap()
            .is_none()
    );
    tx.rollback().await.unwrap();

    // The database refuses un-revoking, rewriting and deleting, for both runtime roles.
    for role_db in [db.app_user(), db.app_worker()] {
        for sql in [
            "UPDATE tenant_secrets SET status = 'active', revoked_at = NULL, \
             ciphertext = decode(repeat('00', 40), 'hex') WHERE status = 'revoked'",
            "UPDATE tenant_secrets SET ciphertext = decode(repeat('00', 40), 'hex') WHERE status = 'active'",
            "DELETE FROM tenant_secrets",
        ] {
            let mut tx = role_db.begin_tenant(&tenant).await.unwrap();
            let result = sqlx::query(sql).execute(&mut *tx).await;
            tx.rollback().await.unwrap();
            assert_eq!(sqlstate(&result.unwrap_err()), "42501", "{sql}");
        }
    }

    // Audit: names and versions only, every read included.
    let actions = audit_actions(&db, &tenant).await;
    for action in [
        "secrets.secret.create",
        "secrets.secret.read",
        "secrets.secret.revoke",
    ] {
        assert!(
            actions.contains(&action.to_owned()),
            "{action}: {actions:?}"
        );
    }
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let audit_text: String = sqlx::query_scalar(
        "SELECT string_agg(coalesce(after_data::text, ''), ' ') FROM audit_events \
         WHERE entity_type = 'tenant_secret'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert!(audit_text.contains("jisr.session") && !audit_text.contains("SYNTHETIC"));

    // A crypto-shred takes the secrets with it.
    let mut tx = db.app_worker().begin_tenant(&tenant).await.unwrap();
    keys.put_secret(&mut tx, &name, b"SYNTHETIC-SESSION-3", &actor, &meta)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    shred(&db, &keys, &tenant, owner.user_id).await.unwrap();
    let mut tx = db.app_worker().begin_tenant(&tenant).await.unwrap();
    assert!(matches!(
        keys.get_secret(&mut tx, &name, &actor, &meta).await,
        Err(SecretsError::Shredded)
    ));
    assert!(matches!(
        keys.put_secret(&mut tx, &name, b"x", &actor, &meta).await,
        Err(SecretsError::Shredded)
    ));
    tx.rollback().await.unwrap();
    db.drop_database().await;
}
