//! Static source checks over the backend (I-SQL-6 static half, I-SQL-10). Line/text based on
//! purpose: simple, and every rule has a synthetic "it bites" test in tests/static_scan.rs.
//!
//! Production code = every `.rs` file under `backend/crates/` and `backend/bins/` except `tests/`,
//! `benches/`, `examples/`, the test-only harness `crates/db/src/testing.rs`, and the
//! `#[cfg(test)]` tail of a file.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub path: String,
    pub line: usize,
    pub rule: &'static str,
}

pub const SESSION_SET_CONFIG: &str =
    "set_config(..., false) is session-level (survives the transaction)";
pub const SESSION_SET: &str =
    "SQL text runs a session-level SET (use SET LOCAL / set_config(..., true))";
pub const PERSISTENT_APP_SETTING: &str =
    "a role/database default for app.* survives RESET ALL and new connections";
pub const DYNAMIC_SQL: &str = "AssertSqlSafe in production code (SQL text built at run time)";
pub const LEAKED_STRING: &str =
    "a String leaked into &'static str (passes the sqlx compile gate with built text)";
pub const QUERY_BUILDER: &str = "QueryBuilder in production code";
pub const FORMAT_SQL: &str = "format! builds SQL text";
pub const NON_LITERAL_QUERY: &str =
    "sqlx query text is not a string literal, concat!/include_str! or an UPPER_CASE constant";

const TEST_ONLY_SOURCES: [&str; 1] = ["crates/db/src/testing.rs"];
const SQL_STARTS: [&str; 13] = [
    "select", "insert", "update", "delete", "with", "create", "alter", "drop", "grant", "revoke",
    "set", "truncate", "copy",
];
const QUERY_FNS: [&str; 7] = [
    "query",
    "query_as",
    "query_scalar",
    "query_with",
    "query_as_with",
    "query_scalar_with",
    "raw_sql",
];

/// True for files (relative to `backend/`, `/`-separated) that are test code as a whole.
pub fn is_test_file(path: &str) -> bool {
    let path = format!("/{path}");
    path.contains("/tests/")
        || path.contains("/benches/")
        || path.contains("/examples/")
        || TEST_ONLY_SOURCES.iter().any(|t| path.ends_with(t))
}

/// The production part of `source`: everything before the first `#[cfg(test)]` line.
pub fn production_part(source: &str) -> String {
    let mut out = Vec::new();
    for line in source.lines() {
        if line.trim_start().starts_with("#[cfg(test)]") {
            break;
        }
        out.push(line);
    }
    out.join("\n")
}

fn is_comment(line: &str) -> bool {
    let code = line.trim_start();
    code.starts_with("//") || code.starts_with("--")
}

/// The text inside the parentheses that open at `open` (index of `(`), nested parens respected.
fn call_args(text: &str, open: usize) -> &str {
    let mut depth = 0usize;
    for (offset, ch) in text[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return &text[open + 1..open + offset];
                }
            }
            _ => {}
        }
    }
    &text[open + 1..]
}

fn line_of(text: &str, index: usize) -> usize {
    text[..index].matches('\n').count() + 1
}

/// I-SQL-6 static half, Rust production code: no session-level `set_config(…, false)` and no SQL
/// text that starts with a plain (non-LOCAL) `SET`.
pub fn session_findings_rust(path: &str, source: &str) -> Vec<Finding> {
    let code = production_part(source);
    let mut findings = Vec::new();
    let lower = code.to_lowercase();
    for (at, _) in lower.match_indices("set_config(") {
        if is_comment(lower[..at].rsplit('\n').next().unwrap_or("")) {
            continue;
        }
        let args = call_args(&lower, at + "set_config".len());
        if args
            .rsplit(',')
            .next()
            .is_some_and(|last| last.trim() == "false")
        {
            findings.push(Finding {
                path: path.to_owned(),
                line: line_of(&code, at),
                rule: SESSION_SET_CONFIG,
            });
        }
    }
    for (index, line) in code.lines().enumerate() {
        if is_comment(line) {
            continue;
        }
        let lower = line.to_lowercase();
        for (at, _) in lower.match_indices("\"set ") {
            let rest = lower[at + 5..].trim_start();
            let local = ["local ", "constraints ", "transaction "]
                .iter()
                .any(|word| rest.starts_with(word));
            if !local {
                findings.push(Finding {
                    path: path.to_owned(),
                    line: index + 1,
                    rule: SESSION_SET,
                });
            }
        }
    }
    findings
}

/// I-SQL-6 static half, migrations: no session-level `app.*` setting and no persistent default
/// (`ALTER ROLE / DATABASE … SET app.…`).
pub fn session_findings_sql(path: &str, source: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (index, line) in source.lines().enumerate() {
        if is_comment(line) {
            continue;
        }
        let lower = line.to_lowercase();
        let mut report = |rule| {
            findings.push(Finding {
                path: path.to_owned(),
                line: index + 1,
                rule,
            });
        };
        if let Some(at) = lower.find("set_config(") {
            let args = call_args(&lower, at + "set_config".len());
            if args
                .rsplit(',')
                .next()
                .is_some_and(|last| last.trim() == "false")
            {
                report(SESSION_SET_CONFIG);
            }
        }
        let words: Vec<&str> = lower.split_whitespace().collect();
        for window in words.windows(3) {
            if window[0] == "set" && window[1] == "session" && window[2].starts_with("app.") {
                report(SESSION_SET);
            }
        }
        if words.first() == Some(&"set") && words.get(1).is_some_and(|w| w.starts_with("app.")) {
            report(SESSION_SET);
        }
        if (lower.contains("alter role")
            || lower.contains("alter database")
            || lower.contains("alter user"))
            && lower.contains(" set app.")
        {
            report(PERSISTENT_APP_SETTING);
        }
    }
    findings
}

