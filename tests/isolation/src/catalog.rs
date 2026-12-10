//! Closed-world and hardening checks read from the PostgreSQL catalog of a migrated database, in
//! EVERY user schema (not only `public`). Each returns problems (strings naming the object), never
//! panics, so tests/coverage.rs and tests/catalog_hardening.rs can prove each check goes red on a
//! deliberately broken migration (canaries).
//!
//! Inspect through a superuser pool ([`db::testing::TestDb::admin_pool`]).

use std::collections::{BTreeMap, BTreeSet};

use sqlx::PgPool;

use crate::registry::{
    DEFINER_READ_POLICIES, GLOBAL_TABLES, ROLE_MEMBERSHIPS, RUNTIME_ROLES, TENANT_TABLES,
};

/// SQL condition "this schema column is a user schema" (everything but PostgreSQL's own schemas).
macro_rules! user_schema {
    ($column:literal) => {
        concat!(
            "(",
            $column,
            " NOT IN ('pg_catalog', 'information_schema') AND ",
            $column,
            " NOT LIKE 'pg\\_toast%' AND ",
            $column,
            " NOT LIKE 'pg\\_temp\\_%')"
        )
    };
}

/// The policy expression of ADR-0002 §3, as PostgreSQL prints it back.
pub const TENANT_POLICY_EXPR: &str =
    "(tenant_id = (NULLIF(current_setting('app.tenant_id'::text, true), ''::text))::uuid)";

/// SYSTEM_FUNCTIONS.md, the documented list of definer functions (owned by claude-db).
pub const SYSTEM_FUNCTIONS_MD: &str =
    include_str!("../../../backend/crates/db/SYSTEM_FUNCTIONS.md");

#[derive(Debug, sqlx::FromRow)]
struct Relation {
    name: String,
    kind: String,
    rls: bool,
    force: bool,
    has_tenant_id: bool,
    security_invoker: bool,
}

async fn relations(pool: &PgPool) -> Vec<Relation> {
    sqlx::query_as(concat!(
        "SELECT format('%I.%I', n.nspname, c.relname) AS name, c.relkind::text AS kind,
                c.relrowsecurity AS rls, c.relforcerowsecurity AS force,
                EXISTS (SELECT 1 FROM pg_attribute a
                        WHERE a.attrelid = c.oid AND a.attname = 'tenant_id' AND NOT a.attisdropped)
                    AS has_tenant_id,
                coalesce((SELECT bool_or(o.option IN ('security_invoker=true', 'security_invoker=on',
                                                      'security_invoker=1', 'security_invoker=yes'))
                          FROM unnest(c.reloptions) AS o(option)), false) AS security_invoker
         FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE c.relkind IN ('r', 'p', 'f', 'm', 'v') AND ",
        user_schema!("n.nspname"),
        " ORDER BY 1"
    ))
    .fetch_all(pool)
    .await
    .expect("catalog: relations")
}

fn registered_tenant_tables() -> BTreeSet<String> {
    TENANT_TABLES.iter().map(|t| t.name.to_owned()).collect()
}

fn global_tables() -> BTreeSet<String> {
    GLOBAL_TABLES.iter().map(|t| t.name.to_owned()).collect()
}

/// I-COV-1: the set of tables with a `tenant_id` column equals the registry (tenant tables + the
/// A1.7 global tables that carry a tenant_id), both directions.
pub async fn cov1_problems(pool: &PgPool) -> Vec<String> {
    let with_tenant_id: BTreeSet<String> = relations(pool)
        .await
        .into_iter()
        .filter(|r| matches!(r.kind.as_str(), "r" | "p" | "f") && r.has_tenant_id)
        .map(|r| r.name)
        .collect();
    let mut expected = registered_tenant_tables();
    expected.extend(
        GLOBAL_TABLES
            .iter()
            .filter(|g| g.has_tenant_id)
            .map(|g| g.name.to_owned()),
    );
    let mut problems = Vec::new();
    for table in with_tenant_id.difference(&expected) {
        problems.push(format!(
            "{table}: has a tenant_id column but is not in the isolation registry (TENANT_TABLES)"
        ));
    }
    for table in expected.difference(&with_tenant_id) {
        problems.push(format!(
            "{table}: registered as having a tenant_id column, but the catalog has no such table/column"
        ));
    }
    problems
}

