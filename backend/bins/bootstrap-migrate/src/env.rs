//! The process environment: an allow-list, and the inputs read from it.
//!
//! sqlx (like libpq) fills connect options from `PG*` variables (`PGHOSTADDR`, `PGOPTIONS`, `PGSSLCERT`, ...)
//! and some of those cannot be unset through its API. So the binary never runs with a variable outside
//! [`ALLOWED`]: `main` re-executes itself with only these (see [`needs_clean_env`]). Nothing here reads
//! `PG*`, `*SSL*`, `RUST_LOG` or `LOG_LEVEL`, and the tests assert none of them is allowed.

use std::ffi::OsString;

use crate::Failure;

pub const DB_MASTER_USER: &str = "DB_MASTER_USER";
pub const DB_MASTER_PASSWORD: &str = "DB_MASTER_PASSWORD";
pub const APP_USER_PASSWORD: &str = "APP_USER_PASSWORD";
pub const APP_WORKER_PASSWORD: &str = "APP_WORKER_PASSWORD";
pub const APP_MIGRATOR_PASSWORD: &str = "APP_MIGRATOR_PASSWORD";
pub const DATABASE_MIGRATOR_URL: &str = "DATABASE_MIGRATOR_URL";

/// The only variables the binary runs with (the ECS task sets exactly these, issue 2026-12-09_0300).
/// `APP_ENV` is allowed (the task sets it) but not used.
pub const ALLOWED: [&str; 7] = [
    "APP_ENV",
    DB_MASTER_USER,
    DB_MASTER_PASSWORD,
    APP_USER_PASSWORD,
    APP_WORKER_PASSWORD,
    APP_MIGRATOR_PASSWORD,
    DATABASE_MIGRATOR_URL,
];

/// Generated secrets are 40 alphanumerics (infra bootstrap.tf); anything this short is a mistake.
pub const MIN_PASSWORD_LEN: usize = 16;
pub const MAX_PASSWORD_LEN: usize = 1024;

fn is_allowed(name: &OsString) -> bool {
    name.to_str().is_some_and(|n| ALLOWED.contains(&n))
}

/// True if any variable outside [`ALLOWED`] is set (then `main` re-executes with [`clean_env`]).
pub fn needs_clean_env(vars: impl IntoIterator<Item = (OsString, OsString)>) -> bool {
    vars.into_iter().any(|(name, _)| !is_allowed(&name))
}

/// The allowed subset of `vars`.
pub fn clean_env(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) -> Vec<(OsString, OsString)> {
    vars.into_iter()
        .filter(|(name, _)| is_allowed(name))
        .collect()
}

/// Everything the steps need. `Debug` is not derived: it holds passwords.
pub struct Inputs {
    pub master_user: String,
    pub master_password: String,
    pub app_user_password: String,
    pub app_worker_password: String,
    pub app_migrator_password: String,
    pub migrator_url: String,
}

/// Reads the inputs through `get` (the process environment in `main`, a map in tests).
/// Errors name the variable, never its value.
pub fn read_inputs(get: impl Fn(&str) -> Option<String>) -> Result<Inputs, Failure> {
    let required = |name: &'static str| {
        get(name)
            .filter(|v| !v.is_empty())
            .ok_or(Failure::Config(name, "is required"))
    };
    let password = |name: &'static str| {
        let value = required(name)?;
        let len = value.chars().count();
        if len < MIN_PASSWORD_LEN {
            return Err(Failure::Config(name, "is shorter than 16 characters"));
        }
        if len > MAX_PASSWORD_LEN || value.contains('\0') {
            return Err(Failure::Config(name, "is not a usable password"));
        }
        Ok(value)
    };

    let master_user = required(DB_MASTER_USER)?;
    if [
        db::roles::MIGRATOR,
        db::roles::USER,
        db::roles::WORKER,
        db::roles::DEFINER,
    ]
    .contains(&master_user.as_str())
    {
        return Err(Failure::Config(
            DB_MASTER_USER,
            "must be the server admin, not an app role",
        ));
    }
    Ok(Inputs {
        master_user,
        master_password: required(DB_MASTER_PASSWORD)?,
        app_user_password: password(APP_USER_PASSWORD)?,
        app_worker_password: password(APP_WORKER_PASSWORD)?,
        app_migrator_password: password(APP_MIGRATOR_PASSWORD)?,
        migrator_url: required(DATABASE_MIGRATOR_URL)?,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn os(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs
            .iter()
            .map(|(k, v)| (OsString::from(k), OsString::from(v)))
            .collect()
    }

    #[test]
    fn allow_list_has_no_libpq_ssl_or_log_variable() {
        for name in ALLOWED {
            assert!(!name.starts_with("PG"), "{name}");
            assert!(!name.contains("SSL"), "{name}");
            assert!(
                !["RUST_LOG", "LOG_LEVEL", "DATABASE_URL"].contains(&name),
                "{name}"
            );
        }
    }

    #[test]
    fn any_foreign_variable_forces_a_clean_re_exec() {
        assert!(!needs_clean_env(os(&[
            ("APP_ENV", "staging"),
            (DB_MASTER_USER, "x")
        ])));
        for foreign in [
            "PGHOST",
            "PGHOSTADDR",
            "PGOPTIONS",
            "PGSSLMODE",
            "SSL_CERT_FILE",
            "RUST_LOG",
            "LOG_LEVEL",
            "PATH",
        ] {
            let vars = os(&[("APP_ENV", "staging"), (foreign, "x")]);
            assert!(needs_clean_env(vars.clone()), "{foreign}");
            let cleaned = clean_env(vars);
            assert_eq!(cleaned, os(&[("APP_ENV", "staging")]));
            assert!(
                !needs_clean_env(cleaned),
                "a cleaned env never re-executes again"
            );
        }
    }

    fn full() -> HashMap<String, String> {
        [
            (DB_MASTER_USER, "dxmaster"),
            (DB_MASTER_PASSWORD, "master-secret-value"),
            (APP_USER_PASSWORD, "user-secret-value-0001"),
            (APP_WORKER_PASSWORD, "worker-secret-value-01"),
            (APP_MIGRATOR_PASSWORD, "migrator-secret-value1"),
            (DATABASE_MIGRATOR_URL, "postgres://app_migrator:x@h/d"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
    }

    fn read(map: &HashMap<String, String>) -> Result<Inputs, Failure> {
        read_inputs(|name| map.get(name).cloned())
    }

    #[test]
    fn reads_all_inputs() {
        let inputs = read(&full()).map_err(|f| f.to_string()).unwrap();
        assert_eq!(inputs.master_user, "dxmaster");
        assert_eq!(inputs.app_worker_password, "worker-secret-value-01");
    }

    #[test]
    fn errors_name_the_variable_never_the_value() {
        for name in ALLOWED.iter().skip(1) {
            let mut map = full();
            map.remove(*name);
            let error = read(&map).err().unwrap().to_string();
            assert!(error.contains(name), "{error}");
        }
        let mut map = full();
        map.insert(APP_USER_PASSWORD.into(), "short-secret".into());
        let error = read(&map).err().unwrap().to_string();
        assert!(
            error.contains(APP_USER_PASSWORD) && !error.contains("short-secret"),
            "{error}"
        );

        let mut map = full();
        map.insert(DB_MASTER_USER.into(), "app_migrator".into());
        assert!(
            read(&map)
                .err()
                .unwrap()
                .to_string()
                .contains(DB_MASTER_USER)
        );
    }
}
