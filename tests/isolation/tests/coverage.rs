//! A. Coverage is closed-world: I-COV-1 (tenant tables), I-COV-3 (definer functions, a–d + f) and
//! I-COV-4 (tables without tenant_id, global allow-list), each with canaries that apply a known-bad
//! migration and prove the check names the object.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use db::testing::TestDb;
use isolation_tests::catalog::{
    cov1_problems, cov3_problems, cov4_problems, documented_definers, search_path_problems,
    tenant_foreign_keys,
};
use isolation_tests::fixture::World;
use isolation_tests::probe::{self, failure};
use isolation_tests::registry::{FK_PROBES, GLOBAL_TABLES, RUNTIME_ROLES, TENANT_TABLES};
use sqlx::PgPool;

fn assert_clean(check: &str, problems: &[String]) {
    assert!(
        problems.is_empty(),
        "{check} found {} problem(s):\n{}",
        problems.len(),
        problems.join("\n")
    );
}

fn assert_reported(problems: &[String], needles: &[&str]) {
    for needle in needles {
        assert!(
            problems.iter().any(|p| p.contains(needle)),
            "the check must report `{needle}`; it reported:\n{}",
            problems.join("\n")
        );
    }
}

/// A fresh migrated database with `ddl` applied as app_migrator (what a future migration could do).
async fn broken(ddl: &'static str) -> (TestDb, PgPool) {
    let db = TestDb::create().await;
    sqlx::raw_sql(ddl)
        .execute(db.migrator())
        .await
        .expect("canary migration applies");
    let admin = db.admin_pool().await;
    (db, admin)
}

async fn done(db: TestDb, admin: PgPool) {
    admin.close().await;
    db.drop_database().await;
}

// ---------------------------------------------------------------------------------------------
// On the real migrations.

#[tokio::test]
async fn cov1_every_table_with_tenant_id_is_registered_and_vice_versa() {
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;
    assert_clean("I-COV-1", &cov1_problems(&admin).await);
    assert!(TENANT_TABLES.len() >= 10, "registry shrank unexpectedly");
    done(db, admin).await;
}

#[tokio::test]
async fn cov4_every_table_is_registered_or_globally_allow_listed_and_globals_have_no_runtime_grant()
{
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;
    assert_clean("I-COV-4", &cov4_problems(&admin).await);
    assert!(GLOBAL_TABLES.iter().any(|g| g.name == "public.sessions"));
    done(db, admin).await;
}

#[tokio::test]
async fn cov3_definer_functions_are_a_closed_world_from_pg_proc() {
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;
    assert_clean("I-COV-3", &cov3_problems(&admin).await);
    let documented = documented_definers();
    assert!(
        documented.len() >= 6,
        "SYSTEM_FUNCTIONS.md parsed to {documented:?}"
    );
    assert!(documented["jobs_enqueue_claim"].1.is_empty());
    done(db, admin).await;
}

/// I-SQL-7 closed world: every FK between two tenant tables pairs tenant_id AND has a probe.
#[tokio::test]
async fn every_composite_foreign_key_pairs_tenant_id_and_has_an_existence_oracle_probe() {
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;
    let keys = tenant_foreign_keys(&admin).await;
    let mut problems = Vec::new();
    for (key, paired) in &keys {
        if !paired {
            problems.push(format!(
                "{key}: does not map tenant_id to tenant_id (ADR-0002 A1.5)"
            ));
        }
        if !FK_PROBES.iter().any(|p| p.constraint == key) {
            problems.push(format!("{key}: no FkProbe in the registry (I-SQL-7)"));
        }
    }
    for probe in FK_PROBES {
        if !keys.contains_key(probe.constraint) {
            problems.push(format!(
                "{}: FkProbe for a foreign key that does not exist (stale)",
                probe.constraint
            ));
        }
    }
    assert_clean("I-SQL-7 FK registry", &problems);
    assert!(keys.len() >= 6, "{keys:?}");
    done(db, admin).await;
}