/// I-COV-4: every table / foreign table / materialized view in a user schema is a registered tenant
/// table or on the A1.1 global allow-list; every allow-list entry exists; no runtime role holds any
/// privilege (table or column level) on a global table beyond its listed SELECT.
pub async fn cov4_problems(pool: &PgPool) -> Vec<String> {
    let tenant = registered_tenant_tables();
    let global = global_tables();
    let mut problems = Vec::new();
    let mut existing = BTreeSet::new();
    for relation in relations(pool).await {
        if relation.kind == "v" {
            continue; // views: I-SQL-8 (security_invoker)
        }
        existing.insert(relation.name.clone());
        if !tenant.contains(&relation.name) && !global.contains(&relation.name) {
            problems.push(format!(
                "{}: neither a registered tenant table nor on the ADR-0002 A1.1 global allow-list",
                relation.name
            ));
        }
    }
    for name in global.difference(&existing) {
        problems.push(format!(
            "{name}: on the global allow-list but no such table (stale entry)"
        ));
    }
    for table in GLOBAL_TABLES.iter().filter(|g| existing.contains(g.name)) {
        for role in RUNTIME_ROLES {
            let table_privileges = if table.runtime_select {
                "INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER, MAINTAIN"
            } else {
                "SELECT, INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER, MAINTAIN"
            };
            let column_privileges = if table.runtime_select {
                "INSERT, UPDATE, REFERENCES"
            } else {
                "SELECT, INSERT, UPDATE, REFERENCES"
            };
            let any: bool = sqlx::query_scalar(
                "SELECT has_table_privilege($1, $2::regclass, $3)
                        OR has_any_column_privilege($1, $2::regclass, $4)",
            )
            .bind(role)
            .bind(table.name)
            .bind(table_privileges)
            .bind(column_privileges)
            .fetch_one(pool)
            .await
            .expect("catalog: global privileges");
            if any {
                problems.push(format!(
                    "{}: {role} holds a direct (table or column) privilege on a global table",
                    table.name
                ));
            }
        }
    }
    problems
}

#[derive(Debug, sqlx::FromRow)]
struct DefinerFunction {
    /// `pg_proc.oid` as int8: every per-function check is keyed by oid, never by name, so an
    /// overload (same name, other arguments) cannot hide behind a documented sibling.
    oid: i64,
    name: String,
    /// `oid::regprocedure`, e.g. `auth_find_user(text)`: used in messages.
    signature: String,
    returns: String,
    owner: String,
    config: Option<Vec<String>>,
    public_exec: bool,
}

/// One row of SYSTEM_FUNCTIONS.md: name → (result signature, EXECUTE roles).
pub fn documented_definers() -> BTreeMap<String, (String, BTreeSet<String>)> {
    let mut functions = BTreeMap::new();
    for line in SYSTEM_FUNCTIONS_MD.lines() {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        // | function | returns | execute | purpose | tests |
        if cells.len() < 7 || cells[1] == "function" || cells[1].starts_with('-') {
            continue;
        }
        let execute = cells[3]
            .split(',')
            .map(str::trim)
            .filter(|role| !role.is_empty() && *role != "—" && *role != "-")
            .map(str::to_owned)
            .collect();
        functions.insert(cells[1].to_owned(), (cells[2].to_owned(), execute));
    }
    functions
}

