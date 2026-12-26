//! Identity schema after ADR-0017 (T-0091 reduced): exact columns of the global identity tables (no
//! token, code, verifier-at-rest beyond 10 min, password or OTP value can appear unnoticed — A2.5 (q),
//! KC-9), privileges of the runtime roles and of app_definer (A2.5 (o), D7 column grants), and the
//! table-level constraints.
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

mod common;

use common::{insert_tenant, insert_user, owner_tx, seed_tenant};
use db::testing::TestDb;
use db::{DbError, roles};
use sqlx::PgPool;

fn sqlstate(error: sqlx::Error) -> String {
    DbError::from(error).sqlstate().unwrap_or_default()
}

const TS: &str = "timestamp with time zone";

/// Every column of every identity table (and user_invites), with its type. A new column fails this
/// test and must be reviewed against data minimisation: secrets only as `*_hash` (SHA-256) bytea;
/// the OIDC nonce + PKCE verifier are the documented exception (ADR-0016 D6.2, 10 min, single use).
const IDENTITY_COLUMNS: &[(&str, &[(&str, &str)])] = &[
    (
        "auth_backchannel_jti",
        &[
            ("created_at", TS),
            ("expires_at", TS),
            ("jti_hash", "bytea"),
        ],
    ),
    (
        "auth_idp_event_marks",
        &[
            ("feed", "text"),
            ("ids_at_mark", "text[]"),
            ("issuer", "text"),
            ("last_event_id", "text"),
            ("last_event_time", TS),
            ("polled_at", TS),
        ],
    ),
    (
        "auth_login_states",
        &[
            ("binding_hash", "bytea"),
            ("code_verifier", "text"),
            ("created_at", TS),
            ("expires_at", TS),
            ("flow", "text"),
            ("id", "uuid"),
            ("invite_token_hash", "bytea"),
            ("nonce", "text"),
            ("state_hash", "bytea"),
        ],
    ),
    (
        "auth_security_events",
        &[
            ("id", "uuid"),
            ("kind", "text"),
            ("occurred_at", TS),
            ("request_id", "uuid"),
            ("source_prefix", "inet"),
            ("user_id", "uuid"),
        ],
    ),
    (
        "sessions",
        &[
            ("authenticated_at", TS),
            ("client_kind", "text"),
            ("created_at", TS),
            ("expires_at", TS),
            ("id", "uuid"),
            ("idle_expires_at", TS),
            ("idle_timeout_s", "integer"),
            ("kc_sid", "text"),
            ("last_seen_at", TS),
            ("mfa_verified", "boolean"),
            ("revoked_at", TS),
            ("tenant_id", "uuid"),
            ("token_hash", "bytea"),
            ("user_id", "uuid"),
        ],
    ),
    (
        "user_invites",
        &[
            ("accepted_at", TS),
            ("created_at", TS),
            ("email", "text"),
            ("expires_at", TS),
            ("id", "uuid"),
            ("invited_by_membership_id", "uuid"),
            // 0088 (T-0093 part 3): what accepting does; configuration, not personal data.
            ("kind", "text"),
            // 0090 (T-0264 S1): the pre-hire space a `prehire` invitation opens; an id, no personal data.
            ("prehire_space_id", "uuid"),
            ("revoked_at", TS),
            ("role_codes", "text[]"),
            ("tenant_id", "uuid"),
            ("token_hash", "bytea"),
        ],
    ),
    (
        "users",
        &[
            ("created_at", TS),
            ("email", "text"),
            ("id", "uuid"),
            ("kc_issuer", "text"),
            ("kc_subject", "text"),
            ("mfa_enabled", "boolean"),
            // Superseded (ADR-0017 D7): nullable + unreadable now, dropped by the follow-up.
            ("password_hash", "text"),
            ("status", "text"),
        ],
    ),
];

/// Global identity tables: no direct privilege of any kind for the runtime roles (A2.5 (o)).
const IDENTITY_GLOBAL_TABLES: [&str; 7] = [
    "auth_backchannel_jti",
    "auth_idp_event_marks",
    "auth_login_states",
    "auth_security_events",
    "sessions",
    "tenants",
    "users",
];