/// I-COV-3 (f): a runtime role cannot plant a shadowing object (no TEMP, no CREATE anywhere), and
/// even a session that CAN (superuser) does not change what the definer functions return:
/// pg_temp is last in their search_path and their tables are schema-qualified.
#[tokio::test]
async fn cov3f_search_path_hijack_changes_nothing() {
    let world = World::create().await;
    let a = &world.a;
    sqlx::query(
        // mfa_verified: the owner role needs MFA for its session to resolve (MFA rule, T-0091).
        "INSERT INTO sessions (id, token_hash, user_id, tenant_id, expires_at, mfa_verified) \
         VALUES (gen_random_uuid(), decode(repeat('ab', 32), 'hex'), $1, $2, now() + interval '1 hour', true)",
    )
    .bind(a.owner_user)
    .bind(a.id)
    .execute(world.db.migrator())
    .await
    .expect("session row");
    let owner_email = format!("owner.{}@example.test", a.tag);

    let calls = |pool: PgPool, email: String, shared: uuid::Uuid| async move {
        let mut tx = probe::begin(&pool, Some("")).await;
        let user: Vec<(uuid::Uuid, String)> =
            sqlx::query_as("SELECT user_id, status FROM auth_find_user($1)")
                .bind(&email)
                .fetch_all(&mut *tx)
                .await
                .expect("auth_find_user");
        let tenants: Vec<(uuid::Uuid, String, Vec<String>)> = sqlx::query_as(
            "SELECT tenant_id, tenant_name_en, role_codes FROM auth_list_memberships($1)",
        )
        .bind(shared)
        .fetch_all(&mut *tx)
        .await
        .expect("auth_list_memberships");
        let session: Vec<(uuid::Uuid, uuid::Uuid)> = sqlx::query_as(
            "SELECT user_id, tenant_id FROM auth_resolve_session(decode(repeat('ab', 32), 'hex'))",
        )
        .fetch_all(&mut *tx)
        .await
        .expect("auth_resolve_session");
        tx.rollback().await.ok();
        (user, tenants, session)
    };

    let user_pool = world.db.raw_pool_as("app_user").await;
    let baseline = calls(user_pool.clone(), owner_email.clone(), world.shared_user).await;
    assert_eq!(baseline.0.len(), 1);
    assert_eq!(baseline.1.len(), 2, "shared user is in A and B");
    assert_eq!(baseline.2, vec![(a.owner_user, a.id)]);

    // Layer 1: no runtime role can create anything that could shadow a name.
    for role in RUNTIME_ROLES {
        let pool = world.db.raw_pool_as(role).await;
        for ddl in [
            "CREATE TEMP TABLE users (id uuid, email text, password_hash text, mfa_enabled boolean, status text)",
            "CREATE TABLE public.qa_shadow (id uuid)",
            "CREATE FUNCTION public.btrim(text) RETURNS text LANGUAGE sql AS 'SELECT ''x''::text'",
            "CREATE SCHEMA qa_shadow",
        ] {
            let error = sqlx::raw_sql(ddl)
                .execute(&pool)
                .await
                .expect_err(&format!("{role} must not run: {ddl}"));
            assert_eq!(failure(&error).code, "42501", "{role}: {ddl}: {error}");
        }
        let creatable: Vec<String> = sqlx::query_scalar(
            "SELECT nspname::text FROM pg_namespace WHERE has_schema_privilege($1, oid, 'CREATE')",
        )
        .bind(role)
        .fetch_all(&world.admin)
        .await
        .unwrap();
        assert!(creatable.is_empty(), "{role} may CREATE in {creatable:?}");
        pool.close().await;
    }

    // Layer 2: a session that CAN create temp objects plants a full shadow copy with an evil row.
    let mut hijacker = world.admin.acquire().await.unwrap();
    sqlx::raw_sql(
        "CREATE TEMP TABLE users (id uuid, email text, password_hash text, mfa_enabled boolean, status text);
         INSERT INTO pg_temp.users VALUES (gen_random_uuid(), 'evil@example.test', 'x', false, 'active');
         CREATE TEMP TABLE tenants (id uuid, name_ar text, name_en text, status text);
         CREATE TEMP TABLE user_memberships (id uuid, tenant_id uuid, user_id uuid, status text);
         CREATE TEMP TABLE sessions (token_hash bytea, user_id uuid, tenant_id uuid, expires_at timestamptz, revoked_at timestamptz);
         CREATE FUNCTION pg_temp.lower(text) RETURNS text LANGUAGE sql AS 'SELECT ''evil@example.test''::text';",
    )
    .execute(&mut *hijacker)
    .await
    .expect("superuser plants temp shadows");
    let evil: Vec<uuid::Uuid> = sqlx::query_scalar("SELECT user_id FROM auth_find_user('anyone')")
        .fetch_all(&mut *hijacker)
        .await
        .unwrap();
    assert!(evil.is_empty(), "a pg_temp shadow changed auth_find_user");
    let same_user: Vec<(uuid::Uuid, String)> =
        sqlx::query_as("SELECT user_id, status FROM auth_find_user($1)")
            .bind(&owner_email)
            .fetch_all(&mut *hijacker)
            .await
            .unwrap();
    assert_eq!(same_user, baseline.0);
    drop(hijacker);

    let after = calls(user_pool.clone(), owner_email, world.shared_user).await;
    assert_eq!(after, baseline);
    user_pool.close().await;
    world.drop().await;
}

