//! Phase 2 schema A (T-0090): tenancy, access and audit tables beyond the generic isolation suite
//! (tests/isolation.rs covers read/write isolation and the missing-tenant case for them through
//! TENANT_TABLES). Here: audit_events is append-only for every role, database-managed columns,
//! typed settings, legal-entity formats, default roles + scoped role assignments, composite FKs.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

mod common;

use common::{Tenant, owner_tx, seed_tenant};
use db::testing::TestDb;
use db::{DbError, roles};
use sqlx::PgConnection;
use uuid::Uuid;

const PRIVILEGE_OR_RLS: &str = "42501";
const FK_VIOLATION: &str = "23503";
const UNIQUE_VIOLATION: &str = "23505";
const CHECK_VIOLATION: &str = "23514";

/// Runs `sql` (binds `$1` tenant, `$2` user, `$3` membership of `tenant`) inside a savepoint and
/// returns rows affected or the SQLSTATE; the transaction stays usable.
async fn attempt(tx: &mut PgConnection, sql: &'static str, tenant: &Tenant) -> Result<u64, String> {
    sqlx::query("SAVEPOINT attempt")
        .execute(&mut *tx)
        .await
        .unwrap();
    let result = sqlx::query(sql)
        .bind(tenant.id)
        .bind(tenant.user_id)
        .bind(tenant.membership_id)
        .execute(&mut *tx)
        .await;
    sqlx::query("ROLLBACK TO SAVEPOINT attempt")
        .execute(&mut *tx)
        .await
        .unwrap();
    result
        .map(|done| done.rows_affected())
        .map_err(|error| DbError::from(error).sqlstate().unwrap_or_default())
}

