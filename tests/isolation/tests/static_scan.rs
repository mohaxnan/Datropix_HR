//! I-SQL-6 (static half): no session-level tenant setting anywhere in production code or migrations.
//! I-SQL-10: production code builds SQL only from static text with bind parameters — `app_user` may
//! call set_config('app.tenant_id', …) itself, so one SQL injection = full cross-tenant access.
//! Each rule also has a synthetic sample that proves it bites.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use isolation_tests::registry::{FK_PROBES, TENANT_TABLES};
use isolation_tests::scan::{
    DYNAMIC_SQL, FORMAT_SQL, Finding, LEAKED_STRING, NON_LITERAL_QUERY, PERSISTENT_APP_SETTING,
    QUERY_BUILDER, SESSION_SET, SESSION_SET_CONFIG, backend_dir, files, is_test_file, relative,
    session_findings_rust, session_findings_sql, sql_text_findings,
};

/// Reviewed exceptions: (file under backend/, text that must be on the flagged line, reason). An
/// exception that no longer matches a finding fails the test too (the list cannot go stale).
const EXCEPTIONS: &[(&str, &str, &str)] = &[(
    "bins/bootstrap-migrate/src/lib.rs",
    "set_config('bootstrap_migrate.database'",
    "one-shot admin bootstrap process (T-0072), its own single admin connection, a non-tenant \
     setting read by the next statement of the same session; never a runtime pool",
)];

fn report(findings: &[Finding]) -> String {
    findings
        .iter()
        .map(|f| format!("backend/{}:{}: {}", f.path, f.line, f.rule))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn production_code_and_migrations_never_set_the_tenant_or_build_sql_at_run_time() {
    let backend = backend_dir();
    let mut rust = Vec::new();
    for root in ["crates", "bins"] {
        files(&backend.join(root), "rs", &mut rust);
    }
    let mut sql = Vec::new();
    files(&backend.join("migrations"), "sql", &mut sql);
    assert!(rust.len() >= 20, "only {} Rust files seen", rust.len());
    assert!(sql.len() >= 10, "only {} migrations seen", sql.len());

    let mut findings = Vec::new();
    let mut production_files = 0;
    let mut query_calls = 0;
    let mut used_exceptions = vec![false; EXCEPTIONS.len()];
    for file in &rust {
        let path = relative(&backend, file);
        if is_test_file(&path) {
            continue;
        }
        production_files += 1;
        let source = std::fs::read_to_string(file).unwrap();
        let lines: Vec<&str> = source.lines().collect();
        query_calls += source.matches("sqlx::query").count();
        let mut found = session_findings_rust(&path, &source);
        found.extend(sql_text_findings(&path, &source));
        found.retain(|finding| {
            let line = lines.get(finding.line - 1).copied().unwrap_or("");
            let exception = EXCEPTIONS
                .iter()
                .position(|(file, text, _)| *file == path && line.contains(text));
            if let Some(index) = exception {
                used_exceptions[index] = true;
            }
            exception.is_none()
        });
        findings.extend(found);
    }
    for (used, (file, text, _)) in used_exceptions.iter().zip(EXCEPTIONS) {
        assert!(
            used,
            "stale scan exception: {file} `{text}` matches nothing any more — remove it"
        );
    }
    for file in &sql {
        let path = relative(&backend, file);
        let source = std::fs::read_to_string(file).unwrap();
        findings.extend(session_findings_sql(&path, &source));
    }
    assert!(
        production_files >= 10 && query_calls >= 5,
        "the scan did not see the production code"
    );
    assert!(
        findings.is_empty(),
        "I-SQL-6 / I-SQL-10 findings:\n{}",
        report(&findings)
    );
}

fn rules(findings: Vec<Finding>) -> Vec<&'static str> {
    findings.into_iter().map(|f| f.rule).collect()
}

#[test]
fn session_level_settings_are_caught_in_rust() {
    let source = r#"
    sqlx::query("SELECT set_config('app.tenant_id', $1, false)").bind(t);
    sqlx::query("SELECT set_config('app.tenant_id', $1,
                 false)");
    sqlx::raw_sql("SET app.tenant_id = '1'");
    sqlx::raw_sql("SET SESSION search_path = public");
    // sqlx::query("SELECT set_config('x', $1, false)") — a comment is ignored
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)");
    sqlx::raw_sql("SET LOCAL ROLE app_definer");
    sqlx::raw_sql("RESET ALL");
