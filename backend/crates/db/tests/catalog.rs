//! CI catalog guard (ADR-0002 A1.6 a + e). It inspects the migrated schema itself, in EVERY
//! non-system schema, so a future migration that forgets RLS, a policy, the tenant_id column rules,
//! a composite key, an isolation test, or documents a definer function wrongly fails the build.
//!
//! The guard functions return a list of problems instead of panicking, so the second half of this
//! file can prove each check bites: it applies a known-bad migration to a throwaway database and
//! asserts the guard reports it (mutation tests).
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::TENANT_TABLES;
use db::roles;
use db::testing::TestDb;
use sqlx::PgPool;

/// ADR-0002 A1.1 global tables (no RLS) that exist so far, plus sqlx's bookkeeping table.
/// Adding a global table needs an ADR; then add it here.
/// Every relation name in this guard is schema-qualified (`schema.table`), built from the catalog,
/// so the result never depends on the inspecting session's search_path (security I7).
/// The four `auth_*` tables: ADR-0002 A2.1 (security events) and ADR-0017 D7 (login state, jti
/// cache, event-feed mark), migration 0011.
const GLOBAL_TABLES: [&str; 10] = [
    "public._sqlx_migrations",
    "public.auth_backchannel_jti",
    "public.auth_idp_event_marks",
    "public.auth_login_states",
    "public.auth_security_events",
    "public.job_claims",
    "public.permissions",
    "public.sessions",
    "public.tenants",
    "public.users",
];

/// The ONLY policies besides `tenant_isolation` allowed anywhere: `(table, policy)`, each
/// `FOR SELECT TO app_definer`. They let the auth_* definer functions read memberships across
/// tenants. Every other extra policy fails CI, because it would hand EVERY definer function a
/// cross-tenant view of that table. Adding a pair needs an ADR-0002 amendment + claude-security review.
/// `user_invites`: ADR-0002 A2.4 rule 3 (pre-auth invite lookup + accept, migration 0011).
const DEFINER_READ_POLICIES: [(&str, &str); 4] = [
    // T-0123: the public letter check (`letters_verify`); app_definer holds a column grant on
    // four columns only (hash, type, issue date, status).
    ("public.hr_letters", "definer_read"),
    ("public.membership_roles", "definer_read"),
    ("public.user_invites", "definer_read"),
    ("public.user_memberships", "definer_read"),
];

/// Roles whose per-role or per-database defaults (`pg_db_role_setting`) must never carry
/// `app.*` or `search_path` (security I8): such a default survives `RESET ALL` and new connections.
const APP_ROLES: [&str; 4] = [roles::MIGRATOR, roles::USER, roles::WORKER, roles::DEFINER];

/// The exact policy expression of ADR-0002 §3 as PostgreSQL prints it back.
const TENANT_POLICY_EXPR: &str =
    "(tenant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)";

const SEARCH_PATH: &str = "search_path=pg_catalog, public, pg_temp";

/// SQL condition "this schema column is a user schema" (everything but PostgreSQL's own schemas).
macro_rules! user_schema {
    ($column:literal) => {
        concat!(
            $column,
            " NOT IN ('pg_catalog', 'information_schema') AND ",
            $column,
            " NOT LIKE 'pg\\_toast%' AND ",
            $column,
            " NOT LIKE 'pg\\_temp\\_%'"
        )
    };
}

/// SQL expression: the schema-qualified, quoted-if-needed name of relation `$oid` (`public.users`).
macro_rules! qualified {
    ($oid:literal) => {
        concat!(
            "(SELECT format('%I.%I', qn.nspname, qc.relname) FROM pg_class qc
              JOIN pg_namespace qn ON qn.oid = qc.relnamespace WHERE qc.oid = ",
            $oid,
            ")"
        )
    };
}

#[derive(Debug, sqlx::FromRow)]
struct Relation {
    /// Always schema-qualified (`public.demo_notes`, `hr.leaky`).
    name: String,
    kind: String,
    rls: bool,
    force: bool,
    has_tenant_id: bool,
    security_invoker: bool,
    runtime_access: bool,
}