/// I-COV-3 (a)–(d): the closed world of SECURITY DEFINER functions, taken from `pg_proc`.
pub async fn cov3_problems(pool: &PgPool) -> Vec<String> {
    let rows: Vec<DefinerFunction> = sqlx::query_as(concat!(
        "SELECT p.oid::int8 AS oid,
                CASE WHEN n.nspname = 'public' THEN p.proname::text
                     ELSE n.nspname || '.' || p.proname END AS name,
                p.oid::regprocedure::text AS signature,
                pg_get_function_result(p.oid) AS returns,
                pg_get_userbyid(p.proowner)::text AS owner,
                p.proconfig AS config,
                EXISTS (SELECT 1 FROM aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) acl
                        WHERE acl.grantee = 0 AND acl.privilege_type = 'EXECUTE') AS public_exec
         FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE p.prosecdef AND ",
        user_schema!("n.nspname"),
        " ORDER BY 2, 3"
    ))
    .fetch_all(pool)
    .await
    .expect("catalog: definer functions");
    let schemas: BTreeSet<String> = sqlx::query_scalar("SELECT nspname::text FROM pg_namespace")
        .fetch_all(pool)
        .await
        .expect("catalog: schemas")
        .into_iter()
        .collect();
    // Every login role that is not a superuser (a superuser passes every privilege check anyway).
    let login_roles: Vec<String> = sqlx::query_scalar(
        "SELECT rolname::text FROM pg_roles WHERE rolcanlogin AND NOT rolsuper ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .expect("catalog: login roles");

    let documented = documented_definers();
    let mut problems = Vec::new();
    if documented.is_empty() {
        problems.push("SYSTEM_FUNCTIONS.md: the function table could not be parsed".to_owned());
    }
    // SYSTEM_FUNCTIONS.md lists names only, so an overloaded definer cannot be documented: every
    // definer name must map to exactly one pg_proc row.
    let mut overloads: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for function in &rows {
        overloads
            .entry(function.name.clone())
            .or_default()
            .push(function.signature.clone());
    }
    for (name, signatures) in overloads.iter().filter(|(_, s)| s.len() > 1) {
        problems.push(format!(
            "{name}: overloaded SECURITY DEFINER function ({}); each definer name must be unique",
            signatures.join(", ")
        ));
    }
    let mut actual = BTreeSet::new();
    for function in rows {
        let name = function.name.clone();
        let signature = function.signature.clone();
        actual.insert(name.clone());
        // (a) documented, same result signature
        match documented.get(&name) {
            None => problems.push(format!(
                "{name}: SECURITY DEFINER function not listed in SYSTEM_FUNCTIONS.md"
            )),
            Some((returns, _)) if *returns != function.returns => problems.push(format!(
                "{name}: returns `{}` but SYSTEM_FUNCTIONS.md says `{returns}`",
                function.returns
            )),
            Some(_) => {}
        }
        // (b) owner
        if function.owner != "app_definer" {
            problems.push(format!(
                "{name}: owned by {} (must be app_definer)",
                function.owner
            ));
        }
        // (c) fixed search_path, pg_temp explicitly last
        problems.extend(search_path_problems(
            &name,
            function.config.as_deref(),
            &schemas,
        ));
        // (d) EXECUTE: not PUBLIC, exactly the documented login roles — checked per oid
        if function.public_exec {
            problems.push(format!("{name}: EXECUTE is granted to PUBLIC"));
        }
        let mut executes = BTreeSet::new();
        for role in &login_roles {
            let can: bool =
                sqlx::query_scalar("SELECT has_function_privilege($1, $2::int8::oid, 'EXECUTE')")
                    .bind(role)
                    .bind(function.oid)
                    .fetch_one(pool)
                    .await
                    .expect("catalog: execute privilege");
            if can {
                executes.insert(role.clone());
            }
        }
        if let Some((_, expected)) = documented.get(&name)
            && executes != *expected
        {
            problems.push(format!(
                "{name}: EXECUTE held by {executes:?}, SYSTEM_FUNCTIONS.md says {expected:?} \
                 ({signature})"
            ));
        }
    }
    for name in documented.keys().filter(|name| !actual.contains(*name)) {
        problems.push(format!(
            "{name}: listed in SYSTEM_FUNCTIONS.md but no such SECURITY DEFINER function"
        ));
    }

    // The definer list is the ONLY set of doors: no other function in a user schema may be
    // executable by a runtime role.
    let callable: Vec<String> = sqlx::query_scalar(concat!(
        "SELECT p.oid::regprocedure::text FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE NOT p.prosecdef
           AND (has_function_privilege('app_user', p.oid, 'EXECUTE')
                OR has_function_privilege('app_worker', p.oid, 'EXECUTE')) AND ",
        user_schema!("n.nspname"),
        " ORDER BY 1"
    ))
    .fetch_all(pool)
    .await
    .expect("catalog: callable functions");
    for function in callable {
        problems.push(format!(
            "{function}: a non-definer function in an app schema is executable by a runtime role"
        ));
    }
    problems
}

