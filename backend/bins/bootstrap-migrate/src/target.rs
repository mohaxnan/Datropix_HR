//! The one server both logins use, parsed from `DATABASE_MIGRATOR_URL` (issue 2026-12-09_0300 §2).
//!
//! Strict on purpose: the only query parameter accepted is `sslmode=verify-full` (anything else, including
//! another `sslmode`, `sslrootcert`, `hostaddr`, `options`, fails instead of being honoured or ignored).

use url::Url;

use crate::Failure;
use crate::env::DATABASE_MIGRATOR_URL;

/// Server + migrator login. `Debug` is not derived: it holds a password.
pub struct Target {
    pub host: String,
    pub port: u16,
    pub database: String,
    pub migrator_password: String,
}

const fn bad(reason: &'static str) -> Failure {
    Failure::Config(DATABASE_MIGRATOR_URL, reason)
}

fn decode(part: &str) -> Result<String, Failure> {
    percent_decode(part).ok_or(bad("has an invalid percent-encoding"))
}

/// `%XX` decoding to UTF-8 (the `url` crate leaves user/password/path encoded).
fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = input.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// A DNS name or IPv4 literal: `verify-full` checks the certificate against it, and it can never be a
/// unix-socket path or a host list.
fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        && !host.starts_with(['.', '-'])
}

/// Databases the bootstrap must never touch (T-0076): the maintenance db, the two templates (a role or
/// schema created in `template1` is copied into every later database) and the RDS admin db.
/// Case-insensitive on purpose: a quoted `"Postgres"` is a different database, but no real target looks
/// like that, so a near-miss is treated as a mis-set URL.
const SYSTEM_DATABASES: [&str; 4] = ["postgres", "template0", "template1", "rdsadmin"];

fn is_system_database(name: &str) -> bool {
    SYSTEM_DATABASES
        .iter()
        .any(|system| name.eq_ignore_ascii_case(system))
}

pub fn parse(raw: &str) -> Result<Target, Failure> {
    let url = Url::parse(raw.trim()).map_err(|_| bad("is not a valid URL"))?;
    if !matches!(url.scheme(), "postgres" | "postgresql") {
        return Err(bad("must be a postgres:// URL"));
    }
    if url.fragment().is_some() {
        return Err(bad("must not have a #fragment"));
    }
    let host = url.host_str().unwrap_or_default().to_owned();
    if !valid_host(&host) {
        return Err(bad("must name one TCP host (DNS name)"));
    }
    let port = url.port().unwrap_or(5432);

    let database = decode(url.path().trim_start_matches('/'))?;
    if database.is_empty() || database.contains('/') {
        return Err(bad("must name the database"));
    }
    if is_system_database(&database) {
        return Err(bad("must not name a system database"));
    }
    if decode(url.username())? != db::roles::MIGRATOR {
        return Err(bad("must log in as app_migrator"));
    }
    let migrator_password = decode(url.password().unwrap_or_default())?;
    if migrator_password.is_empty() {
        return Err(bad("must carry the app_migrator password"));
    }
    for (key, value) in url.query_pairs() {
        match (key.as_ref(), value.as_ref()) {
            ("sslmode", "verify-full") => {}
            ("sslmode", _) => return Err(bad("sslmode must be verify-full (no downgrade)")),
            _ => return Err(bad("has a parameter other than sslmode")),
        }
    }
    Ok(Target {
        host,
        port,
        database,
        migrator_password,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = "postgres://app_migrator:Secret0Value1@db-1.abc.me-central-1.rds.amazonaws.com:5432/datropix?sslmode=verify-full";

    fn err(url: &str) -> String {
        match parse(url) {
            Ok(_) => panic!("accepted {url}"),
            Err(failure) => failure.to_string(),
        }
    }

    #[test]
    fn parses_the_terraform_url_shape() {
        let t = parse(OK).map_err(|f| f.to_string()).unwrap();
        assert_eq!(t.host, "db-1.abc.me-central-1.rds.amazonaws.com");
        assert_eq!(t.port, 5432);
        assert_eq!(t.database, "datropix");
        assert_eq!(t.migrator_password, "Secret0Value1");
        // sslmode may be omitted: verify-full is the only mode the binary has.
        let t = parse("postgresql://app_migrator:p%40ss@h:6000/d%20b")
            .map_err(|f| f.to_string())
            .unwrap();
        assert_eq!(
            (t.port, t.database.as_str(), t.migrator_password.as_str()),
            (6000, "d b", "p@ss")
        );
    }

    #[test]
    fn refuses_downgrades_and_extra_parameters() {
        for mode in ["disable", "allow", "prefer", "require", "verify-ca", ""] {
            let e = err(&OK.replace("verify-full", mode));
            assert!(e.contains("verify-full"), "{mode}: {e}");
        }
        for extra in [
            "sslrootcert=/tmp/x",
            "hostaddr=10.0.0.1",
            "options=-c%20x%3Dy",
            "application_name=x",
        ] {
            err(&format!("{OK}&{extra}"));
        }
        err(&format!("{OK}&sslmode=disable"));
    }

    #[test]
    fn refuses_other_shapes() {
        err("mysql://app_migrator:p@h/d");
        err("postgres://app_user:p@h/d");
        err("postgres://app_migrator@h/d");
        err("postgres://app_migrator:p@h/");
        err("postgres://app_migrator:p@%2Fvar%2Frun%2Fpostgresql/d");
        err("postgres://app_migrator:p@h1,h2/d");
        err("postgres://app_migrator:p@h/d#x");
        err("not a url");
    }

    #[test]
    fn refuses_system_databases() {
        for name in [
            "postgres",
            "template0",
            "template1",
            "rdsadmin",
            "POSTGRES",
            "Template0",
            "TEMPLATE1",
            "RdsAdmin",
            // Percent-encoded spelling decodes to the same name.
            "%70ostgres",
        ] {
            let e = err(&OK.replace("/datropix?", &format!("/{name}?")));
            assert_eq!(
                e, "DATABASE_MIGRATOR_URL must not name a system database",
                "{name}"
            );
        }
    }

    #[test]
    fn allows_names_that_only_resemble_system_databases() {
        for name in ["datropix", "postgres_app", "template2", "my-rdsadmin"] {
            let t = parse(&OK.replace("/datropix?", &format!("/{name}?")))
                .map_err(|f| f.to_string())
                .unwrap();
            assert_eq!(t.database, name);
        }
    }

    #[test]
    fn errors_never_echo_the_url() {
        let e = err(&OK.replace("verify-full", "disable"));
        assert!(
            !e.contains("Secret0Value1") && !e.contains("amazonaws"),
            "{e}"
        );
    }
}