"#;
    assert_eq!(
        rules(session_findings_rust("crates/hr/src/x.rs", source)),
        [
            SESSION_SET_CONFIG,
            SESSION_SET_CONFIG,
            SESSION_SET,
            SESSION_SET
        ]
    );
    // The #[cfg(test)] tail is test code.
    let tail = "fn ok() {}\n#[cfg(test)]\nmod t { const S: &str = \"SET app.tenant_id = 1\"; }\n";
    assert!(session_findings_rust("crates/hr/src/x.rs", tail).is_empty());
}

#[test]
fn session_level_settings_are_caught_in_migrations() {
    let source = "
SELECT set_config('app.tenant_id', 'x', false);
SET app.tenant_id = 'x';
SET SESSION app.tenant_id = 'x';
ALTER ROLE app_user SET app.tenant_id = 'x';
ALTER DATABASE datropix SET app.tenant_id = 'x';
-- SET app.tenant_id = 'x';  (comment)
SET LOCAL ROLE app_definer;
SELECT set_config('app.tenant_id', 'x', true);
";
    assert_eq!(
        rules(session_findings_sql("migrations/9999_bad.sql", source)),
        [
            SESSION_SET_CONFIG,
            SESSION_SET,
            SESSION_SET,
            PERSISTENT_APP_SETTING,
            PERSISTENT_APP_SETTING
        ]
    );
}

#[test]
fn sql_built_from_strings_is_caught() {
    let source = r##"
use sqlx::AssertSqlSafe as Safe;
pub async fn find(pool: &PgPool, email: &str, table: &str) {
    let sql = format!("SELECT id FROM users WHERE email = '{email}'");
    sqlx::query(&sql).execute(pool).await;
    sqlx::query_as::<_, (Uuid,)>(sql.as_str()).fetch_all(pool).await;
    sqlx::query_scalar(
        query_text(table),
    );
    let leaked: &'static str = Box::leak(sql.into_boxed_str());
    let mut builder = QueryBuilder::new("SELECT ");
    sqlx::raw_sql(AssertSqlSafe(sql));
}
"##;
    assert_eq!(
        rules(sql_text_findings("crates/platform/src/users.rs", source)),
        [
            DYNAMIC_SQL,
            DYNAMIC_SQL,
            QUERY_BUILDER,
            LEAKED_STRING,
            FORMAT_SQL,
            NON_LITERAL_QUERY,
            NON_LITERAL_QUERY,
            NON_LITERAL_QUERY,
            NON_LITERAL_QUERY,
        ]
    );
}

#[test]
fn static_query_text_is_accepted() {
    let source = r##"
const FIND_USER: &str = "SELECT id FROM users WHERE email = $1";
pub async fn ok(pool: &PgPool) {
    sqlx::query("SELECT 1").execute(pool).await;
    sqlx::query_as::<_, (i64,)>(
        r#"SELECT count(*) FROM roles WHERE code = $1"#,
    );
    sqlx::query_scalar(FIND_USER);
    sqlx::query(queries::LIST_ROLES);
    sqlx::query(concat!("SELECT ", "1"));
    sqlx::raw_sql(include_str!("../bootstrap/roles.sql"));
    let message = format!("{name}: selected {n} rows");
    use sqlx::query;
}
"##;
    let findings = sql_text_findings("crates/platform/src/ok.rs", source);
    assert!(findings.is_empty(), "{}", report(&findings));
}

/// T-0292: a fixture value that must be unique is counted (`tag_number!`) or has a wide range, never drawn from a small
/// one: such draws meet now and then, and the seed of an unrelated pull request then fails with 23505.
fn small_draw(sql: &str) -> bool {
    sql.replace("md5(random()::text)", "").contains("random()") || sql.contains("::bit(")
}

#[test]
fn no_fixture_value_is_drawn_from_a_small_range() {
    assert!(small_draw("SELECT 2000 + floor(random() * 7999)::int"));
    assert!(small_draw(
        "SELECT ('x' || left(md5(tag), 6))::bit(24)::int % 3000"
    ));
    assert!(!small_draw(
        "SELECT 'probe_' || left(md5(random()::text), 10)"
    ));
    for table in TENANT_TABLES {
        assert!(!small_draw(table.insert), "{}", table.name);
    }
    for fk in FK_PROBES {
        assert!(!small_draw(fk.statement), "{}", fk.constraint);
    }
}
