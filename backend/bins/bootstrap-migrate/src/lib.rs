//! `bootstrap-migrate` (T-0072): the one-shot deploy step the ECS task `<name>-bootstrap-migrate` runs.
//! Contract: issue 2026-12-09_0300 §1–7; infra side: infra/modules/platform/bootstrap.tf.
//!
//! Steps, each printed as `<step>: ok` or `<step>: failed (<reason>)`, stop at the first failure:
//! 1. `config`    — read the allow-listed variables, parse `DATABASE_MIGRATOR_URL` (host/port/database).
//! 2. `tls`       — load the CA bundle from the fixed path [`CA_BUNDLE`].
//! 3. `roles`     — as the master user: `backend/crates/db/bootstrap/roles.sql` (baked in at compile time).
//! 4. `database`  — as the master user: the app database (URL) must be OWNED by app_migrator, which
//!    migration 0001 assumes ("Runs as app_migrator, the database owner"); on RDS the instance creates it
//!    owned by the master. `ALTER DATABASE … OWNER TO app_migrator` when needed (T-0072 addition to the
//!    contract; a non-superuser master gets `SET` on app_migrator only for that statement).
//! 5. `passwords` — as the master user, one transaction: `ALTER ROLE app_user|app_worker|app_migrator PASSWORD
//!    '<SCRAM-SHA-256 verifier>'` (computed here; the plaintext never leaves the process). Static SQL text
//!    only: the verifiers are bind parameters (see [`set_passwords`]).
//! 6. `migrate`   — as app_migrator (URL login, must BE app_migrator): the embedded migrations.
//!
//! The master user logs in to the maintenance database [`MAINTENANCE_DB`], not the app database: after
//! migration 0001 only app_user/app_worker and the owner may CONNECT to the app database, and an RDS master
//! is not a real superuser (a second run would be refused). roles.sql is cluster-level either way.
//!
//! Every connection: host/port from the URL, TLS `verify-full` with the CA file at [`CA_BUNDLE`],
//! SCRAM-SHA-256 required (checked by [`probe`] before any password is sent), sqlx statement logging off.
//! Output never holds SQL text, row data, a secret or the URL: reasons are fixed strings, plus a SQLSTATE or
//! a migration version number where useful. No tracing subscriber is installed (fixed log level, no
//! `RUST_LOG` / `LOG_LEVEL`). Idempotent: every step is safe to run again (rotation = new verifiers).

use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sqlx::migrate::MigrateError;
use sqlx::postgres::{PgConnectOptions, PgSslMode};
use sqlx::{ConnectOptions, Connection, PgConnection};

pub mod env;
pub mod probe;
pub mod scram;
pub mod target;

use env::Inputs;
use target::Target;

/// The RDS CA bundle baked into the image (backend/Dockerfile). A constant: never from the environment.
pub const CA_BUNDLE: &str = "/etc/ssl/certs/rds-global-bundle.pem";

/// Cluster role bootstrap, run as the master user (owned by claude-db; embedded unchanged).
pub const ROLES_SQL: &str = include_str!("../../../crates/db/bootstrap/roles.sql");

/// Where the master user logs in (exists on every PostgreSQL server, RDS included).
pub const MAINTENANCE_DB: &str = "postgres";

const APPLICATION_NAME: &str = "bootstrap-migrate";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// Why a step failed. Display = the reason printed after `failed`; never holds a value from the
/// environment, the URL, SQL text or a server message.
#[derive(Debug)]
pub enum Failure {
    /// Variable name + fixed reason.
    Config(&'static str, &'static str),
    Probe(probe::ProbeError),
    Db(&'static str, Option<String>),
    Migrate(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Config(name, reason) => write!(f, "{name} {reason}"),
            Failure::Probe(error) => write!(f, "{error}"),
            Failure::Db(what, Some(code)) => write!(f, "{what} sqlstate={code}"),
            Failure::Db(what, None) => f.write_str(what),
            Failure::Migrate(reason) => f.write_str(reason),
        }
    }
}

impl From<probe::ProbeError> for Failure {
    fn from(error: probe::ProbeError) -> Self {
        Failure::Probe(error)
    }
}

/// Maps a sqlx error to a fixed reason (+ SQLSTATE). The error's own text is never used.
fn db_failure(error: &sqlx::Error) -> Failure {
    match error {
        sqlx::Error::Database(e) => Failure::Db("database error", e.code().map(|c| c.into_owned())),
        sqlx::Error::Tls(_) => Failure::Db("TLS verify-full failed", None),
        sqlx::Error::Io(_) => Failure::Db("connection error", None),
        sqlx::Error::Configuration(_) => Failure::Db("connection configuration error", None),
        sqlx::Error::Protocol(_) => Failure::Db("protocol error", None),
        _ => Failure::Db("database client error", None),
    }
}