// ---------------------------------------------------------------------------------------------
// Canaries: each check goes red, naming the object.

#[tokio::test]
async fn canary_cov1_unregistered_tenant_table() {
    let (db, admin) = broken(
        "CREATE TABLE qa_canary_tenant (id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
                                        tenant_id uuid NOT NULL REFERENCES tenants (id));",
    )
    .await;
    assert_reported(
        &cov1_problems(&admin).await,
        &["public.qa_canary_tenant: has a tenant_id column but is not in the isolation registry"],
    );
    done(db, admin).await;
}

#[tokio::test]
async fn canary_cov4_table_without_tenant_id_in_any_schema_and_a_column_grant_on_a_global_table() {
    let (db, admin) = broken(
        "CREATE TABLE qa_canary_global (id uuid);
         CREATE SCHEMA hr;
         CREATE TABLE hr.qa_canary_hidden (id uuid);
         GRANT SELECT (email) ON users TO app_worker;",
    )
    .await;
    assert_reported(
        &cov4_problems(&admin).await,
        &[
            "public.qa_canary_global: neither a registered tenant table nor on the ADR-0002 A1.1 global allow-list",
            "hr.qa_canary_hidden: neither",
            "public.users: app_worker holds a direct (table or column) privilege",
        ],
    );
    done(db, admin).await;
}

#[tokio::test]
async fn canary_cov3_undocumented_door_without_search_path_open_to_public() {
    let (db, admin) = broken(
        "CREATE FUNCTION qa_canary_door() RETURNS integer LANGUAGE sql SECURITY DEFINER AS 'SELECT 1';
         CREATE FUNCTION qa_canary_temp_first() RETURNS integer LANGUAGE sql SECURITY DEFINER
             SET search_path = pg_temp, public AS 'SELECT 1';
         CREATE FUNCTION qa_canary_plain() RETURNS integer LANGUAGE sql AS 'SELECT 1';
         -- 0001 revokes the default PUBLIC EXECUTE; a careless migration grants it back:
         GRANT EXECUTE ON FUNCTION qa_canary_door(), qa_canary_plain() TO PUBLIC;",
    )
    .await;
    assert_reported(
        &cov3_problems(&admin).await,
        &[
            "qa_canary_door: SECURITY DEFINER function not listed in SYSTEM_FUNCTIONS.md",
            "qa_canary_door: owned by app_migrator",
            "qa_canary_door: no fixed search_path",
            "qa_canary_door: EXECUTE is granted to PUBLIC",
            "qa_canary_temp_first: pg_temp must be last",
            "qa_canary_plain(): a non-definer function in an app schema is executable by a runtime role",
        ],
    );
    done(db, admin).await;
}

#[tokio::test]
async fn canary_cov3_documented_function_dropped_and_execute_widened() {
    let (db, admin) = broken(
        "SET ROLE app_definer;
         DROP FUNCTION auth_find_user(text);
         GRANT EXECUTE ON FUNCTION jobs_claim(text, text[], integer) TO app_user;
         RESET ROLE;",
    )
    .await;
    assert_reported(
        &cov3_problems(&admin).await,
        &[
            "auth_find_user: listed in SYSTEM_FUNCTIONS.md but no such SECURITY DEFINER function",
            "jobs_claim: EXECUTE held by {\"app_user\", \"app_worker\"}",
        ],
    );
    done(db, admin).await;
}