/// Runs `sql` for real (no savepoint) and expects success.
async fn run(tx: &mut PgConnection, sql: &'static str, tenant: &Tenant) -> u64 {
    sqlx::query(sql)
        .bind(tenant.id)
        .bind(tenant.user_id)
        .bind(tenant.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap_or_else(|error| panic!("`{sql}`: {error}"))
        .rows_affected()
}

const INSERT_PII_EVENT: &str = "INSERT INTO audit_events (tenant_id, actor_kind, actor_user_id, actor_membership_id, \
     action, entity_type, entity_id, before_pii_enc, after_pii_enc, pii_key_version, request_id, ip) \
     VALUES ($1, 'USER', $2, $3, 'tenancy.legal_entity.update', 'legal_entity', $3, \
             decode(repeat('ab', 40), 'hex'), decode(repeat('cd', 40), 'hex'), 1, $3, '192.0.2.10')";

/// claude-security PR #173 N3: the owner-level guard only holds while its triggers exist and fire
/// in normal (origin) replication mode; a later migration must not drop or disable them silently.
#[tokio::test]
async fn audit_append_only_triggers_exist_and_are_enabled() {
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;
    let triggers: Vec<(String, String)> = sqlx::query_as(
        "SELECT tgname::text, tgenabled::text FROM pg_trigger
         WHERE tgrelid = 'public.audit_events'::regclass AND NOT tgisinternal ORDER BY tgname",
    )
    .fetch_all(&admin)
    .await
    .unwrap();
    assert_eq!(
        triggers,
        [
            ("audit_events_append_only_row".to_owned(), "O".to_owned()),
            (
                "audit_events_append_only_truncate".to_owned(),
                "O".to_owned()
            ),
        ]
    );
    admin.close().await;
    db.drop_database().await;
}

#[tokio::test]
async fn audit_events_are_append_only_for_every_role_including_the_owner() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;

    // 1. No app role holds UPDATE / DELETE / TRUNCATE on audit_events (table or column level).
    let admin = db.admin_pool().await;
    for role in [roles::USER, roles::WORKER, roles::DEFINER, roles::MIGRATOR] {
        let (table_write, column_update): (bool, bool) = sqlx::query_as(
            "SELECT has_table_privilege($1, 'public.audit_events', 'UPDATE, DELETE, TRUNCATE'),
                    has_any_column_privilege($1, 'public.audit_events', 'UPDATE')",
        )
        .bind(role)
        .fetch_one(&admin)
        .await
        .unwrap();
        if role == roles::MIGRATOR {
            assert!(table_write, "sanity: the owner holds every privilege");
        } else {
            assert!(
                !table_write && !column_update,
                "{role} may change audit_events"
            );
        }
    }
    admin.close().await;

    // 2. The runtime roles: append and read work; UPDATE / DELETE are refused, also on own rows.
    for role_db in [db.app_user(), db.app_worker()] {
        let mut tx = role_db.begin_tenant(&a.context()).await.unwrap();
        assert_eq!(attempt(&mut tx, INSERT_PII_EVENT, &a).await, Ok(1));
        for statement in [
            "UPDATE audit_events SET action = 'platform.seed.erase' WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
            "UPDATE audit_events SET before_pii_enc = NULL WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
            "UPDATE audit_events SET occurred_at = now() WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
            "DELETE FROM audit_events WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
        ] {
            assert_eq!(
                attempt(&mut tx, statement, &a).await,
                Err(PRIVILEGE_OR_RLS.to_owned()),
                "`{statement}`"
            );
        }
        // The caller cannot choose the time of an event.
        let back_dated = attempt(
            &mut tx,
            "INSERT INTO audit_events (tenant_id, actor_kind, action, entity_type, occurred_at) \
             VALUES ($1, 'SYSTEM', 'platform.seed.create', 'seed', '2000-01-01') RETURNING $2::uuid, $3::uuid",
            &a,
        )
        .await;
        assert_eq!(back_dated, Err(PRIVILEGE_OR_RLS.to_owned()));
        tx.rollback().await.unwrap();
    }

    // 3. Even the owner (app_migrator, which bypasses grants) cannot rewrite or remove the skeleton:
    //    the trigger refuses. The one allowed UPDATE is a crypto-shred of the PII ciphertext (ADR-0013).
    let mut tx = owner_tx(db.migrator(), a.id).await;
    run(&mut tx, INSERT_PII_EVENT, &a).await;
    for statement in [
        "UPDATE audit_events SET action = 'platform.seed.erase' WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
        "UPDATE audit_events SET after_data = NULL WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
        // Shred plus a skeleton change: refused as a whole.
        "UPDATE audit_events SET before_pii_enc = NULL, after_pii_enc = NULL, pii_key_version = NULL, \
         actor_user_id = NULL, actor_kind = 'SYSTEM' WHERE entity_id = $3 AND $1 IS NOT NULL AND $2 IS NOT NULL",
        // Half a shred leaves PII behind: refused (the key version must go with the last ciphertext).
        "UPDATE audit_events SET before_pii_enc = NULL WHERE entity_id = $3 AND $1 IS NOT NULL AND $2 IS NOT NULL",
        "DELETE FROM audit_events WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
        "TRUNCATE audit_events",
    ] {
        assert_eq!(
            attempt(&mut tx, statement, &a).await,
            Err(PRIVILEGE_OR_RLS.to_owned()),
            "owner: `{statement}`"
        );
    }
    let shredded = run(
        &mut tx,
        "UPDATE audit_events SET before_pii_enc = NULL, after_pii_enc = NULL, pii_key_version = NULL \
         WHERE entity_id = $3 AND $1 IS NOT NULL AND $2 IS NOT NULL",
        &a,
    )
    .await;
    assert_eq!(shredded, 1, "crypto-shred of the PII columns is allowed");
    let skeleton: (String, Option<Uuid>, bool) = sqlx::query_as(
        "SELECT action, actor_user_id, before_pii_enc IS NULL FROM audit_events WHERE entity_id = $1",
    )
    .bind(a.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        skeleton,
        (
            "tenancy.legal_entity.update".to_owned(),
            Some(a.user_id),
            true
        ),
        "the who/what/when skeleton survives the shred"
    );
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn audit_event_shape_is_checked() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    for (case, statement) in [
        (
            "USER actor without a user",
            "INSERT INTO audit_events (tenant_id, actor_kind, action, entity_type) \
             VALUES ($1, 'USER', 'platform.seed.create', 'seed') RETURNING $2::uuid, $3::uuid",
        ),
        (
            "ciphertext without key version",
            "INSERT INTO audit_events (tenant_id, actor_kind, actor_user_id, action, entity_type, after_pii_enc) \
             VALUES ($1, 'USER', $2, 'platform.seed.create', 'seed', decode(repeat('ab', 40), 'hex')) RETURNING $3::uuid",
        ),
        (
            "key version without ciphertext",
            "INSERT INTO audit_events (tenant_id, actor_kind, actor_user_id, action, entity_type, pii_key_version) \
             VALUES ($1, 'USER', $2, 'platform.seed.create', 'seed', 1) RETURNING $3::uuid",
        ),
        (
            "before_data not an object",
            "INSERT INTO audit_events (tenant_id, actor_kind, action, entity_type, before_data) \
             VALUES ($1, 'SYSTEM', 'platform.seed.create', 'seed', '[1]') RETURNING $2::uuid, $3::uuid",
        ),
        (
            "action not a dotted code",
            "INSERT INTO audit_events (tenant_id, actor_kind, action, entity_type) \
             VALUES ($1, 'SYSTEM', 'Delete Everything', 'seed') RETURNING $2::uuid, $3::uuid",
        ),
    ] {
        assert_eq!(
            attempt(&mut tx, statement, &a).await,
            Err(CHECK_VIOLATION.to_owned()),
            "{case}"
        );
    }
    // A SYSTEM event (a job) needs no user; request id and ip are optional.
    let system = attempt(
        &mut tx,
        "INSERT INTO audit_events (tenant_id, actor_kind, action, entity_type, after_data) \
         VALUES ($1, 'SYSTEM', 'jobs.job.finish', 'job', '{\"outcome\": \"done\"}') RETURNING $2::uuid, $3::uuid",
        &a,
    )
    .await;
    assert_eq!(system, Ok(1));
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn timestamps_are_set_by_the_database_not_by_the_caller() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();

    for statement in [
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, created_at) VALUES ($1, 'س', 'x', '2000-01-01') RETURNING $2::uuid, $3::uuid",
        "INSERT INTO feature_flags (tenant_id, key, enabled, updated_at) VALUES ($1, 'x.y', true, '2000-01-01') RETURNING $2::uuid, $3::uuid",
        "UPDATE tenant_settings SET updated_at = '2000-01-01' WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
        "UPDATE roles SET code = 'admin' WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
        "UPDATE tenant_settings SET value_type = 'integer' WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
        "UPDATE role_permissions SET permission_code = 'platform.fixture.write' WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
        "DELETE FROM legal_entities WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
    ] {
        assert_eq!(
            attempt(&mut tx, statement, &a).await,
            Err(PRIVILEGE_OR_RLS.to_owned()),
            "`{statement}`"
        );
    }

    // updated_at follows an UPDATE by a runtime role (trigger), created_at stays.
    for table_update in [
        "UPDATE legal_entities SET name_en = 'Renamed' WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
        "UPDATE tenant_settings SET value = '\"en\"' WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
        "UPDATE feature_flags SET enabled = true WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
        "UPDATE roles SET name_en = 'Company owner' WHERE tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
    ] {
        assert_eq!(run(&mut tx, table_update, &a).await, 1, "`{table_update}`");
    }
    // now() is the transaction start, so a row touched in this transaction reads updated_at = now();
    // the seed rows were written in an earlier transaction, so created_at < updated_at.
    let moved: Vec<(String, bool)> = sqlx::query_as(
        "SELECT 'legal_entities', bool_and(updated_at = now() AND created_at < updated_at) FROM legal_entities
         UNION ALL SELECT 'tenant_settings', bool_and(updated_at = now() AND created_at < updated_at) FROM tenant_settings
         UNION ALL SELECT 'feature_flags', bool_and(updated_at = now() AND created_at < updated_at) FROM feature_flags
         UNION ALL SELECT 'roles', bool_and(updated_at = now() AND created_at < updated_at) FROM roles",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    for (table, ok) in moved {
        assert!(ok, "{table}: updated_at must be set by the trigger");
    }
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn settings_values_must_match_their_declared_type() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_worker().begin_tenant(&a.context()).await.unwrap();

    for (case, statement, expected) in [
        (
            "string",
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'locale.timezone', 'string', '\"Asia/Riyadh\"') RETURNING $2::uuid, $3::uuid",
            Ok(1),
        ),
        (
            "integer",
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'session.idle_minutes', 'integer', '30') RETURNING $2::uuid, $3::uuid",
            Ok(1),
        ),
        (
            "boolean",
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'mfa.required', 'boolean', 'true') RETURNING $2::uuid, $3::uuid",
            Ok(1),
        ),
        (
            "string_list",
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'calendar.weekend', 'string_list', '[\"fri\", \"sat\"]') RETURNING $2::uuid, $3::uuid",
            Ok(1),
        ),
        (
            "integer_list",
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'calendar.weekend_days', 'integer_list', '[5, 6]') RETURNING $2::uuid, $3::uuid",
            Ok(1),
        ),
        (
            "object",
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'password.policy', 'object', '{\"min_length\": 12}') RETURNING $2::uuid, $3::uuid",
            Ok(1),
        ),
        (
            "integer as string",
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'session.idle_minutes', 'integer', '\"30\"') RETURNING $2::uuid, $3::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "fractional integer",
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'session.idle_minutes', 'integer', '1.5') RETURNING $2::uuid, $3::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "mixed string_list",
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'calendar.weekend', 'string_list', '[\"fri\", 6]') RETURNING $2::uuid, $3::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "string in integer_list",
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'calendar.weekend_days', 'integer_list', '[5, \"6\"]') RETURNING $2::uuid, $3::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "fraction in integer_list",
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'calendar.weekend_days', 'integer_list', '[5.5]') RETURNING $2::uuid, $3::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "unknown type",
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'x.y', 'float', '1.5') RETURNING $2::uuid, $3::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "bad key",
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'Session Idle', 'integer', '30') RETURNING $2::uuid, $3::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "duplicate key in tenant",
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, 'locale.default_language', 'string', '\"en\"') RETURNING $2::uuid, $3::uuid",
            Err(UNIQUE_VIOLATION),
        ),
    ] {
        let outcome = attempt(&mut tx, statement, &a).await;
        assert_eq!(outcome, expected.map_err(str::to_owned), "{case}");
    }
    // An UPDATE cannot break the type either.
    let retyped = attempt(
        &mut tx,
        "UPDATE tenant_settings SET value = '42' WHERE key = 'locale.default_language' AND tenant_id = $1 AND $2 IS NOT NULL AND $3 IS NOT NULL",
        &a,
    )
    .await;
    assert_eq!(retyped, Err(CHECK_VIOLATION.to_owned()));
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn legal_entity_government_fields_are_validated() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();

    for (case, statement, expected) in [
        (
            "full establishment",
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en, unified_number, cr_number, cr_confirmed_on, \
            mhrsd_office_code, mhrsd_sequence, gosi_registration_no, payroll_iban_enc, payroll_iban_bidx, payroll_iban_last4, \
            payroll_iban_key_version, payroll_bank_sarie_id, address_building_no, address_street, address_district, address_city, \
            address_postal_code, address_additional_no, address_short) \
            VALUES ($1, 'فرع', 'Branch', '7000000002', '1010000000', '2026-01-01', '1', '123456', '500000001', \
            decode(repeat('ab', 40), 'hex'), decode(repeat('cd', 32), 'hex'), '0001', 1, '80', '1234', 'Synthetic St', \
            'Synthetic District', 'Riyadh', '12345', '6789', 'ABCD1234') RETURNING $2::uuid, $3::uuid",
            Ok(1),
        ),
        (
            "UNN not starting with 7",
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en, unified_number) VALUES ($1, 'س', 'x', '8000000000') RETURNING $2::uuid, $3::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "UNN too short",
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en, unified_number) VALUES ($1, 'س', 'x', '700') RETURNING $2::uuid, $3::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "UNN twice in one tenant",
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en, unified_number) VALUES ($1, 'س', 'x', '7000000001') RETURNING $2::uuid, $3::uuid",
            Err(UNIQUE_VIOLATION),
        ),
        (
            "IBAN ciphertext without blind index",
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en, payroll_iban_enc, payroll_iban_last4, payroll_iban_key_version) \
            VALUES ($1, 'س', 'x', decode(repeat('ab', 40), 'hex'), '0001', 1) RETURNING $2::uuid, $3::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "blind index not 32 bytes",
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en, payroll_iban_enc, payroll_iban_bidx, payroll_iban_last4, payroll_iban_key_version) \
            VALUES ($1, 'س', 'x', decode(repeat('ab', 40), 'hex'), decode('abcd', 'hex'), '0001', 1) RETURNING $2::uuid, $3::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "MHRSD office without sequence",
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code) VALUES ($1, 'س', 'x', '1') RETURNING $2::uuid, $3::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "postal code not 5 digits",
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en, address_postal_code) VALUES ($1, 'س', 'x', '1234') RETURNING $2::uuid, $3::uuid",
            Err(CHECK_VIOLATION),
        ),
    ] {
        let outcome = attempt(&mut tx, statement, &a).await;
        assert_eq!(outcome, expected.map_err(str::to_owned), "{case}");
    }
    // The display form of the MHRSD number is derived.
    run(
        &mut tx,
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence) \
         VALUES ($1, 'س', 'x', '7', '1234') RETURNING $2::uuid, $3::uuid",
        &a,
    )
    .await;
    let display: String = sqlx::query_scalar(
        "SELECT mhrsd_establishment_no FROM legal_entities WHERE mhrsd_office_code = '7'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(display, "7-1234");
    tx.rollback().await.unwrap();

    // Uniqueness is per tenant only (no cross-tenant existence oracle): A and B both hold UNN
    // 7000000001 from the seed.
    let mut tx = db.app_user().begin_tenant(&b.context()).await.unwrap();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM legal_entities WHERE unified_number = '7000000001'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(count, 1, "each tenant holds its own row with the same UNN");
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn default_roles_are_seedable_per_tenant_and_assignments_carry_a_checked_scope() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;

    // Seed the five default roles (spec §2) for A through the runtime role, as the access crate will
    // (`owner` already exists from the fixture seed).
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    let seeded = run(
        &mut tx,
        "INSERT INTO roles (tenant_id, code, name_ar, name_en, is_system) \
         SELECT $1, code, name_ar, name_en, true FROM (VALUES \
           ('hr_admin', 'مدير الموارد البشرية', 'HR admin'), ('hr_officer', 'أخصائي الموارد البشرية', 'HR officer'), \
           ('manager', 'مدير مباشر', 'Manager'), ('employee', 'موظف', 'Employee')) AS d(code, name_ar, name_en) \
         WHERE $2::uuid IS NOT NULL AND $3::uuid IS NOT NULL",
        &a,
    )
    .await;
    assert_eq!(seeded, 4);
    let codes: Vec<String> = sqlx::query_scalar("SELECT code FROM roles ORDER BY code")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        codes,
        ["employee", "hr_admin", "hr_officer", "manager", "owner"]
    );

    let cases: [(&str, &'static str, Result<u64, &str>); 12] = [
        (
            "role_id with its own code, scope ALL",
            "INSERT INTO membership_roles (tenant_id, membership_id, role_code, role_id, scope) \
             SELECT $1, $3, code, id, 'ALL' FROM roles WHERE code = 'manager' AND $2::uuid IS NOT NULL",
            Ok(1),
        ),
        (
            "role_code only, naming an existing role",
            "INSERT INTO membership_roles (tenant_id, membership_id, role_code) \
             VALUES ($1, $3, 'hr_admin') RETURNING $2::uuid",
            Ok(1),
        ),
        // PR #173 R1: role_code is FK-checked even without role_id (MATCH SIMPLE would skip the
        // three-column FK when role_id is NULL).
        (
            "role_code only, naming a role that does not exist",
            "INSERT INTO membership_roles (tenant_id, membership_id, role_code) \
             VALUES ($1, $3, 'no_such_role') RETURNING $2::uuid",
            Err(FK_VIOLATION),
        ),
        (
            "a role assigned by role_code only (role_id NULL) cannot be deleted",
            "DELETE FROM roles WHERE code = 'owner' AND tenant_id = $1 AND $2::uuid IS NOT NULL AND $3::uuid IS NOT NULL",
            Err(FK_VIOLATION),
        ),
        (
            "scoped to an own legal entity",
            "INSERT INTO membership_roles (tenant_id, membership_id, role_code, role_id, scope, scope_legal_entity_id) \
             SELECT $1, $3, r.code, r.id, 'LEGAL_ENTITY', l.id FROM roles r, legal_entities l \
             WHERE r.code = 'hr_officer' AND $2::uuid IS NOT NULL",
            Ok(1),
        ),
        (
            "role_id whose code differs from role_code",
            "INSERT INTO membership_roles (tenant_id, membership_id, role_code, role_id) \
             SELECT $1, $3, 'manager', id FROM roles WHERE code = 'employee' AND $2::uuid IS NOT NULL",
            Err(FK_VIOLATION),
        ),
        (
            "LEGAL_ENTITY scope without an entity",
            "INSERT INTO membership_roles (tenant_id, membership_id, role_code, scope) \
             VALUES ($1, $3, 'manager', 'LEGAL_ENTITY') RETURNING $2::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "ALL scope with an entity",
            "INSERT INTO membership_roles (tenant_id, membership_id, role_code, scope, scope_legal_entity_id) \
             SELECT $1, $3, 'manager', 'ALL', id FROM legal_entities WHERE $2::uuid IS NOT NULL",
            Err(CHECK_VIOLATION),
        ),
        (
            "ORG_UNIT scope without an org unit",
            "INSERT INTO membership_roles (tenant_id, membership_id, role_code, scope) \
             VALUES ($1, $3, 'manager', 'ORG_UNIT') RETURNING $2::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "unknown scope",
            "INSERT INTO membership_roles (tenant_id, membership_id, role_code, scope) \
             VALUES ($1, $3, 'manager', 'COMPANY') RETURNING $2::uuid",
            Err(CHECK_VIOLATION),
        ),
        (
            "unknown permission code",
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code) \
             SELECT $1, id, 'platform.fixture.delete' FROM roles WHERE code = 'owner' AND $2::uuid IS NOT NULL AND $3::uuid IS NOT NULL",
            Err(FK_VIOLATION),
        ),
        (
            "an unassigned role can be deleted",
            "DELETE FROM roles WHERE code = 'manager' AND tenant_id = $1 AND $2::uuid IS NOT NULL AND $3::uuid IS NOT NULL",
            Ok(1),
        ),
    ];
    for (case, statement, expected) in cases {
        let outcome = attempt(&mut tx, statement, &a).await;
        assert_eq!(outcome, expected.map_err(str::to_owned), "{case}");
    }

    // Default scope is the narrowest one.
    run(
        &mut tx,
        "INSERT INTO membership_roles (tenant_id, membership_id, role_code, role_id) \
         SELECT $1, $3, code, id FROM roles WHERE code = 'employee' AND $2::uuid IS NOT NULL",
        &a,
    )
    .await;
    let scope: String =
        sqlx::query_scalar("SELECT scope FROM membership_roles WHERE role_code = 'employee'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(scope, "SELF");
    // Now `employee` is assigned: deleting it is refused; deleting `hr_admin` (unassigned) cascades
    // its permission grants.
    assert_eq!(
        attempt(
            &mut tx,
            "DELETE FROM roles WHERE code = 'employee' AND tenant_id = $1 AND $2::uuid IS NOT NULL AND $3::uuid IS NOT NULL",
            &a
        )
        .await,
        Err(FK_VIOLATION.to_owned())
    );
    run(
        &mut tx,
        "INSERT INTO role_permissions (tenant_id, role_id, permission_code) \
         SELECT $1, id, 'platform.fixture.read' FROM roles WHERE code = 'hr_admin' AND $2::uuid IS NOT NULL AND $3::uuid IS NOT NULL",
        &a,
    )
    .await;
    run(
        &mut tx,
        "DELETE FROM roles WHERE code = 'hr_admin' AND tenant_id = $1 AND $2::uuid IS NOT NULL AND $3::uuid IS NOT NULL",
        &a,
    )
    .await;
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM role_permissions")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(left, 1, "only the owner's seeded grant is left");
    tx.commit().await.unwrap();

    // B still sees only its own seeded role.
    let mut tx = db.app_user().begin_tenant(&b.context()).await.unwrap();
    let codes: Vec<String> = sqlx::query_scalar("SELECT code FROM roles")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(codes, ["owner"]);
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

/// ADR-0002 A1.5 for the new references: a tenant cannot point at another tenant's role or legal
/// entity even when it guesses the id; FK checks bypass RLS, so the composite key must stop it.
#[tokio::test]
async fn new_composite_foreign_keys_reject_cross_tenant_references() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;
    let admin = db.admin_pool().await;
    let b_role: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE tenant_id = $1")
        .bind(b.id)
        .fetch_one(&admin)
        .await
        .unwrap();
    let b_entity: Uuid = sqlx::query_scalar("SELECT id FROM legal_entities WHERE tenant_id = $1")
        .bind(b.id)
        .fetch_one(&admin)
        .await
        .unwrap();
    admin.close().await;

    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    // An own, unassigned role: role_code then always names an existing role of A, so only the
    // foreign id can trip the FK below (the seeded membership already holds `owner`).
    run(
        &mut tx,
        "INSERT INTO roles (tenant_id, code, name_ar, name_en) \
         SELECT $1, 'auditor', 'مراجع', 'Auditor' WHERE $2::uuid IS NOT NULL AND $3::uuid IS NOT NULL",
        &a,
    )
    .await;
    // Binds: $1 = A's tenant, $2 = B's role / entity id, $3 = A's membership.
    let a_with = |foreign: Uuid| Tenant {
        id: a.id,
        user_id: foreign,
        membership_id: a.membership_id,
    };
    for (reference, statement, foreign) in [
        (
            "role_permissions.role_id",
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, 'platform.fixture.write') RETURNING $3::uuid",
            b_role,
        ),
        (
            "membership_roles.role_id",
            "INSERT INTO membership_roles (tenant_id, membership_id, role_code, role_id) VALUES ($1, $3, 'auditor', $2)",
            b_role,
        ),
        (
            "membership_roles.scope_legal_entity_id",
            "INSERT INTO membership_roles (tenant_id, membership_id, role_code, scope, scope_legal_entity_id) \
             VALUES ($1, $3, 'auditor', 'LEGAL_ENTITY', $2)",
            b_entity,
        ),
    ] {
        assert_eq!(
            attempt(&mut tx, statement, &a_with(foreign)).await,
            Err(FK_VIOLATION.to_owned()),
            "{reference}"
        );
    }
    tx.rollback().await.unwrap();
    db.drop_database().await;
}