async fn relations(pool: &PgPool) -> Vec<Relation> {
    sqlx::query_as(concat!(
        "SELECT format('%I.%I', n.nspname, c.relname) AS name, c.relkind::text AS kind,
                c.relrowsecurity AS rls, c.relforcerowsecurity AS force,
                EXISTS (SELECT 1 FROM pg_attribute a
                        WHERE a.attrelid = c.oid AND a.attname = 'tenant_id' AND NOT a.attisdropped)
                    AS has_tenant_id,
                EXISTS (SELECT 1 FROM unnest(c.reloptions) AS o(option)
                        WHERE o.option IN ('security_invoker=true', 'security_invoker=on',
                                           'security_invoker=1')) AS security_invoker,
                -- Column-level grants count too (QA R1): has_table_privilege alone misses them.
                (has_table_privilege('app_user', c.oid, 'SELECT, INSERT, UPDATE, DELETE')
                 OR has_table_privilege('app_worker', c.oid, 'SELECT, INSERT, UPDATE, DELETE')
                 OR has_any_column_privilege('app_user', c.oid, 'SELECT, INSERT, UPDATE, REFERENCES')
                 OR has_any_column_privilege('app_worker', c.oid, 'SELECT, INSERT, UPDATE, REFERENCES'))
                    AS runtime_access
         FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE c.relkind IN ('r', 'p', 'm', 'f', 'v') AND ",
        user_schema!("n.nspname"),
        " ORDER BY 1"
    ))
    .fetch_all(pool)
    .await
    .unwrap()
}

/// Tenant-owned tables as the CATALOG sees them (every non-global table with a tenant_id column,
/// in any schema), so a new table is checked even before anyone adds it to `TENANT_TABLES`.
async fn catalog_tenant_tables(pool: &PgPool) -> BTreeSet<String> {
    relations(pool)
        .await
        .into_iter()
        .filter(|r| {
            matches!(r.kind.as_str(), "r" | "p")
                && r.has_tenant_id
                && !GLOBAL_TABLES.contains(&r.name.as_str())
        })
        .map(|r| r.name)
        .collect()
}

/// Every relation in every user schema is a tenant table with ENABLE + FORCE RLS or an allow-listed
/// global table. Materialized views and foreign tables cannot carry RLS and are refused; a view a
/// runtime role can use must be `security_invoker` (else it reads with its owner's rights).
async fn relation_problems(pool: &PgPool) -> Vec<String> {
    let mut problems = Vec::new();
    for relation in relations(pool).await {
        let name = &relation.name;
        match relation.kind.as_str() {
            "m" | "f" => problems.push(format!(
                "{name}: materialized views and foreign tables are not allowed (they bypass RLS)"
            )),
            "v" => {
                if relation.runtime_access && !relation.security_invoker {
                    problems.push(format!(
                        "{name}: a view usable by a runtime role must be security_invoker"
                    ));
                }
            }
            _ if GLOBAL_TABLES.contains(&name.as_str()) => {}
            _ if !relation.has_tenant_id => problems.push(format!(
                "{name}: no tenant_id and not an ADR-0002 A1.1 global table"
            )),
            _ => {
                if !relation.rls {
                    problems.push(format!("{name}: ROW LEVEL SECURITY not ENABLED"));
                }
                if !relation.force {
                    problems.push(format!("{name}: ROW LEVEL SECURITY not FORCED"));
                }
            }
        }
    }
    problems
}

/// ADR-0002 §1: `tenant_id uuid NOT NULL` with a FOREIGN KEY (tenant_id) -> tenants (id).
async fn tenant_column_problems(pool: &PgPool, tenant_tables: &BTreeSet<String>) -> Vec<String> {
    let mut problems = Vec::new();
    for table in tenant_tables {
        let (data_type, not_null, references_tenants): (String, bool, bool) = sqlx::query_as(
            "SELECT format_type(a.atttypid, a.atttypmod), a.attnotnull,
                    EXISTS (SELECT 1 FROM pg_constraint k
                            WHERE k.conrelid = a.attrelid AND k.contype = 'f'
                              AND k.confrelid = 'public.tenants'::regclass
                              AND k.conkey = ARRAY[a.attnum]
                              AND k.confkey = ARRAY[(SELECT t.attnum FROM pg_attribute t
                                                     WHERE t.attrelid = 'public.tenants'::regclass
                                                       AND t.attname = 'id')])
             FROM pg_attribute a
             WHERE a.attrelid = $1::regclass AND a.attname = 'tenant_id' AND NOT a.attisdropped",
        )
        .bind(table)
        .fetch_one(pool)
        .await
        .unwrap();
        if data_type != "uuid" {
            problems.push(format!("{table}: tenant_id must be uuid (got {data_type})"));
        }
        if !not_null {
            problems.push(format!("{table}: tenant_id must be NOT NULL"));
        }
        if !references_tenants {
            problems.push(format!(
                "{table}: tenant_id has no FOREIGN KEY (tenant_id) REFERENCES tenants (id)"
            ));
        }
    }
    problems
}

#[derive(Debug, sqlx::FromRow)]
struct Policy {
    table_name: String,
    name: String,
    command: String,
    permissive: bool,
    roles: Vec<String>,
    qual: Option<String>,
    with_check: Option<String>,
}