fn looks_like_sql(literal: &str) -> bool {
    let text = literal.trim_start().to_lowercase();
    SQL_STARTS.iter().any(|start| {
        text.strip_prefix(start)
            .is_some_and(|after| after.is_empty() || after.starts_with([' ', '\n', ';', '\\', '(']))
    })
}

/// The string literal right after `at` (skipping whitespace), if the text continues with one.
fn literal_after(text: &str) -> Option<&str> {
    let rest = text.trim_start();
    let (body, hashes) = if let Some(raw) = rest.strip_prefix('r') {
        let hashes = raw.len() - raw.trim_start_matches('#').len();
        (raw.trim_start_matches('#').strip_prefix('"')?, hashes)
    } else {
        (rest.strip_prefix('"')?, 0)
    };
    let closing = format!("\"{}", "#".repeat(hashes));
    Some(body.find(&closing).map_or(body, |end| &body[..end]))
}

/// True when a query-text argument is a literal, `concat!`, `include_str!` or a constant path
/// (last segment UPPER_SNAKE_CASE).
fn static_text_argument(argument: &str) -> bool {
    let argument = argument.trim_start();
    if argument.starts_with('"')
        || argument.starts_with("r\"")
        || argument.starts_with("r#")
        || argument.starts_with("concat!")
        || argument.starts_with("include_str!")
    {
        return true;
    }
    let path: String = argument
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == ':')
        .collect();
    let last = path.rsplit("::").next().unwrap_or("");
    !last.is_empty()
        && last
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && last.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

/// I-SQL-10: production Rust code builds SQL only from static text with bind parameters.
pub fn sql_text_findings(path: &str, source: &str) -> Vec<Finding> {
    let code = production_part(source);
    let mut findings = Vec::new();
    let mut report = |index: usize, rule| {
        findings.push(Finding {
            path: path.to_owned(),
            line: line_of(&code, index),
            rule,
        });
    };
    let line_start = |index: usize| code[..index].rfind('\n').map_or(0, |n| n + 1);
    let in_comment = |index: usize| is_comment(&code[line_start(index)..index]);

    for (at, _) in code.match_indices("AssertSqlSafe") {
        if !in_comment(at) {
            report(at, DYNAMIC_SQL);
        }
    }
    for (at, _) in code.match_indices("QueryBuilder") {
        if !in_comment(at) {
            report(at, QUERY_BUILDER);
        }
    }
    for leak in ["Box::leak(", "String::leak(", ".leak()"] {
        for (at, _) in code.match_indices(leak) {
            if !in_comment(at) {
                report(at, LEAKED_STRING);
            }
        }
    }
    for mac in ["format!(", "format_args!("] {
        for (at, _) in code.match_indices(mac) {
            if !in_comment(at) && literal_after(&code[at + mac.len()..]).is_some_and(looks_like_sql)
            {
                report(at, FORMAT_SQL);
            }
        }
    }
    for function in QUERY_FNS {
        let needle = format!("sqlx::{function}");
        for (at, _) in code.match_indices(&needle) {
            if in_comment(at) {
                continue;
            }
            let mut rest = &code[at + needle.len()..];
            // The next character must end the identifier (`query` is not `query_as`).
            if rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
                continue;
            }
            if let Some(turbofish) = rest.strip_prefix("::<") {
                let mut depth = 1usize;
                let mut end = turbofish.len();
                for (offset, ch) in turbofish.char_indices() {
                    match ch {
                        '<' => depth += 1,
                        '>' => {
                            depth -= 1;
                            if depth == 0 {
                                end = offset + 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                rest = &turbofish[end..];
            }
            let Some(argument) = rest.trim_start().strip_prefix('(') else {
                continue; // a path or import, not a call
            };
            if !static_text_argument(argument) {
                report(at, NON_LITERAL_QUERY);
            }
        }
    }
    findings
}

/// The `backend/` folder of this checkout.
pub fn backend_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../backend")
        .canonicalize()
        .expect("backend/ exists next to tests/")
}

/// Every file under `dir` with extension `ext` (skips `target/`).
pub fn files(dir: &Path, ext: &str, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.expect("readable directory entry").path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "target") {
                continue;
            }
            files(&path, ext, found);
        } else if path.extension().is_some_and(|e| e == ext) {
            found.push(path);
        }
    }
}

/// `path` relative to `backend/`, `/`-separated.
pub fn relative(backend: &Path, path: &Path) -> String {
    path.strip_prefix(backend)
        .expect("under backend/")
        .to_string_lossy()
        .replace('\\', "/")
}