/// I-COV-3 (c): `proconfig` pins `search_path` to existing schemas, no `$user`, and `pg_temp`
/// explicitly LAST. Absent is not safe: when `pg_temp` is not listed, PostgreSQL searches it
/// FIRST for relations and types, so a temp table could shadow an unqualified table.
pub fn search_path_problems(
    name: &str,
    config: Option<&[String]>,
    schemas: &BTreeSet<String>,
) -> Vec<String> {
    let Some(setting) = config
        .unwrap_or_default()
        .iter()
        .find_map(|entry| entry.strip_prefix("search_path="))
    else {
        return vec![format!(
            "{name}: no fixed search_path (SET search_path missing)"
        )];
    };
    let entries: Vec<String> = setting
        .split(',')
        .map(|entry| entry.trim().trim_matches('"').to_owned())
        .collect();
    let mut problems = Vec::new();
    if entries.iter().all(String::is_empty) {
        problems.push(format!("{name}: search_path is empty"));
    }
    for (index, entry) in entries.iter().enumerate() {
        if entry == "pg_temp" {
            if index + 1 != entries.len() {
                problems.push(format!(
                    "{name}: pg_temp must be last in search_path (got {setting})"
                ));
            }
        } else if entry.starts_with('$') || !schemas.contains(entry) {
            problems.push(format!(
                "{name}: search_path entry `{entry}` is not a fixed existing schema"
            ));
        }
    }
    if !entries.iter().any(|entry| entry == "pg_temp") {
        problems.push(format!(
            "{name}: pg_temp is absent from search_path, so it is searched first; list it last \
             (got {setting})"
        ));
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

/// I-SQL-8: RLS, policies, unique keys, views, materialized views, privileges that bypass RLS, and
/// the runtime roles themselves (attributes, ownership, full membership set).
pub async fn sql8_problems(pool: &PgPool) -> Vec<String> {
    let mut problems = Vec::new();
    let relations = relations(pool).await;
    let tenant = registered_tenant_tables();

    for relation in &relations {
        let name = &relation.name;
        if tenant.contains(name) {
            if !relation.rls {
                problems.push(format!("{name}: ROW LEVEL SECURITY not ENABLED"));
            }
            if !relation.force {
                problems.push(format!("{name}: ROW LEVEL SECURITY not FORCED"));
            }
        }
        if relation.kind == "v" && !relation.security_invoker {
            problems.push(format!("{name}: view without security_invoker = true"));
        }
    }

    // Policies.
    let policies: Vec<Policy> = sqlx::query_as(concat!(
        "SELECT format('%I.%I', schemaname, tablename) AS table_name, policyname::text AS name,
                cmd::text AS command, permissive = 'PERMISSIVE' AS permissive,
                roles::text[] AS roles, qual, with_check
         FROM pg_policies WHERE ",
        user_schema!("schemaname"),
        " ORDER BY 1, 2"
    ))
    .fetch_all(pool)
    .await
    .expect("catalog: policies");
    for table in &tenant {
        match policies
            .iter()
            .find(|p| &p.table_name == table && p.name == "tenant_isolation")
        {
            None => problems.push(format!("{table}: policy tenant_isolation missing")),
            Some(policy) => {
                if policy.command != "ALL" || !policy.permissive || policy.roles != ["public"] {
                    problems.push(format!(
                        "{table}: tenant_isolation must be PERMISSIVE FOR ALL TO PUBLIC (got {} {} {:?})",
                        policy.command, policy.permissive, policy.roles
                    ));
                }
                if policy.qual.as_deref() != Some(TENANT_POLICY_EXPR) {
                    problems.push(format!(
                        "{table}: tenant_isolation USING is {:?}, not the ADR-0002 §3 expression",
                        policy.qual
                    ));
                }
                if policy.with_check.as_deref() != Some(TENANT_POLICY_EXPR) {
                    problems.push(format!(
                        "{table}: tenant_isolation WITH CHECK is {:?}, not the ADR-0002 §3 expression",
                        policy.with_check
                    ));
                }
            }
        }
    }
    for policy in policies.iter().filter(|p| p.name != "tenant_isolation") {
        let listed =
            DEFINER_READ_POLICIES.contains(&(policy.table_name.as_str(), policy.name.as_str()));
        if !listed || policy.command != "SELECT" || policy.roles != ["app_definer"] {
            problems.push(format!(
                "{}.{}: extra policy (only the listed FOR SELECT TO app_definer policies are allowed)",
                policy.table_name, policy.name
            ));
        }
    }

    // Unique keys must contain tenant_id (else a duplicate error says "B has this value"). The
    // single-column `id` key is allowed only while no runtime role can choose an id (checked below).
    for table in tenant
        .iter()
        .filter(|t| relations.iter().any(|r| &r.name == *t))
    {
        let unique_without_tenant: Vec<String> = sqlx::query_scalar(
            "SELECT ic.relname::text
             FROM pg_index i JOIN pg_class ic ON ic.oid = i.indexrelid
             WHERE i.indrelid = $1::regclass AND i.indisunique
               AND NOT EXISTS (SELECT 1 FROM unnest(i.indkey) AS k(num)
                               JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = k.num
                               WHERE a.attname = 'tenant_id')
               AND NOT (i.indnatts = 1 AND i.indexprs IS NULL
                        AND (SELECT a.attname FROM pg_attribute a
                             WHERE a.attrelid = i.indrelid AND a.attnum = i.indkey[0]) = 'id')
             ORDER BY 1",
        )
        .bind(table)
        .fetch_all(pool)
        .await
        .expect("catalog: unique indexes");
        for index in unique_without_tenant {
            problems.push(format!(
                "{table}: unique index {index} does not contain tenant_id (cross-tenant existence oracle)"
            ));
        }
        for role in RUNTIME_ROLES {
            let (writes_id, bypass): (bool, bool) = sqlx::query_as(
                "SELECT coalesce((SELECT has_column_privilege($1, $2::regclass, 'id', 'INSERT')
                                         OR has_column_privilege($1, $2::regclass, 'id', 'UPDATE')
                                  FROM pg_attribute WHERE attrelid = $2::regclass AND attname = 'id'
                                    AND NOT attisdropped), false),
                        has_table_privilege($1, $2::regclass, 'TRUNCATE, TRIGGER, REFERENCES, MAINTAIN')",
            )
            .bind(role)
            .bind(table)
            .fetch_one(pool)
            .await
            .expect("catalog: runtime privileges");
            if writes_id {
                problems.push(format!(
                    "{table}: {role} may INSERT/UPDATE column id (ids must come from the database)"
                ));
            }
            if bypass {
                problems.push(format!(
                    "{table}: {role} holds TRUNCATE / TRIGGER / REFERENCES / MAINTAIN (TRUNCATE ignores RLS)"
                ));
            }
        }
    }

    // Materialized views never see RLS: none may read a tenant table.
    let matview_reads: Vec<(String, String)> = sqlx::query_as(concat!(
        "SELECT DISTINCT format('%I.%I', mn.nspname, mv.relname), format('%I.%I', tn.nspname, t.relname)
         FROM pg_class mv JOIN pg_namespace mn ON mn.oid = mv.relnamespace
         JOIN pg_rewrite rw ON rw.ev_class = mv.oid
         JOIN pg_depend d ON d.classid = 'pg_rewrite'::regclass AND d.objid = rw.oid
                          AND d.refclassid = 'pg_class'::regclass
         JOIN pg_class t ON t.oid = d.refobjid AND t.oid <> mv.oid
         JOIN pg_namespace tn ON tn.oid = t.relnamespace
         WHERE mv.relkind = 'm' AND ",
        user_schema!("mn.nspname"),
        " ORDER BY 1, 2"
    ))
    .fetch_all(pool)
    .await
    .expect("catalog: materialized views");
    for (view, table) in matview_reads {
        if tenant.contains(&table) {
            problems.push(format!(
                "{view}: materialized view reads tenant table {table} (RLS does not apply to it)"
            ));
        }
    }

    // The runtime roles: attributes, ownership, memberships.
    for (role, expected) in ROLE_MEMBERSHIPS {
        let attributes: Option<(bool, bool, bool, bool, bool)> = sqlx::query_as(
            "SELECT rolsuper, rolbypassrls, rolcreaterole, rolcreatedb, rolreplication
             FROM pg_roles WHERE rolname = $1",
        )
        .bind(role)
        .fetch_optional(pool)
        .await
        .expect("catalog: role attributes");
        match attributes {
            None => problems.push(format!("{role}: role does not exist")),
            Some((false, false, false, false, false)) => {}
            Some(flags) => problems.push(format!(
                "{role}: SUPERUSER/BYPASSRLS/CREATEROLE/CREATEDB/REPLICATION must all be off (got {flags:?})"
            )),
        }
        let member_of: BTreeSet<String> = sqlx::query_scalar(
            "WITH RECURSIVE m(roleid) AS (
                 SELECT a.roleid FROM pg_auth_members a JOIN pg_roles r ON r.oid = a.member
                 WHERE r.rolname = $1
                 UNION
                 SELECT a.roleid FROM m JOIN pg_auth_members a ON a.member = m.roleid)
             SELECT r.rolname::text FROM m JOIN pg_roles r ON r.oid = m.roleid",
        )
        .bind(role)
        .fetch_all(pool)
        .await
        .expect("catalog: memberships")
        .into_iter()
        .collect();
        let expected: BTreeSet<String> = expected.iter().map(|r| (*r).to_owned()).collect();
        if member_of != expected {
            problems.push(format!(
                "{role}: member of {member_of:?}, documented {expected:?} (bootstrap/roles.sql)"
            ));
        }
    }
    for role in RUNTIME_ROLES {
        let owned: Vec<String> = sqlx::query_scalar(
            "SELECT 'relation ' || c.oid::regclass::text FROM pg_class c
               WHERE c.relowner = (SELECT oid FROM pg_roles WHERE rolname = $1)
             UNION ALL SELECT 'function ' || p.oid::regprocedure::text FROM pg_proc p
               WHERE p.proowner = (SELECT oid FROM pg_roles WHERE rolname = $1)
             UNION ALL SELECT 'schema ' || n.nspname::text FROM pg_namespace n
               WHERE n.nspowner = (SELECT oid FROM pg_roles WHERE rolname = $1)
             UNION ALL SELECT 'type ' || t.oid::regtype::text FROM pg_type t
               WHERE t.typowner = (SELECT oid FROM pg_roles WHERE rolname = $1)",
        )
        .bind(role)
        .fetch_all(pool)
        .await
        .expect("catalog: ownership");
        for object in owned {
            problems.push(format!(
                "{object}: owned by runtime role {role} (owners bypass privileges)"
            ));
        }
    }
    problems
}