async fn columns(pool: &PgPool, table: &str) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT a.attname::text, format_type(a.atttypid, a.atttypmod)
         FROM pg_attribute a
         WHERE a.attrelid = ('public.' || $1)::regclass AND a.attnum > 0 AND NOT a.attisdropped
         ORDER BY a.attname",
    )
    .bind(table)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn definer_columns(pool: &PgPool, table: &str, privilege: &str) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT a.attname::text FROM pg_attribute a
         WHERE a.attrelid = ('public.' || $1)::regclass AND a.attnum > 0 AND NOT a.attisdropped
           AND has_column_privilege('app_definer', a.attrelid, a.attnum, $2)
         ORDER BY 1",
    )
    .bind(table)
    .bind(privilege)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn identity_tables_hold_exactly_the_reviewed_columns_and_no_plaintext_secret() {
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;
    for (table, expected) in IDENTITY_COLUMNS {
        let actual = columns(&admin, table).await;
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(c, t)| ((*c).to_owned(), (*t).to_owned()))
            .collect();
        assert_eq!(
            actual, expected,
            "{table}: columns changed — review KC-9 / A2.1"
        );
        for (column, data_type) in &actual {
            let secret_shaped = [
                "token", "secret", "code", "seed", "ticket", "key", "jti", "state", "password",
            ]
            .iter()
            .any(|word| column.contains(word))
                && !column.ends_with("_at")
                && !column.ends_with("_codes");
            let documented_exception = (*table, column.as_str())
                == ("auth_login_states", "code_verifier")
                || (*table, column.as_str()) == ("users", "password_hash");
            if secret_shaped && !documented_exception {
                assert_eq!(
                    data_type, "bytea",
                    "{table}.{column}: secrets are stored as bytes"
                );
                assert!(
                    column.ends_with("_hash"),
                    "{table}.{column}: a secret column must be a SHA-256 hash"
                );
            }
        }
    }
    admin.close().await;
    db.drop_database().await;
}

#[tokio::test]
async fn runtime_roles_have_no_privilege_on_identity_tables() {
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;
    for role in [roles::USER, roles::WORKER] {
        for table in IDENTITY_GLOBAL_TABLES {
            let any: bool = sqlx::query_scalar(
                "SELECT has_table_privilege($1, ('public.' || $2)::regclass,
                            'SELECT, INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER')
                        OR has_any_column_privilege($1, ('public.' || $2)::regclass,
                            'SELECT, INSERT, UPDATE, REFERENCES')",
            )
            .bind(role)
            .bind(table)
            .fetch_one(&admin)
            .await
            .unwrap();
            assert!(!any, "{role} has a privilege on {table}");
        }
    }
    admin.close().await;
    db.drop_database().await;
}