/// Each tenant table has exactly the ADR-0002 §3 policy; any other policy must be on the
/// `DEFINER_READ_POLICIES` allow-list, FOR SELECT, TO app_definer only.
async fn policy_problems(pool: &PgPool, tenant_tables: &BTreeSet<String>) -> Vec<String> {
    let policies: Vec<Policy> = sqlx::query_as(concat!(
        "SELECT format('%I.%I', schemaname, tablename) AS table_name,
                policyname::text AS name, cmd::text AS command,
                permissive = 'PERMISSIVE' AS permissive, roles::text[] AS roles, qual, with_check
         FROM pg_policies WHERE ",
        user_schema!("schemaname"),
        " ORDER BY 1, 2"
    ))
    .fetch_all(pool)
    .await
    .unwrap();

    let mut problems = Vec::new();
    for table in tenant_tables {
        let tenant_policy = policies
            .iter()
            .find(|p| &p.table_name == table && p.name == "tenant_isolation");
        let Some(policy) = tenant_policy else {
            problems.push(format!("{table}: policy tenant_isolation missing"));
            continue;
        };
        if policy.command != "ALL" || !policy.permissive || policy.roles != ["public"] {
            problems.push(format!(
                "{table}: tenant_isolation must be PERMISSIVE, FOR ALL, TO PUBLIC (got {policy:?})"
            ));
        }
        if policy.qual.as_deref() != Some(TENANT_POLICY_EXPR)
            || policy.with_check.as_deref() != Some(TENANT_POLICY_EXPR)
        {
            problems.push(format!(
                "{table}: USING/WITH CHECK differ from ADR-0002 §3 (got {:?} / {:?})",
                policy.qual, policy.with_check
            ));
        }
    }
    for policy in policies.iter().filter(|p| p.name != "tenant_isolation") {
        let listed =
            DEFINER_READ_POLICIES.contains(&(policy.table_name.as_str(), policy.name.as_str()));
        if !listed || policy.command != "SELECT" || policy.roles != [roles::DEFINER] {
            problems.push(format!(
                "{}.{}: extra policy not allowed (only DEFINER_READ_POLICIES, FOR SELECT TO app_definer)",
                policy.table_name, policy.name
            ));
        }
    }
    problems
}

#[derive(Debug, sqlx::FromRow)]
struct ForeignKey {
    name: String,
    source: String,
    target: String,
    /// Referencing columns in key order.
    columns: Vec<String>,
    /// Referenced columns in the same order.
    referenced: Vec<String>,
}

/// A1.5: `UNIQUE (tenant_id, id)` on every tenant table, and every FK between two tenant tables
/// pairs `tenant_id` with `tenant_id` (same position on both sides).
async fn key_problems(pool: &PgPool, tenant_tables: &BTreeSet<String>) -> Vec<String> {
    let mut problems = Vec::new();
    for table in tenant_tables {
        let has_key: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                SELECT 1 FROM pg_constraint k
                WHERE k.conrelid = $1::regclass AND k.contype IN ('u', 'p')
                  AND (SELECT array_agg(a.attname::text ORDER BY a.attname)
                       FROM unnest(k.conkey) AS col(num)
                       JOIN pg_attribute a ON a.attrelid = k.conrelid AND a.attnum = col.num)
                      = ARRAY['id', 'tenant_id'])",
        )
        .bind(table)
        .fetch_one(pool)
        .await
        .unwrap();
        if !has_key {
            problems.push(format!("{table}: UNIQUE (tenant_id, id) missing"));
        }
    }

    for key in tenant_foreign_keys(pool, tenant_tables).await {
        let paired = key
            .columns
            .iter()
            .zip(&key.referenced)
            .any(|(column, referenced)| column == "tenant_id" && referenced == "tenant_id");
        if !paired {
            problems.push(format!(
                "{} ({} -> {}): must map tenant_id to tenant_id (ADR-0002 A1.5), got {:?} -> {:?}",
                key.name, key.source, key.target, key.columns, key.referenced
            ));
        }
    }
    problems
}

/// Foreign keys whose source AND target are tenant tables.
async fn tenant_foreign_keys(pool: &PgPool, tenant_tables: &BTreeSet<String>) -> Vec<ForeignKey> {
    let keys: Vec<ForeignKey> = sqlx::query_as(concat!(
        "SELECT k.conname::text AS name, ",
        qualified!("k.conrelid"),
        " AS source, ",
        qualified!("k.confrelid"),
        " AS target,
                ARRAY(SELECT a.attname::text
                      FROM unnest(k.conkey) WITH ORDINALITY AS col(num, position)
                      JOIN pg_attribute a ON a.attrelid = k.conrelid AND a.attnum = col.num
                      ORDER BY col.position) AS columns,
                ARRAY(SELECT a.attname::text
                      FROM unnest(k.confkey) WITH ORDINALITY AS col(num, position)
                      JOIN pg_attribute a ON a.attrelid = k.confrelid AND a.attnum = col.num
                      ORDER BY col.position) AS referenced
         FROM pg_constraint k
         JOIN pg_class src ON src.oid = k.conrelid
         JOIN pg_namespace n ON n.oid = src.relnamespace
         WHERE k.contype = 'f' AND ",
        user_schema!("n.nspname")
    ))
    .fetch_all(pool)
    .await
    .unwrap();
    keys.into_iter()
        .filter(|k| tenant_tables.contains(&k.source) && tenant_tables.contains(&k.target))
        .collect()
}

