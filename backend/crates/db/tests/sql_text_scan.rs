//! SQL text never carries values (QUALITY §D · security S7) and only the db crate sets the tenant
//! (security S6). Scans every Rust source under `backend/crates/` and `backend/bins/`.
//!
//! Why: every API connection is the same role `app_user`, and PostgreSQL shows a backend's query
//! TEXT to other backends of the same role (`pg_stat_activity`). With bind parameters the text holds
//! `$1`, never a value; SQL built with `format!` would expose other tenants' values in flight.
//!
//! The hard gate is the compiler: sqlx 0.9 accepts only `&'static str` or an explicit
//! `AssertSqlSafe(..)` as query text. This scan polices that escape hatch:
//! - production code: no `AssertSqlSafe`, and no `format!` whose text starts like an SQL statement;
//! - test code (`tests/`, `#[cfg(test)]` tails, `src/testing.rs`): allowed only with an `Audited:`
//!   comment on the line or the [`AUDIT_WINDOW`] lines above, saying why no input reaches the text;
//! - production code outside `crates/db/src/transaction.rs` never sets `app.tenant_id`.
//!
//! Known limits (heuristic, line based): SQL built by `+` / `push_str` / `write!` is not detected;
//! a reviewer still reads every query. Comment lines are ignored.
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

use std::path::{Path, PathBuf};

/// How many lines above a flagged line an `Audited:` comment may sit.
const AUDIT_WINDOW: usize = 6;

/// The only production file that may set `app.tenant_id` (relative to `backend/`).
const TENANT_SETTER: &str = "crates/db/src/transaction.rs";

/// Files under `src/` that are compiled for tests only (feature `test-util`).
const TEST_ONLY_SOURCES: [&str; 1] = ["crates/db/src/testing.rs"];

/// This file: its samples below are strings that are never compiled or run.
const SCANNER_ITSELF: &str = "crates/db/tests/sql_text_scan.rs";

/// Statement starts that mark a string as SQL text (compared lowercase).
const SQL_STARTS: [&str; 22] = [
    "select",
    "insert",
    "update",
    "delete",
    "with",
    "create",
    "alter",
    "drop",
    "grant",
    "revoke",
    "set",
    "reset",
    "truncate",
    "copy",
    "call",
    "do",
    "begin",
    "commit",
    "rollback",
    "savepoint",
    "lock",
    "explain",
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct Finding {
    path: String,
    line: usize,
    rule: &'static str,
}

const DYNAMIC_SQL_IN_PRODUCTION: &str =
    "production code builds SQL text dynamically (AssertSqlSafe)";
const FORMAT_SQL_IN_PRODUCTION: &str = "production code builds SQL text with format!";
const UNAUDITED_DYNAMIC_SQL: &str = "test code builds SQL text without an `Audited:` comment";
const TENANT_SET_OUTSIDE_DB: &str =
    "app.tenant_id is set outside crates/db/src/transaction.rs (only TenantTx/SystemTx may)";

fn is_test_path(path: &str) -> bool {
    let path = format!("/{path}");
    path.contains("/tests/")
        || path.contains("/benches/")
        || path.contains("/examples/")
        || TEST_ONLY_SOURCES
            .iter()
            .any(|test_only| path.ends_with(test_only))
}

/// The string literal right after `format!(` at `rest` (handles `"…"` and `r#"…"#`), if any.
fn first_literal(rest: &str) -> Option<&str> {
    let rest = rest.trim_start();
    let (body, hashes) = if let Some(raw) = rest.strip_prefix('r') {
        let hashes = raw.len() - raw.trim_start_matches('#').len();
        (raw.trim_start_matches('#').strip_prefix('"')?, hashes)
    } else {
        (rest.strip_prefix('"')?, 0)
    };
    let closing = format!("\"{}", "#".repeat(hashes));
    Some(body.find(&closing).map_or(body, |end| &body[..end]))
}

fn looks_like_sql(literal: &str) -> bool {
    let text = literal.trim_start().to_lowercase();
    SQL_STARTS.iter().any(|start| {
        text.strip_prefix(start)
            .is_some_and(|after| after.is_empty() || after.starts_with([' ', '\n', ';', '\\']))
    })
}

fn sets_tenant(code: &str) -> bool {
    let code = code.to_lowercase();
    code.contains("app.tenant_id")
        && (code.contains("set_config(")
            || code.contains("set app.tenant_id")
            || code.contains("set local app.tenant_id")
            || code.contains("set session app.tenant_id"))
}

/// Scans one file. `path` is relative to `backend/`, with `/` separators.
fn scan(path: &str, source: &str) -> Vec<Finding> {
    let lines: Vec<&str> = source.lines().collect();
    let test_from = if is_test_path(path) {
        0
    } else {
        lines
            .iter()
            .position(|line| line.trim_start().starts_with("#[cfg(test)]"))
            .unwrap_or(lines.len())
    };
    let audited = |index: usize| {
        lines[index.saturating_sub(AUDIT_WINDOW)..=index]
            .iter()
            .any(|line| line.contains("Audited:"))
    };
    let mut findings = Vec::new();
    let mut report = |line: usize, rule| {
        findings.push(Finding {
            path: path.to_owned(),
            line: line + 1,
            rule,
        });
    };

    for (index, line) in lines.iter().enumerate() {
        let code = line.trim_start();
        if code.starts_with("//") || code.starts_with("use ") {
            continue;
        }
        let test = index >= test_from;
        // `format!(` whose text may start on one of the next lines.
        let window = lines[index..lines.len().min(index + 3)].join("\n");
        let format_sql = window.match_indices("format!(").any(|(at, _)| {
            at < line.len()
                && first_literal(&window[at + "format!(".len()..]).is_some_and(looks_like_sql)
        });
        let assert_safe = code.contains("AssertSqlSafe(");

        if test {
            if (format_sql || assert_safe) && !audited(index) {
                report(index, UNAUDITED_DYNAMIC_SQL);
            }
        } else {
            if assert_safe {
                report(index, DYNAMIC_SQL_IN_PRODUCTION);
            }
            if format_sql {
                report(index, FORMAT_SQL_IN_PRODUCTION);
            }
            if sets_tenant(code) && !path.ends_with(TENANT_SETTER) {
                report(index, TENANT_SET_OUTSIDE_DB);
            }
        }
    }
    findings
}

fn backend_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("backend/ exists")
}

fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.expect("readable directory entry").path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "target") {
                continue;
            }
            rust_files(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn no_backend_source_builds_sql_text_from_values_or_sets_the_tenant_outside_the_db_crate() {
    let backend = backend_dir();
    let mut files = Vec::new();
    for root in ["crates", "bins"] {
        rust_files(&backend.join(root), &mut files);
    }
    // Sanity: the scan really sees the workspace, including this crate's tests and src.
    assert!(files.len() >= 20, "only {} Rust files found", files.len());

    let mut findings = Vec::new();
    let mut audited_sites = 0;
    for file in &files {
        let relative = file
            .strip_prefix(&backend)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if relative == SCANNER_ITSELF {
            continue;
        }
        let source = std::fs::read_to_string(file).expect("readable source");
        audited_sites += source.matches("Audited:").count();
        findings.extend(scan(&relative, &source));
    }
    assert!(
        audited_sites > 0,
        "the audited test sites were not seen: wrong root?"
    );
    assert!(
        findings.is_empty(),
        "SQL text must take values only as bind parameters (QUALITY §D):\n{}",
        findings
            .iter()
            .map(|f| format!("{}:{}: {}", f.path, f.line, f.rule))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

// ---------------------------------------------------------------------------------------------
// The scanner bites: synthetic sources (never compiled) for each rule.

fn rules(path: &str, source: &str) -> Vec<&'static str> {
    scan(path, source).into_iter().map(|f| f.rule).collect()
}

#[test]
fn production_code_may_not_build_sql_with_format_or_assert_sql_safe() {
    let source = r##"
pub async fn find(pool: &PgPool, email: &str) {
    let sql = format!("SELECT id FROM users WHERE email = '{email}'");
    sqlx::query(sqlx::AssertSqlSafe(sql)).execute(pool).await;
    let other = format!(
        r#"delete from jobs where id = {id}"#
    );
}
"##;
    assert_eq!(
        rules("crates/platform/src/users.rs", source),
        [
            FORMAT_SQL_IN_PRODUCTION,
            DYNAMIC_SQL_IN_PRODUCTION,
            FORMAT_SQL_IN_PRODUCTION
        ]
    );
}

#[test]
fn an_audited_comment_does_not_excuse_production_code() {
    let source = r#"
    // Audited: trust me.
    sqlx::query(AssertSqlSafe(format!("UPDATE t SET x = {x}")));
"#;
    assert_eq!(
        rules("bins/api/src/handlers.rs", source),
        [DYNAMIC_SQL_IN_PRODUCTION, FORMAT_SQL_IN_PRODUCTION]
    );
}

#[test]
fn test_code_needs_an_audited_comment() {
    let unaudited = r#"
    let sql = format!("SELECT count(*) FROM {table}");
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql));
"#;
    assert_eq!(
        rules("crates/db/tests/x.rs", unaudited),
        [UNAUDITED_DYNAMIC_SQL, UNAUDITED_DYNAMIC_SQL]
    );
    let audited = r#"
    // Audited: `table` comes from a constant list.
    let sql = format!("SELECT count(*) FROM {table}");
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql));
"#;
    assert!(rules("crates/db/tests/x.rs", audited).is_empty());
    // A #[cfg(test)] tail of a src file and the test-only harness count as test code.
    let tail = "fn real() {}\n#[cfg(test)]\nmod tests {\n    // Audited: constant.\n    let s = format!(\"SELECT {x}\");\n}\n";
    assert!(rules("crates/kernel/src/lib.rs", tail).is_empty());
    assert_eq!(
        rules(
            "crates/db/src/testing.rs",
            "let s = format!(\"DROP DATABASE {name}\");"
        ),
        [UNAUDITED_DYNAMIC_SQL]
    );
}

#[test]
fn only_the_db_transactions_set_the_tenant() {
    let source = r#"
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)").bind(t);
    sqlx::query("SET LOCAL app.tenant_id = DEFAULT");
"#;
    assert_eq!(
        rules("crates/hr/src/employees.rs", source),
        [TENANT_SET_OUTSIDE_DB, TENANT_SET_OUTSIDE_DB]
    );
    assert!(rules(TENANT_SETTER, source).is_empty());
    // Reading the setting is fine; tests may poison it on purpose.
    assert!(
        rules(
            "crates/hr/src/x.rs",
            "current_setting('app.tenant_id', true)"
        )
        .is_empty()
    );
    assert!(rules("crates/db/tests/t.rs", source).is_empty());
}

#[test]
fn ordinary_format_calls_are_not_sql() {
    let source = r##"
    let message = format!("{name}: ROW LEVEL SECURITY not ENABLED");
    let url = format!("postgres://{role}@{host}/{db}");
    let selection = format!("selected {count} rows");
    let json = format!(r#"{{"n":"{id}"}}"#);
"##;
    assert!(rules("crates/db/src/lib.rs", source).is_empty());
}