fn migrate_failure(error: &MigrateError) -> Failure {
    match error {
        MigrateError::Execute(e) | MigrateError::ExecuteMigration(e, _) => db_failure(e),
        MigrateError::VersionMissing(v) => Failure::Migrate(format!(
            "the database has migration {v}, which this image does not contain"
        )),
        MigrateError::VersionMismatch(v) => {
            Failure::Migrate(format!("migration {v} differs from the applied one"))
        }
        MigrateError::Dirty(v) => Failure::Migrate(format!("migration {v} is partially applied")),
        _ => Failure::Migrate("migration error".to_owned()),
    }
}

/// Writes one result line. stdout only; the only output of the binary.
#[allow(clippy::print_stdout)] // the step lines ARE the interface (issue §5); no logger on purpose
pub fn report(line: &str) {
    println!("{line}");
}

/// A step failed (its line is already printed).
#[derive(Debug, PartialEq, Eq)]
pub struct StepFailed;

fn step<T>(name: &str, result: Result<T, Failure>) -> Result<T, StepFailed> {
    match result {
        Ok(value) => {
            report(&format!("{name}: ok"));
            Ok(value)
        }
        Err(failure) => {
            report(&format!("{name}: failed ({failure})"));
            Err(StepFailed)
        }
    }
}

fn connect_options(
    target: &Target,
    database: &str,
    user: &str,
    password: &str,
) -> PgConnectOptions {
    // `main` guarantees no PG* variable is set, so the base options carry nothing from the environment;
    // every field that matters is set explicitly anyway.
    PgConnectOptions::new_without_pgpass()
        .host(&target.host)
        .port(target.port)
        .username(user)
        .password(password)
        .database(database)
        .ssl_mode(PgSslMode::VerifyFull)
        .ssl_root_cert(CA_BUNDLE)
        .application_name(APPLICATION_NAME)
        .disable_statement_logging()
}

/// Pre-check (SCRAM over verify-full), then the real login.
async fn login(
    roots: &Arc<rustls::RootCertStore>,
    target: &Target,
    database: &str,
    user: &str,
    password: &str,
) -> Result<PgConnection, Failure> {
    probe::require_scram(Arc::clone(roots), &target.host, target.port, user, database)?;
    let options = connect_options(target, database, user, password);
    match tokio::time::timeout(CONNECT_TIMEOUT, PgConnection::connect_with(&options)).await {
        Ok(Ok(conn)) => Ok(conn),
        Ok(Err(error)) => Err(db_failure(&error)),
        Err(_) => Err(Failure::Db("connection timed out", None)),
    }
}

/// Static SQL only (QUALITY §D): `ALTER ROLE` takes no bind parameters, so the verifiers travel as bind
/// parameters into transaction-local settings, and a static DO block quotes them server-side (`%L`).
/// `log_statement = ddl` logs top-level statements only: the server log shows this DO text, never a
/// verifier, and the plaintext never leaves the process at all.
const SET_VERIFIERS: &str = "SELECT \
    pg_catalog.set_config('bootstrap_migrate.app_user', $1, true), \
    pg_catalog.set_config('bootstrap_migrate.app_worker', $2, true), \
    pg_catalog.set_config('bootstrap_migrate.app_migrator', $3, true)";
const ALTER_PASSWORDS: &str = "DO $alter$ BEGIN \
    EXECUTE pg_catalog.format('ALTER ROLE app_user PASSWORD %L', \
        pg_catalog.current_setting('bootstrap_migrate.app_user')); \
    EXECUTE pg_catalog.format('ALTER ROLE app_worker PASSWORD %L', \
        pg_catalog.current_setting('bootstrap_migrate.app_worker')); \
    EXECUTE pg_catalog.format('ALTER ROLE app_migrator PASSWORD %L', \
        pg_catalog.current_setting('bootstrap_migrate.app_migrator')); \
    END $alter$";

async fn set_passwords(conn: &mut PgConnection, inputs: &Inputs) -> Result<(), Failure> {
    let mut verifiers = Vec::with_capacity(3);
    for password in [
        &inputs.app_user_password,
        &inputs.app_worker_password,
        &inputs.app_migrator_password,
    ] {
        let verifier = scram::verifier(password)
            .map_err(|_| Failure::Db("system random generator failed", None))?;
        if !scram::is_safe_verifier(&verifier) {
            return Err(Failure::Db("verifier has an unexpected form", None));
        }
        verifiers.push(verifier);
    }
    let mut tx = conn.begin().await.map_err(|e| db_failure(&e))?;
    let mut set = sqlx::query(SET_VERIFIERS);
    for verifier in verifiers {
        set = set.bind(verifier);
    }
    set.execute(&mut *tx).await.map_err(|e| db_failure(&e))?;
    sqlx::raw_sql(ALTER_PASSWORDS)
        .execute(&mut *tx)
        .await
        .map_err(|e| db_failure(&e))?;
    tx.commit().await.map_err(|e| db_failure(&e))
}