/// Security S3: no id-existence oracle across tenants. `id` is unique across ALL tenants, so a
/// runtime role that may choose or change an `id` can probe other tenants' ids via a key conflict:
/// the runtime roles must not INSERT or UPDATE column `id` (the database generates it), and every
/// other unique index of a tenant table must contain `tenant_id`.
async fn id_problems(pool: &PgPool, tenant_tables: &BTreeSet<String>) -> Vec<String> {
    let mut problems = Vec::new();
    for table in tenant_tables {
        for role in [roles::USER, roles::WORKER] {
            let writes_id: bool = sqlx::query_scalar(
                "SELECT CASE WHEN EXISTS (SELECT 1 FROM pg_attribute
                                         WHERE attrelid = $2::regclass AND attname = 'id'
                                           AND NOT attisdropped)
                             THEN has_column_privilege($1, $2::regclass, 'id', 'INSERT')
                                  OR has_column_privilege($1, $2::regclass, 'id', 'UPDATE')
                             ELSE false END",
            )
            .bind(role)
            .bind(table)
            .fetch_one(pool)
            .await
            .unwrap();
            if writes_id {
                problems.push(format!(
                    "{table}: {role} may INSERT/UPDATE column id (ids must be generated by the database)"
                ));
            }
        }
        let cross_tenant_unique: Vec<String> = sqlx::query_scalar(
            "SELECT ic.relname::text
             FROM pg_index i JOIN pg_class ic ON ic.oid = i.indexrelid
             WHERE i.indrelid = $1::regclass AND i.indisunique
               AND NOT EXISTS (SELECT 1 FROM unnest(i.indkey) AS k(num)
                               JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = k.num
                               WHERE a.attname = 'tenant_id')
               AND NOT (i.indnatts = 1 AND i.indexprs IS NULL AND
                        (SELECT a.attname FROM pg_attribute a
                         WHERE a.attrelid = i.indrelid AND a.attnum = i.indkey[0]) = 'id')
             ORDER BY 1",
        )
        .bind(table)
        .fetch_all(pool)
        .await
        .unwrap();
        for index in cross_tenant_unique {
            problems.push(format!(
                "{table}: unique index {index} does not contain tenant_id (cross-tenant existence oracle)"
            ));
        }
    }
    problems
}

/// ADR-0002 A1.1: the runtime roles reach global tables only through definer functions — no table
/// privilege and no COLUMN privilege either (QA R1).
async fn global_access_problems(pool: &PgPool) -> Vec<String> {
    let mut problems = Vec::new();
    for role in [roles::USER, roles::WORKER] {
        for table in GLOBAL_TABLES {
            let any: bool = sqlx::query_scalar(
                "SELECT has_table_privilege($1, $2::regclass,
                            'SELECT, INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER')
                        OR has_any_column_privilege($1, $2::regclass,
                            'SELECT, INSERT, UPDATE, REFERENCES')",
            )
            .bind(role)
            .bind(table)
            .fetch_one(pool)
            .await
            .unwrap();
            if any {
                problems.push(format!(
                    "{table}: {role} has a direct (table or column) privilege on a global table"
                ));
            }
        }
    }
    problems
}

/// Security F2 (migrations invariant 9): after all migrations no runtime role and not app_definer
/// holds CREATE on any schema. A migration that grants app_definer CREATE for a function swap
/// (0007) must revoke it in the same file; a leftover grant would let that role plant objects
/// (functions, tables) that shadow or outlive the reviewed ones.
async fn schema_privilege_problems(pool: &PgPool) -> Vec<String> {
    let grants: Vec<String> = sqlx::query_scalar(
        "SELECT n.nspname::text || ': ' || r.rolname::text
         FROM pg_catalog.pg_namespace n
         CROSS JOIN pg_catalog.pg_roles r
         WHERE r.rolname = ANY ($1)
           AND n.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
           AND n.nspname NOT LIKE 'pg\\_temp\\_%'
           AND n.nspname NOT LIKE 'pg\\_toast\\_temp\\_%'
           AND pg_catalog.has_schema_privilege(r.oid, n.oid, 'CREATE')
         ORDER BY 1",
    )
    .bind([roles::USER, roles::WORKER, roles::DEFINER])
    .fetch_all(pool)
    .await
    .unwrap();
    grants
        .into_iter()
        .map(|grant| format!("{grant} holds CREATE on the schema (temporary grant not revoked?)"))
        .collect()
}