/// I-SQL-11 (static half): tenant tables use UUID ids, and no sequence / identity column a runtime
/// role can see counts rows across tenants.
pub async fn sql11_problems(pool: &PgPool) -> Vec<String> {
    let mut problems = Vec::new();
    for table in registered_tenant_tables() {
        let id_type: Option<String> = sqlx::query_scalar(
            "SELECT format_type(atttypid, atttypmod) FROM pg_attribute
             WHERE attrelid = to_regclass($1) AND attname = 'id' AND NOT attisdropped",
        )
        .bind(&table)
        .fetch_optional(pool)
        .await
        .expect("catalog: id type");
        match id_type.as_deref() {
            Some("uuid") => {}
            Some(other) => problems.push(format!("{table}: id is {other}, not uuid")),
            None => problems.push(format!("{table}: no id column")),
        }
        let counters: Vec<String> = sqlx::query_scalar(
            "SELECT a.attname::text FROM pg_attribute a
             LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum
             WHERE a.attrelid = to_regclass($1) AND a.attnum > 0 AND NOT a.attisdropped
               AND (a.attidentity <> '' OR pg_get_expr(d.adbin, d.adrelid) ILIKE '%nextval(%')
             ORDER BY 1",
        )
        .bind(&table)
        .fetch_all(pool)
        .await
        .expect("catalog: counters");
        for column in counters {
            problems.push(format!(
                "{table}.{column}: filled from a sequence shared by all tenants (reveals volume)"
            ));
        }
    }
    let visible_sequences: Vec<String> = sqlx::query_scalar(concat!(
        "SELECT format('%I.%I', n.nspname, c.relname) FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE c.relkind = 'S' AND ",
        user_schema!("n.nspname"),
        " AND (has_sequence_privilege('app_user', c.oid, 'USAGE, SELECT, UPDATE')
              OR has_sequence_privilege('app_worker', c.oid, 'USAGE, SELECT, UPDATE'))
         ORDER BY 1"
    ))
    .fetch_all(pool)
    .await
    .expect("catalog: sequences");
    for sequence in visible_sequences {
        problems.push(format!(
            "{sequence}: sequence readable by a runtime role (cross-tenant volume counter)"
        ));
    }
    problems
}