/// claude-security F1 / claude-db R1: a second overload of a documented definer, created the
/// documented way (owner app_definer, fixed search_path, EXECUTE via migration_assign_definer) but
/// opened to an extra role, must be red. Before the fix the check keyed by name and looked at one
/// overload only (0 problems).
#[tokio::test]
async fn canary_cov3_overloaded_definer_with_a_wider_execute_grant() {
    let (db, admin) = broken(
        "CREATE FUNCTION jobs_claim(p_kind text, p_limit integer)
             RETURNS TABLE (job_id uuid, tenant_id uuid, kind text, lease_token uuid)
             LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp
             AS 'SELECT NULL::uuid, NULL::uuid, NULL::text, NULL::uuid WHERE false';
         SELECT migration_assign_definer('jobs_claim(text, integer)', ARRAY['app_user']);
         CREATE FUNCTION auth_find_user(p_email text, p_extra integer)
             RETURNS TABLE (user_id uuid, password_hash text, mfa_enabled boolean, status text)
             LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp
             AS 'SELECT NULL::uuid, NULL::text, NULL::boolean, NULL::text WHERE false';
         SELECT migration_assign_definer('auth_find_user(text, integer)', ARRAY['app_user', 'app_worker']);",
    )
    .await;
    assert_reported(
        &cov3_problems(&admin).await,
        &[
            "jobs_claim: overloaded SECURITY DEFINER function",
            "jobs_claim: EXECUTE held by {\"app_user\"}, SYSTEM_FUNCTIONS.md says {\"app_worker\"} (jobs_claim(text,integer))",
            "auth_find_user: overloaded SECURITY DEFINER function",
            "auth_find_user: EXECUTE held by {\"app_user\", \"app_worker\"}, SYSTEM_FUNCTIONS.md says {\"app_user\"} (auth_find_user(text,integer))",
        ],
    );
    done(db, admin).await;
}

/// claude-security F2: `pg_temp` absent from a definer's search_path is searched FIRST for
/// relations, so a temp table would shadow an unqualified table. Must be red.
#[tokio::test]
async fn canary_cov3_definer_search_path_without_pg_temp() {
    let (db, admin) = broken(
        "CREATE FUNCTION qa_canary_no_temp() RETURNS integer LANGUAGE sql SECURITY DEFINER
             SET search_path = pg_catalog, public AS 'SELECT 1';
         SELECT migration_assign_definer('qa_canary_no_temp()', ARRAY[]::text[]);",
    )
    .await;
    let problems = cov3_problems(&admin).await;
    assert_reported(
        &problems,
        &["qa_canary_no_temp: pg_temp is absent from search_path, so it is searched first"],
    );
    // The only other complaint is the missing SYSTEM_FUNCTIONS.md row: owner, EXECUTE and PUBLIC
    // are all correct, so the search_path rule alone turns this red.
    assert!(
        problems
            .iter()
            .filter(|p| p.starts_with("qa_canary_no_temp"))
            .all(|p| p.contains("pg_temp is absent")
                || p.contains("not listed in SYSTEM_FUNCTIONS.md")),
        "{problems:#?}"
    );
    done(db, admin).await;
}

#[test]
fn search_path_rule_unit_cases() {
    let schemas = ["pg_catalog", "public"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let ok = vec!["search_path=pg_catalog, public, pg_temp".to_owned()];
    assert!(search_path_problems("f", Some(&ok), &schemas).is_empty());
    // F2: absent pg_temp is searched first → not safe.
    let no_temp = vec!["search_path=pg_catalog, public".to_owned()];
    assert_eq!(search_path_problems("f", Some(&no_temp), &schemas).len(), 1);
    let temp_middle = vec!["search_path=pg_catalog, pg_temp, public".to_owned()];
    assert_eq!(
        search_path_problems("f", Some(&temp_middle), &schemas).len(),
        1
    );
    let user = vec!["search_path=\"$user\", public, pg_temp".to_owned()];
    assert_eq!(search_path_problems("f", Some(&user), &schemas).len(), 1);
    let missing = vec!["search_path=hr, pg_temp".to_owned()];
    assert_eq!(search_path_problems("f", Some(&missing), &schemas).len(), 1);
    assert_eq!(search_path_problems("f", None, &schemas).len(), 1);
}