/// Security I8: no database-wide or per-role default for `app.*` (e.g. `app.tenant_id`) or
/// `search_path` on this database for the app roles. Such a default would survive the pool's
/// `RESET ALL` and apply to every new connection.
async fn setting_problems(pool: &PgPool) -> Vec<String> {
    let settings: Vec<String> = sqlx::query_scalar(
        "SELECT coalesce(d.datname::text, '(every database)') || ' / '
                || coalesce(r.rolname::text, '(every role)') || ': ' || setting
         FROM pg_db_role_setting s
         LEFT JOIN pg_database d ON d.oid = s.setdatabase
         LEFT JOIN pg_roles r ON r.oid = s.setrole
         CROSS JOIN unnest(s.setconfig) AS setting
         WHERE (s.setdatabase = 0 OR d.datname = current_database())
           AND (s.setrole = 0 OR r.rolname = ANY ($1))
           AND (setting LIKE 'app.%' OR setting LIKE 'search\\_path=%')
         ORDER BY 1",
    )
    .bind(APP_ROLES)
    .fetch_all(pool)
    .await
    .unwrap();
    settings
        .into_iter()
        .map(|setting| format!("{setting}: default for app.* / search_path not allowed"))
        .collect()
}

#[derive(Debug, sqlx::FromRow)]
struct DefinerFunction {
    name: String,
    returns: String,
    owner: String,
    config: Option<Vec<String>>,
    user_exec: bool,
    worker_exec: bool,
    public_exec: bool,
}

/// One documented row of SYSTEM_FUNCTIONS.md.
#[derive(Debug, PartialEq, Eq)]
struct Documented {
    returns: String,
    execute: BTreeSet<String>,
}

fn documented_functions() -> BTreeMap<String, Documented> {
    let text = include_str!("../SYSTEM_FUNCTIONS.md");
    let mut functions = BTreeMap::new();
    for line in text.lines() {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        // | function | returns | execute | purpose | tests |
        if cells.len() < 7 || cells[1] == "function" || cells[1].starts_with('-') {
            continue;
        }
        let execute = cells[3]
            .split(',')
            .map(str::trim)
            .filter(|role| !role.is_empty() && *role != "—")
            .map(str::to_owned)
            .collect();
        functions.insert(
            cells[1].to_owned(),
            Documented {
                returns: cells[2].to_owned(),
                execute,
            },
        );
    }
    functions
}

/// Every SECURITY DEFINER function in any user schema is owned by app_definer, pins search_path,
/// has no PUBLIC EXECUTE and matches its SYSTEM_FUNCTIONS.md row exactly (and vice versa). No
/// other function is executable by the runtime roles.
async fn function_problems(pool: &PgPool) -> Vec<String> {
    let rows: Vec<DefinerFunction> = sqlx::query_as(concat!(
        "SELECT CASE WHEN n.nspname = 'public' THEN p.proname::text
                     ELSE n.nspname || '.' || p.proname END AS name,
                pg_get_function_result(p.oid) AS returns,
                pg_get_userbyid(p.proowner)::text AS owner,
                p.proconfig AS config,
                has_function_privilege('app_user', p.oid, 'EXECUTE') AS user_exec,
                has_function_privilege('app_worker', p.oid, 'EXECUTE') AS worker_exec,
                EXISTS (SELECT 1 FROM aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) acl
                        WHERE acl.grantee = 0 AND acl.privilege_type = 'EXECUTE') AS public_exec
         FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE p.prosecdef AND ",
        user_schema!("n.nspname"),
        " ORDER BY 1"
    ))
    .fetch_all(pool)
    .await
    .unwrap();

    let mut problems = Vec::new();
    let mut actual = BTreeMap::new();
    for function in rows {
        let name = function.name;
        if function.owner != roles::DEFINER {
            problems.push(format!(
                "{name}: must be owned by app_definer (got {})",
                function.owner
            ));
        }
        if !function
            .config
            .unwrap_or_default()
            .iter()
            .any(|c| c == SEARCH_PATH)
        {
            problems.push(format!("{name}: must SET {SEARCH_PATH}"));
        }
        if function.public_exec {
            problems.push(format!("{name}: EXECUTE must be revoked from PUBLIC"));
        }
        let mut execute = BTreeSet::new();
        if function.user_exec {
            execute.insert(roles::USER.to_owned());
        }
        if function.worker_exec {
            execute.insert(roles::WORKER.to_owned());
        }
        let returns = function.returns;
        actual.insert(name, Documented { returns, execute });
    }
    let documented = documented_functions();
    if documented.is_empty() {
        problems.push("SYSTEM_FUNCTIONS.md table could not be parsed".to_owned());
    }
    for (name, function) in &actual {
        match documented.get(name) {
            None => problems.push(format!(
                "{name}: SECURITY DEFINER function not listed in SYSTEM_FUNCTIONS.md"
            )),
            Some(row) if row != function => problems.push(format!(
                "{name}: differs from SYSTEM_FUNCTIONS.md (database {function:?}, file {row:?})"
            )),
            Some(_) => {}
        }
    }
    for name in documented.keys().filter(|name| !actual.contains_key(*name)) {
        problems.push(format!(
            "{name}: listed in SYSTEM_FUNCTIONS.md but no such definer function"
        ));
    }

    // No NON-definer function in a user schema is executable by the runtime roles either
    // (e.g. migration_assign_definer).
    let callable: Vec<String> = sqlx::query_scalar(concat!(
        "SELECT p.oid::regprocedure::text FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE NOT p.prosecdef
           AND (has_function_privilege('app_user', p.oid, 'EXECUTE')
                OR has_function_privilege('app_worker', p.oid, 'EXECUTE')) AND ",
        user_schema!("n.nspname")
    ))
    .fetch_all(pool)
    .await
    .unwrap();
    for function in callable {
        problems.push(format!("{function}: executable by a runtime role"));
    }
    problems
}