/// Security B1 (PR #226), ADR-0002 A2.4 rule 1 kept by ADR-0017 D7: a membership is created ONLY by
/// the accept door. No runtime role may INSERT into user_memberships (table or any column), and a
/// real attempt — tenant B attaching another person's known global user id to itself — is refused
/// with 42501 and writes nothing.
#[tokio::test]
async fn runtime_roles_cannot_insert_a_membership_only_the_accept_door_can() {
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;
    for role in [roles::USER, roles::WORKER] {
        let any: bool = sqlx::query_scalar(
            "SELECT has_table_privilege($1, 'public.user_memberships', 'INSERT')
                 OR has_any_column_privilege($1, 'public.user_memberships', 'INSERT')",
        )
        .bind(role)
        .fetch_one(&admin)
        .await
        .unwrap();
        assert!(!any, "{role} can INSERT into user_memberships");
    }
    // The accept door's owner keeps its column INSERT (positive control of the probe above).
    let definer: bool = sqlx::query_scalar(
        "SELECT has_any_column_privilege('app_definer', 'public.user_memberships', 'INSERT')",
    )
    .fetch_one(&admin)
    .await
    .unwrap();
    assert!(definer, "app_definer lost the accept door's INSERT");

    let a = seed_tenant(&db, "a").await;
    let b = insert_tenant(db.migrator(), "b").await;
    for role in [roles::USER, roles::WORKER] {
        let pool = db.raw_pool_as(role).await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(b.to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        let attach = sqlx::query(
            "INSERT INTO user_memberships (tenant_id, user_id, status) VALUES ($1, $2, 'active')",
        )
        .bind(b)
        .bind(a.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| DbError::from(e).sqlstate().unwrap_or_default());
        tx.rollback().await.unwrap();
        pool.close().await;
        assert_eq!(
            attach.err().as_deref(),
            Some("42501"),
            "{role}: membership attached"
        );
    }
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM user_memberships WHERE tenant_id = $1")
            .bind(b)
            .fetch_one(&admin)
            .await
            .unwrap();
    assert_eq!(rows, 0);
    admin.close().await;
    db.drop_database().await;
}

/// ADR-0017 D7 "A2.4 rule 1 … column grants changed": app_definer UPDATEs only the mfa_enabled mirror
/// and the (issuer, sub) link, INSERTs only e-mail + link (DB-generated id), and cannot read, write
/// or return the superseded password hash. Never email / status writes.
#[tokio::test]
async fn app_definer_column_grants_on_users_are_exactly_the_d7_set() {
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;
    assert_eq!(
        definer_columns(&admin, "users", "UPDATE").await,
        ["kc_issuer", "kc_subject", "mfa_enabled"]
    );
    assert_eq!(
        definer_columns(&admin, "users", "INSERT").await,
        ["email", "kc_issuer", "kc_subject"],
        "no caller-chosen user id (A2.3 Input rule)"
    );
    assert_eq!(
        definer_columns(&admin, "users", "SELECT").await,
        [
            "created_at",
            "email",
            "id",
            "kc_issuer",
            "kc_subject",
            "mfa_enabled",
            "status"
        ],
        "nobody but the owner reads password_hash"
    );
    for role in [roles::USER, roles::WORKER, roles::DEFINER] {
        let any: bool = sqlx::query_scalar(
            "SELECT has_column_privilege($1, 'public.users', 'password_hash', 'SELECT, INSERT, UPDATE, REFERENCES')",
        )
        .bind(role)
        .fetch_one(&admin)
        .await
        .unwrap();
        assert!(!any, "{role} touches users.password_hash");
    }
    admin.close().await;
    db.drop_database().await;
}

#[tokio::test]
async fn identity_constraints_refuse_malformed_rows() {
    let db = TestDb::create().await;
    let pool = db.migrator();
    let user = insert_user(pool, "constraints@example.test").await;
    let cases: [(&str, &str, &str); 13] = [
        (
            "link half set",
            "UPDATE users SET kc_issuer = 'https://auth.example.test/realms/datropix' WHERE email = 'constraints@example.test'",
            "23514",
        ),
        (
            "login state longer than 10 minutes",
            "INSERT INTO auth_login_states (state_hash, binding_hash, nonce, code_verifier, flow, expires_at)
             VALUES (sha256('s1'), sha256('b1'), repeat('n', 22), repeat('v', 43), 'login', clock_timestamp() + interval '11 minutes')",
            "23514",
        ),
        (
            "PKCE verifier too short",
            "INSERT INTO auth_login_states (state_hash, binding_hash, nonce, code_verifier, flow, expires_at)
             VALUES (sha256('s2'), sha256('b2'), repeat('n', 22), repeat('v', 42), 'login', clock_timestamp() + interval '1 minute')",
            "23514",
        ),
        (
            "invite flow without invite token",
            "INSERT INTO auth_login_states (state_hash, binding_hash, nonce, code_verifier, flow, expires_at)
             VALUES (sha256('s3'), sha256('b3'), repeat('n', 22), repeat('v', 43), 'invite_accept', clock_timestamp() + interval '1 minute')",
            "23514",
        ),
        (
            "state not a SHA-256",
            "INSERT INTO auth_login_states (state_hash, binding_hash, nonce, code_verifier, flow, expires_at)
             VALUES ('\\x01', sha256('b4'), repeat('n', 22), repeat('v', 43), 'login', clock_timestamp() + interval '1 minute')",
            "23514",
        ),
        (
            "jti kept longer than 1 hour",
            "INSERT INTO auth_backchannel_jti (jti_hash, expires_at) VALUES (sha256('j1'), clock_timestamp() + interval '2 hours')",
            "23514",
        ),
        (
            "unknown security event kind",
            "INSERT INTO auth_security_events (kind) VALUES ('anything')",
            "23514",
        ),
        (
            "full IPv4 address in a security event",
            "INSERT INTO auth_security_events (kind, source_prefix) VALUES ('login_refused', '203.0.113.7/32')",
            "23514",
        ),
        (
            "host bits in a prefix",
            "INSERT INTO auth_security_events (kind, source_prefix) VALUES ('login_refused', '203.0.113.7/24')",
            "23514",
        ),
        (
            "event mark id without time",
            "INSERT INTO auth_idp_event_marks (issuer, feed, last_event_id, polled_at) VALUES ('https://auth.example.test/realms/x', 'user_events', 'e1', now())",
            "23514",
        ),
        (
            "event mark time without the ids applied at it",
            "INSERT INTO auth_idp_event_marks (issuer, feed, last_event_time, last_event_id, polled_at) VALUES ('https://auth.example.test/realms/x', 'user_events', now(), 'e1', now())",
            "23514",
        ),
        (
            "idle timeout above 60 min",
            "UPDATE sessions SET idle_timeout_s = 3601",
            "23514",
        ),
        (
            "second user with the same (issuer, sub)",
            "INSERT INTO users (email, kc_issuer, kc_subject) VALUES
               ('twin-1@example.test', 'https://auth.example.test/realms/datropix', 'sub-twin'),
               ('twin-2@example.test', 'https://auth.example.test/realms/datropix', 'sub-twin')",
            "23505",
        ),
    ];
    // One session row so the sessions UPDATE case has something to check.
    let tenant = insert_tenant(pool, "c").await;
    common::insert_membership(pool, tenant, user, &[]).await;
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, tenant_id, expires_at) VALUES (sha256('c'), $1, $2, now() + interval '1 hour')",
    )
    .bind(user)
    .bind(tenant)
    .execute(pool)
    .await
    .unwrap();
    for (label, sql, code) in cases {
        let error = sqlx::query(sql).execute(pool).await.unwrap_err();
        assert_eq!(sqlstate(error), code, "{label}");
    }
    // Positive controls: a full link, a /24 prefix, a well-formed login state are accepted.
    sqlx::query(
        "UPDATE users SET kc_issuer = 'https://auth.example.test/realms/datropix', kc_subject = 'sub-1' WHERE id = $1",
    )
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO auth_security_events (kind, source_prefix) VALUES ('login_refused', '203.0.113.0/24')")
        .execute(pool)
        .await
        .unwrap();
    // The link is set once: even the owner cannot move it (D7; a platform migration would).
    let error = sqlx::query("UPDATE users SET kc_subject = 'sub-2' WHERE id = $1")
        .bind(user)
        .execute(pool)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(error), "42501", "the link is set once");
    db.drop_database().await;
}