/// Foreign keys whose source AND target are registered tenant tables: `schema.table.constraint` →
/// whether `tenant_id` is paired with `tenant_id`.
pub async fn tenant_foreign_keys(pool: &PgPool) -> BTreeMap<String, bool> {
    let rows: Vec<(String, String, String, bool)> = sqlx::query_as(concat!(
        "SELECT format('%I.%I', sn.nspname, s.relname), format('%I.%I', tn.nspname, t.relname),
                k.conname::text,
                EXISTS (SELECT 1 FROM unnest(k.conkey, k.confkey) AS pair(src, dst)
                        JOIN pg_attribute sa ON sa.attrelid = k.conrelid AND sa.attnum = pair.src
                        JOIN pg_attribute ta ON ta.attrelid = k.confrelid AND ta.attnum = pair.dst
                        WHERE sa.attname = 'tenant_id' AND ta.attname = 'tenant_id')
         FROM pg_constraint k
         JOIN pg_class s ON s.oid = k.conrelid JOIN pg_namespace sn ON sn.oid = s.relnamespace
         JOIN pg_class t ON t.oid = k.confrelid JOIN pg_namespace tn ON tn.oid = t.relnamespace
         WHERE k.contype = 'f' AND ",
        user_schema!("sn.nspname"),
        " ORDER BY 1, 3"
    ))
    .fetch_all(pool)
    .await
    .expect("catalog: foreign keys");
    let tenant = registered_tenant_tables();
    rows.into_iter()
        .filter(|(source, target, _, _)| tenant.contains(source) && tenant.contains(target))
        .map(|(source, _, name, paired)| (format!("{source}.{name}"), paired))
        .collect()
}