/// Every guard above, on one database.
async fn all_problems(pool: &PgPool) -> Vec<String> {
    let tenant_tables = catalog_tenant_tables(pool).await;
    let mut problems = relation_problems(pool).await;
    problems.extend(tenant_column_problems(pool, &tenant_tables).await);
    problems.extend(policy_problems(pool, &tenant_tables).await);
    problems.extend(key_problems(pool, &tenant_tables).await);
    problems.extend(id_problems(pool, &tenant_tables).await);
    problems.extend(global_access_problems(pool).await);
    problems.extend(setting_problems(pool).await);
    problems.extend(schema_privilege_problems(pool).await);
    problems.extend(function_problems(pool).await);
    problems
}

// ---------------------------------------------------------------------------------------------
// The guard on the real migrations.

#[tokio::test]
async fn the_migrated_schema_passes_every_catalog_guard() {
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;
    let problems = all_problems(&admin).await;
    assert!(
        problems.is_empty(),
        "catalog problems:\n{}",
        problems.join("\n")
    );
    // Sanity: the guard really saw the tables and keys it is meant to check.
    let tenant_tables = catalog_tenant_tables(&admin).await;
    assert!(tenant_tables.len() >= 4, "{tenant_tables:?}");
    assert!(
        tenant_foreign_keys(&admin, &tenant_tables).await.len() >= 2,
        "expected the demo_notes and membership_roles composite FKs"
    );
    admin.close().await;
    db.drop_database().await;
}

#[tokio::test]
async fn every_tenant_table_has_read_and_write_isolation_fixtures() {
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;
    let tested: BTreeSet<String> = TENANT_TABLES
        .iter()
        .map(|t| format!("public.{}", t.name))
        .collect();
    assert_eq!(
        catalog_tenant_tables(&admin).await,
        tested,
        "every tenant table needs its entry (with insert fixture) in tests/common TENANT_TABLES: \
         tests/isolation.rs then runs the read AND write isolation tests on it"
    );
    admin.close().await;
    db.drop_database().await;
}

// ---------------------------------------------------------------------------------------------
// Mutation tests: each applies a known-bad migration and asserts the guard reports it.

/// Applies `ddl` as app_migrator (what a future migration could do) and returns the guard report.
async fn problems_after(ddl: &'static str) -> Vec<String> {
    problems_after_with_search_path(ddl, None).await
}

/// Like [`problems_after`]; with `Some(path)` the guard inspects through a session whose
/// search_path is `path` (a hostile admin session setting).
async fn problems_after_with_search_path(
    ddl: &'static str,
    search_path: Option<&'static str>,
) -> Vec<String> {
    let db = TestDb::create().await;
    sqlx::raw_sql(ddl)
        .execute(db.migrator())
        .await
        .expect("bad migration applies");
    let admin = match search_path {
        Some(path) => db.admin_pool_with_search_path(path).await,
        None => db.admin_pool().await,
    };
    let problems = all_problems(&admin).await;
    admin.close().await;
    db.drop_database().await;
    problems
}

fn assert_reported(problems: &[String], expected: &[&str]) {
    for needle in expected {
        assert!(
            problems.iter().any(|p| p.contains(needle)),
            "the guard must report `{needle}`; it reported:\n{}",
            problems.join("\n")
        );
    }
}