#[tokio::test]
async fn sessions_written_without_the_doors_get_safe_defaults() {
    // Fixture / legacy path (restore drill, migrator): authenticated at creation, idle limit =
    // absolute expiry, never MFA-verified unless said so.
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let pool = db.migrator();
    let row: (bool, bool, bool, i32) = sqlx::query_as(
        "INSERT INTO sessions (token_hash, user_id, tenant_id, created_at, expires_at)
         VALUES (sha256('legacy'), $1, $2, now() - interval '1 hour', now() + interval '1 hour')
         RETURNING authenticated_at = created_at, idle_expires_at = expires_at, mfa_verified, idle_timeout_s",
    )
    .bind(a.user_id)
    .bind(a.id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(row, (true, true, false, 1800));
    db.drop_database().await;
}

#[tokio::test]
async fn invites_are_tenant_bound_single_open_and_never_reopened() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let other = insert_tenant(db.migrator(), "other").await;
    let insert = "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, expires_at, invited_by_membership_id)
                  VALUES ($1, $2, $3, sha256(convert_to($2 || clock_timestamp()::text, 'UTF8')), now() + $4::interval, $5)
                  RETURNING id";
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();

    async fn savepoint(tx: &mut sqlx::PgConnection, sql: &str) {
        sqlx::query(sqlx::AssertSqlSafe(sql.to_owned())) // Audited: two constant statements below.
            .execute(&mut *tx)
            .await
            .unwrap();
    }

    // Format checks: normalized e-mail, role code format, at most 48 h.
    for (label, email, role_codes, ttl) in [
        (
            "upper-case e-mail",
            "Invitee@example.test",
            vec!["employee"],
            "1 hour",
        ),
        (
            "bad role code",
            "invitee@example.test",
            vec!["Owner!"],
            "1 hour",
        ),
        ("no role", "invitee@example.test", vec![], "1 hour"),
        (
            "longer than 48 h",
            "invitee@example.test",
            vec!["employee"],
            "49 hours",
        ),
    ] {
        savepoint(&mut tx, "SAVEPOINT attempt").await;
        let error = sqlx::query(insert)
            .bind(a.id)
            .bind(email)
            .bind(role_codes)
            .bind(ttl)
            .bind(a.membership_id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert_eq!(sqlstate(error), "23514", "{label}");
        savepoint(&mut tx, "ROLLBACK TO SAVEPOINT attempt").await;
    }

    let first: uuid::Uuid = sqlx::query_scalar(insert)
        .bind(a.id)
        .bind("invitee@example.test")
        .bind(vec!["employee"])
        .bind("48 hours")
        .bind(a.membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    // One open invite per (tenant, e-mail).
    savepoint(&mut tx, "SAVEPOINT attempt").await;
    let error = sqlx::query(insert)
        .bind(a.id)
        .bind("invitee@example.test")
        .bind(vec!["employee"])
        .bind("1 hour")
        .bind(a.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(error), "23505");
    savepoint(&mut tx, "ROLLBACK TO SAVEPOINT attempt").await;

    // Cancel = close; a closed invite cannot be re-opened or changed (AC-I2).
    sqlx::query("UPDATE user_invites SET revoked_at = now() WHERE id = $1")
        .bind(first)
        .execute(&mut *tx)
        .await
        .unwrap();
    savepoint(&mut tx, "SAVEPOINT attempt").await;
    let error = sqlx::query("UPDATE user_invites SET revoked_at = NULL WHERE id = $1")
        .bind(first)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(error), "42501", "re-opening a cancelled invite");
    savepoint(&mut tx, "ROLLBACK TO SAVEPOINT attempt").await;
    // Resend = a new invite for the same e-mail once the old one is closed.
    sqlx::query(insert)
        .bind(a.id)
        .bind("invitee@example.test")
        .bind(vec!["employee"])
        .bind("48 hours")
        .bind(a.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    // An invite of tenant `other` from inside A is refused by RLS.
    savepoint(&mut tx, "SAVEPOINT attempt").await;
    let error = sqlx::query(insert)
        .bind(other)
        .bind("x@example.test")
        .bind(vec!["employee"])
        .bind("1 hour")
        .bind(a.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(error), "42501");
    savepoint(&mut tx, "ROLLBACK TO SAVEPOINT attempt").await;
    tx.commit().await.unwrap();

    // Even the owner cannot pair tenant `other` with A's membership (composite FK).
    let mut owner = owner_tx(db.migrator(), other).await;
    let error = sqlx::query(
        "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, expires_at, invited_by_membership_id)
         VALUES ($1, 'y@example.test', ARRAY['employee'], sha256('y'), now() + interval '1 hour', $2)",
    )
    .bind(other)
    .bind(a.membership_id)
    .execute(&mut *owner)
    .await
    .unwrap_err();
    assert_eq!(sqlstate(error), "23503");
    owner.rollback().await.unwrap();
    db.drop_database().await;
}