/// Makes app_migrator the owner of `database` (idempotent: nothing happens if it already is).
/// A non-superuser master (RDS) needs SET on app_migrator for `ALTER DATABASE … OWNER TO`; it holds ADMIN
/// on the role (it created it in roles.sql), grants itself SET for the one statement and revokes it after.
async fn own_database(conn: &mut PgConnection, database: &str) -> Result<(), Failure> {
    let row: Option<(String, bool, bool)> = sqlx::query_as(
        "SELECT pg_catalog.pg_get_userbyid(d.datdba)::text, r.rolsuper, \
                pg_catalog.pg_has_role(current_user, 'app_migrator', 'SET') \
         FROM pg_catalog.pg_database d, pg_catalog.pg_roles r \
         WHERE d.datname = $1 AND r.rolname = current_user",
    )
    .bind(database)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| db_failure(&e))?;
    let Some((owner, superuser, can_set)) = row else {
        return Err(Failure::Db("the URL database does not exist", None));
    };
    if owner == db::roles::MIGRATOR {
        return Ok(());
    }
    // Static SQL: the name goes in as a bind parameter (session setting), quoted server-side (%I).
    sqlx::query("SELECT pg_catalog.set_config('bootstrap_migrate.database', $1, false)")
        .bind(database)
        .execute(&mut *conn)
        .await
        .map_err(|e| db_failure(&e))?;
    let self_grant = !superuser && !can_set;
    if self_grant {
        sqlx::raw_sql("GRANT app_migrator TO CURRENT_USER WITH INHERIT FALSE, SET TRUE")
            .execute(&mut *conn)
            .await
            .map_err(|e| db_failure(&e))?;
    }
    let result = sqlx::raw_sql(
        "DO $own$ BEGIN EXECUTE pg_catalog.format('ALTER DATABASE %I OWNER TO app_migrator', \
         pg_catalog.current_setting('bootstrap_migrate.database')); END $own$",
    )
    .execute(&mut *conn)
    .await
    .map(|_| ())
    .map_err(|e| db_failure(&e));
    if self_grant {
        sqlx::raw_sql("REVOKE app_migrator FROM CURRENT_USER")
            .execute(&mut *conn)
            .await
            .map_err(|e| db_failure(&e))?;
    }
    result
}

async fn migrate(conn: &mut PgConnection) -> Result<(), Failure> {
    let user: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| db_failure(&e))?;
    if user != db::roles::MIGRATOR {
        return Err(Failure::Migrate(
            "the URL login is not app_migrator".to_owned(),
        ));
    }
    db::migrations::MIGRATOR
        .run(conn)
        .await
        .map_err(|e| migrate_failure(&e))
}

/// Runs every step. `Ok` only if all succeeded. `get` reads the (already cleaned) environment.
pub async fn run(get: impl Fn(&str) -> Option<String>) -> Result<(), StepFailed> {
    let (inputs, target) = step(
        "config",
        env::read_inputs(get).and_then(|inputs| {
            let target = target::parse(&inputs.migrator_url)?;
            if target.migrator_password != inputs.app_migrator_password {
                return Err(Failure::Config(
                    env::DATABASE_MIGRATOR_URL,
                    "password differs from APP_MIGRATOR_PASSWORD",
                ));
            }
            Ok((inputs, target))
        }),
    )?;
    let roots = step(
        "tls",
        probe::load_roots(Path::new(CA_BUNDLE)).map_err(Failure::from),
    )?;

    let mut master = step(
        "roles",
        async {
            let mut conn = login(
                &roots,
                &target,
                MAINTENANCE_DB,
                &inputs.master_user,
                &inputs.master_password,
            )
            .await?;
            sqlx::raw_sql(ROLES_SQL)
                .execute(&mut conn)
                .await
                .map_err(|e| db_failure(&e))?;
            Ok(conn)
        }
        .await,
    )?;
    step(
        "database",
        own_database(&mut master, &target.database).await,
    )?;
    step("passwords", set_passwords(&mut master, &inputs).await)?;
    let _ = master.close().await;

    step(
        "migrate",
        async {
            let mut conn = login(
                &roots,
                &target,
                &target.database,
                db::roles::MIGRATOR,
                &target.migrator_password,
            )
            .await?;
            migrate(&mut conn).await?;
            let _ = conn.close().await;
            Ok(())
        }
        .await,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_sql_is_the_db_crate_file_and_sets_no_password() {
        assert!(ROLES_SQL.contains("CREATE ROLE %I"));
        let code = ROLES_SQL
            .lines()
            .filter(|line| !line.trim_start().starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n")
            .to_uppercase();
        assert!(
            !code.contains("PASSWORD"),
            "roles.sql must not set passwords"
        );
    }

    #[test]
    fn failure_text_is_fixed() {
        let f = Failure::Db("database error", Some("28P01".into()));
        assert_eq!(f.to_string(), "database error sqlstate=28P01");
        let f = migrate_failure(&MigrateError::VersionMissing(7));
        assert!(f.to_string().contains("migration 7"));
    }
}