#[tokio::test]
async fn the_guard_inspects_every_schema_not_only_public() {
    let problems = problems_after(
        "CREATE SCHEMA hr;
         GRANT USAGE ON SCHEMA hr TO app_user, app_worker;
         CREATE TABLE hr.leaky (id uuid PRIMARY KEY, tenant_id uuid, secret text);
         GRANT SELECT, INSERT ON hr.leaky TO app_user, app_worker;
         CREATE FUNCTION hr.probe_door() RETURNS SETOF uuid LANGUAGE sql SECURITY DEFINER
             AS $$ SELECT id FROM public.tenants $$;
         GRANT EXECUTE ON FUNCTION hr.probe_door() TO app_user;
         CREATE MATERIALIZED VIEW hr.tenant_copy AS SELECT id FROM public.tenants;
         CREATE VIEW hr.user_list AS SELECT id, email FROM public.users;
         GRANT SELECT ON hr.user_list TO app_user;",
    )
    .await;
    assert_reported(
        &problems,
        &[
            "hr.leaky: ROW LEVEL SECURITY not ENABLED",
            "hr.leaky: ROW LEVEL SECURITY not FORCED",
            "hr.leaky: policy tenant_isolation missing",
            "hr.leaky: tenant_id must be NOT NULL",
            "hr.leaky: UNIQUE (tenant_id, id) missing",
            "hr.probe_door: must be owned by app_definer",
            "hr.probe_door: must SET",
            "hr.probe_door: SECURITY DEFINER function not listed in SYSTEM_FUNCTIONS.md",
            "hr.tenant_copy: materialized views and foreign tables are not allowed",
            "hr.user_list: a view usable by a runtime role must be security_invoker",
        ],
    );
}

#[tokio::test]
async fn the_guard_allows_definer_read_policies_only_on_the_listed_tables() {
    let problems = problems_after(
        "CREATE POLICY definer_read ON demo_notes FOR SELECT TO app_definer USING (true);
         CREATE POLICY definer_write ON user_memberships FOR UPDATE TO app_definer USING (true);",
    )
    .await;
    assert_reported(
        &problems,
        &[
            "public.demo_notes.definer_read: extra policy not allowed",
            "public.user_memberships.definer_write: extra policy not allowed",
        ],
    );
    assert_eq!(problems.len(), 2, "{problems:?}");
}

#[tokio::test]
async fn the_guard_names_tables_by_schema_whatever_the_search_path() {
    // Security I7: tables named like allow-listed ones, in a schema that comes FIRST in the
    // inspecting session's search_path. A name printed via regclass would lose its schema here
    // ("sessions" -> treated as the global table, "user_memberships" -> allow-listed policy).
    let problems = problems_after_with_search_path(
        "CREATE SCHEMA shadow;
         CREATE TABLE shadow.sessions (id uuid PRIMARY KEY, tenant_id uuid);
         CREATE TABLE shadow.user_memberships (
             id uuid PRIMARY KEY, tenant_id uuid NOT NULL REFERENCES public.tenants (id),
             UNIQUE (tenant_id, id));
         ALTER TABLE shadow.user_memberships ENABLE ROW LEVEL SECURITY;
         ALTER TABLE shadow.user_memberships FORCE ROW LEVEL SECURITY;
         CREATE POLICY tenant_isolation ON shadow.user_memberships
             USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
             WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
         CREATE POLICY definer_read ON shadow.user_memberships FOR SELECT TO app_definer USING (true);",
        Some("shadow, public"),
    )
    .await;
    assert_reported(
        &problems,
        &[
            "shadow.sessions: ROW LEVEL SECURITY not ENABLED",
            "shadow.user_memberships.definer_read: extra policy not allowed",
        ],
    );
    // The real tables are still recognised by their qualified names: no noise about them.
    assert!(
        !problems.iter().any(|p| p.starts_with("public.")),
        "{problems:?}"
    );
}

#[tokio::test]
async fn the_guard_sees_column_level_grants_on_global_tables_and_views() {
    // QA R1: column grants are invisible to has_table_privilege.
    let problems = problems_after(
        "GRANT SELECT (id, tenant_id, user_id) ON public.sessions TO app_user;
         CREATE VIEW public.session_peek AS SELECT id, tenant_id FROM public.sessions;
         GRANT SELECT (id, tenant_id) ON public.session_peek TO app_worker;",
    )
    .await;
    assert_reported(
        &problems,
        &[
            "public.sessions: app_user has a direct (table or column) privilege on a global table",
            "public.session_peek: a view usable by a runtime role must be security_invoker",
        ],
    );
    assert_eq!(problems.len(), 2, "{problems:?}");
}

#[tokio::test]
async fn the_guard_refuses_runtime_written_ids_and_cross_tenant_unique_keys() {
    // Security S3: a runtime role that may set `id`, or a unique key without tenant_id, lets one
    // tenant learn whether a value exists in another tenant (unique violation vs. success).
    let problems = problems_after(
        "CREATE TABLE open_ids (
             id        uuid PRIMARY KEY DEFAULT gen_random_uuid(),
             tenant_id uuid NOT NULL REFERENCES tenants (id),
             code      text NOT NULL UNIQUE,
             UNIQUE (tenant_id, id)
         );
         CREATE UNIQUE INDEX open_ids_lower_code ON open_ids (lower(code));
         ALTER TABLE open_ids ENABLE ROW LEVEL SECURITY;
         ALTER TABLE open_ids FORCE ROW LEVEL SECURITY;
         CREATE POLICY tenant_isolation ON open_ids
             USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
             WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
         GRANT SELECT, INSERT ON open_ids TO app_user;
         GRANT UPDATE (id) ON open_ids TO app_worker;",
    )
    .await;
    assert_reported(
        &problems,
        &[
            "public.open_ids: app_user may INSERT/UPDATE column id",
            "public.open_ids: app_worker may INSERT/UPDATE column id",
            "public.open_ids: unique index open_ids_code_key does not contain tenant_id",
            "public.open_ids: unique index open_ids_lower_code does not contain tenant_id",
        ],
    );
    assert_eq!(problems.len(), 4, "{problems:?}");
}

#[tokio::test]
async fn the_guard_refuses_database_defaults_for_the_tenant_setting_and_search_path() {
    // Security I8. app_migrator owns the database: a migration can set a database default for
    // search_path. For app.tenant_id PostgreSQL 17 already refuses it (a placeholder setting needs a
    // superuser), but an operator (superuser) could still do it by hand.
    const SET_TENANT: &str = "DO $$ BEGIN
             EXECUTE format('ALTER DATABASE %I SET app.tenant_id = %L',
                            current_database(), '00000000-0000-0000-0000-000000000001');
         END $$;";
    let db = TestDb::create().await;
    let refused = sqlx::raw_sql(SET_TENANT)
        .execute(db.migrator())
        .await
        .unwrap_err();
    assert_eq!(
        db::DbError::from(refused).sqlstate().as_deref(),
        Some("42501"),
        "app_migrator must not be able to set a database default for app.tenant_id"
    );
    sqlx::raw_sql(
        "DO $$ BEGIN
             EXECUTE format('ALTER DATABASE %I SET search_path = public', current_database());
         END $$;",
    )
    .execute(db.migrator())
    .await
    .expect("a migration can set a database default search_path");
    let admin = db.admin_pool().await;
    sqlx::raw_sql(SET_TENANT).execute(&admin).await.unwrap();
    let problems = all_problems(&admin).await;
    admin.close().await;
    db.drop_database().await;
    assert_reported(
        &problems,
        &[
            "(every role): app.tenant_id=00000000-0000-0000-0000-000000000001: default for app.* / search_path not allowed",
            "(every role): search_path=public: default for app.* / search_path not allowed",
        ],
    );
    assert_eq!(problems.len(), 2, "{problems:?}");
}

#[tokio::test]
async fn the_guard_refuses_leftover_create_privileges_on_schemas() {
    // Security F2: a function-swap migration that forgets to revoke app_definer's temporary
    // CREATE on public, and a new schema that hands CREATE to a runtime role.
    let problems = problems_after(
        "GRANT CREATE ON SCHEMA public TO app_definer;
         CREATE SCHEMA scratch;
         GRANT USAGE, CREATE ON SCHEMA scratch TO app_worker;",
    )
    .await;
    assert_reported(
        &problems,
        &[
            "public: app_definer holds CREATE on the schema",
            "scratch: app_worker holds CREATE on the schema",
        ],
    );
    assert_eq!(problems.len(), 2, "{problems:?}");
}

#[tokio::test]
async fn the_guard_enforces_tenant_id_column_rules_and_composite_key_pairing() {
    let problems = problems_after(
        "CREATE TABLE weak_links (
             id            uuid PRIMARY KEY,
             tenant_id     uuid,
             membership_id uuid NOT NULL,
             UNIQUE (tenant_id, id),
             CONSTRAINT weak_links_swapped_fk FOREIGN KEY (membership_id, tenant_id)
                 REFERENCES user_memberships (tenant_id, id)
         );
         ALTER TABLE weak_links ENABLE ROW LEVEL SECURITY;
         ALTER TABLE weak_links FORCE ROW LEVEL SECURITY;
         CREATE POLICY tenant_isolation ON weak_links
             USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
             WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);",
    )
    .await;
    assert_reported(
        &problems,
        &[
            "public.weak_links: tenant_id must be NOT NULL",
            "public.weak_links: tenant_id has no FOREIGN KEY (tenant_id) REFERENCES tenants (id)",
            "weak_links_swapped_fk (public.weak_links -> public.user_memberships): must map tenant_id to tenant_id",
        ],
    );
    assert_eq!(problems.len(), 3, "{problems:?}");
}
