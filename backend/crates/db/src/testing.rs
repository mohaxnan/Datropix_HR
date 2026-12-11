//! Test harness (feature `test-util`): one throwaway database per test, on a real PostgreSQL.
//!
//! Needs a LOCAL or CI Postgres reachable with superuser rights:
//! - `TEST_DATABASE_ADMIN_URL` — superuser URL; default = the local compose server
//!   (`infra/docker/docker-compose.yml`): `postgres://postgres:local-dev-password@127.0.0.1:55432/postgres`.
//! - `TEST_DATABASE_ROLE_PASSWORD` — password the harness gives the login roles; default `local-dev-password`.
//!
//! Per test binary it runs `bootstrap/roles.sql` once (under an advisory lock) and drops test
//! databases left over (older than 1 hour) by crashed runs; per test it creates
//! database `test_<uuid>` owned by `app_migrator`, applies all migrations as `app_migrator`, and opens
//! pools as `app_user` and `app_worker` — the real roles, real logins, real RLS.
//! The harness refuses non-local hosts so it can never touch a shared server.

#![allow(clippy::expect_used, clippy::panic)] // Test-only: a failed setup is a test failure.

use std::str::FromStr;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool};
use tokio::sync::OnceCell;

use crate::database::reset_session_on_release;
use crate::{Database, migrations, roles};

/// A transaction of the table owner (`migrator` pool) bound to `tenant`, for fixtures that write
/// rows no runtime role may write — e.g. `user_memberships`, created at runtime only by the invite
/// accept door (ADR-0002 A2.4 rule 1). FORCE RLS still applies to the owner.
pub async fn owner_tenant_tx(
    migrator: &PgPool,
    tenant: &kernel::TenantContext,
) -> Result<crate::TenantTx, crate::DbError> {
    crate::TenantTx::begin(migrator.begin().await?, *tenant).await
}

pub const DEFAULT_ADMIN_URL: &str =
    "postgres://postgres:local-dev-password@127.0.0.1:55432/postgres";
pub const DEFAULT_ROLE_PASSWORD: &str = "local-dev-password";

/// Arbitrary constant key for `pg_advisory_lock` around the role bootstrap. Tests that change
/// cluster-wide roles hold it too.
pub const BOOTSTRAP_LOCK_KEY: i64 = 0x0D47_0009;
const ALLOWED_HOSTS: [&str; 4] = ["127.0.0.1", "localhost", "::1", "postgres"];

/// Test databases older than this are considered leftovers of a crashed run.
const STALE_AFTER: std::time::Duration = std::time::Duration::from_secs(3600);

static BOOTSTRAPPED: OnceCell<()> = OnceCell::const_new();

/// A fresh, fully migrated database. Call [`TestDb::drop_database`] at the end of the test.
pub struct TestDb {
    name: String,
    admin: PgConnectOptions,
    role_password: String,
    migrator: PgPool,
    app_user: Database,
    app_worker: Database,
}

impl TestDb {
    /// A new database with every migration applied.
    pub async fn create() -> Self {
        Self::create_inner(true).await
    }

    /// A new EMPTY database (no migrations), e.g. to run the `migrate` binary against it.
    pub async fn create_empty() -> Self {
        Self::create_inner(false).await
    }

    async fn create_inner(apply_migrations: bool) -> Self {
        let admin = admin_options();
        let role_password = std::env::var("TEST_DATABASE_ROLE_PASSWORD")
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_ROLE_PASSWORD.to_owned());

        BOOTSTRAPPED
            .get_or_init(|| bootstrap_roles(&admin, &role_password))
            .await;

        let name = format!("test_{}", uuid::Uuid::now_v7().simple());
        let mut conn = admin_connection(&admin).await;
        // Audited: `name` is "test_" + a generated UUID (hex only); the owner is a constant.
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE {name} OWNER {}",
            roles::MIGRATOR
        )))
        .execute(&mut conn)
        .await
        .expect("create test database");
        conn.close().await.ok();

        let migrator = pool_as(&admin, &name, roles::MIGRATOR, &role_password, raw(2)).await;
        if apply_migrations {
            migrations::run(&migrator)
                .await
                .expect("migrations apply cleanly on an empty database");
        }
        // The runtime pools behave like production ones (session reset on release).
        let runtime = || reset_session_on_release(raw(4));
        let app_user = pool_as(&admin, &name, roles::USER, &role_password, runtime()).await;
        let app_worker = pool_as(&admin, &name, roles::WORKER, &role_password, runtime()).await;

        TestDb {
            name,
            admin,
            role_password,
            migrator,
            app_user: Database::from_pool(app_user),
            app_worker: Database::from_pool(app_worker),
        }
    }

    /// The api runtime role.
    pub fn app_user(&self) -> &Database {
        &self.app_user
    }

    /// The worker runtime role.
    pub fn app_worker(&self) -> &Database {
        &self.app_worker
    }

    /// The table owner, for fixtures. FORCE RLS applies to it too: set `app.tenant_id` to write
    /// tenant rows.
    pub fn migrator(&self) -> &PgPool {
        &self.migrator
    }

    /// The database name (`test_<uuid>`).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// A `postgres://` URL for this database logged in as `role` (for spawning binaries).
    pub fn url_as(&self, role: &str) -> String {
        let host = self.admin.get_host();
        let host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.to_owned()
        };
        format!(
            "postgres://{role}:{}@{host}:{}/{}",
            self.role_password,
            self.admin.get_port(),
            self.name
        )
    }

    /// A raw single-connection pool logged in as `role`, for tests that must bypass the `Database`
    /// wrapper (e.g. prove that a query WITHOUT `set_config` sees zero rows). It has NO session
    /// reset on release, unlike every `Database` pool.
    pub async fn raw_pool_as(&self, role: &str) -> PgPool {
        pool_as(&self.admin, &self.name, role, &self.role_password, raw(1)).await
    }

    /// One login as `role` to ANY database of the test server (e.g. to prove it is refused).
    pub async fn connect_as(
        &self,
        role: &str,
        database: &str,
    ) -> Result<PgConnection, sqlx::Error> {
        let options = self
            .admin
            .clone()
            .database(database)
            .username(role)
            .password(&self.role_password);
        PgConnection::connect_with(&options).await
    }

    /// The database the admin URL points at (the server's maintenance database, `postgres`).
    pub fn maintenance_database(&self) -> String {
        self.admin.get_database().unwrap_or("postgres").to_owned()
    }

    /// A superuser pool on this database, for catalog inspection only.
    pub async fn admin_pool(&self) -> PgPool {
        PgPoolOptions::new()
            .max_connections(1)
            .connect_with(self.admin.clone().database(&self.name))
            .await
            .expect("admin connection to test database")
    }

    /// Like [`TestDb::admin_pool`], but every connection runs with `search_path` = `search_path`,
    /// to prove that catalog checks do not depend on the inspecting session's search_path.
    pub async fn admin_pool_with_search_path(&self, search_path: &'static str) -> PgPool {
        PgPoolOptions::new()
            .max_connections(1)
            .after_connect(move |conn, _meta| {
                Box::pin(async move {
                    sqlx::query("SELECT set_config('search_path', $1, false)")
                        .bind(search_path)
                        .execute(conn)
                        .await
                        .map(|_| ())
                })
            })
            .connect_with(self.admin.clone().database(&self.name))
            .await
            .expect("admin connection to test database")
    }

    pub async fn drop_database(self) {
        self.app_user.close().await;
        self.app_worker.close().await;
        self.migrator.close().await;
        let mut conn = admin_connection(&self.admin).await;
        // Audited: generated name, see `create`.
        sqlx::raw_sql(AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS {} WITH (FORCE)",
            self.name
        )))
        .execute(&mut conn)
        .await
        .expect("drop test database");
        conn.close().await.ok();
    }
}

fn admin_options() -> PgConnectOptions {
    let url = std::env::var("TEST_DATABASE_ADMIN_URL")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_ADMIN_URL.to_owned());
    let options = PgConnectOptions::from_str(&url).expect("TEST_DATABASE_ADMIN_URL is a valid URL");
    let host = options.get_host();
    assert!(
        ALLOWED_HOSTS.contains(&host),
        "the test harness only runs against a local/CI Postgres (host must be one of {ALLOWED_HOSTS:?})"
    );
    options
}

async fn admin_connection(admin: &PgConnectOptions) -> PgConnection {
    PgConnection::connect_with(admin).await.expect(
        "cannot reach the test Postgres. Start it: \
         docker compose -f infra/docker/docker-compose.yml up -d --wait \
         (or set TEST_DATABASE_ADMIN_URL)",
    )
}

async fn bootstrap_roles(admin: &PgConnectOptions, role_password: &str) {
    let mut conn = admin_connection(admin).await;
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(BOOTSTRAP_LOCK_KEY)
        .execute(&mut conn)
        .await
        .expect("advisory lock");
    sqlx::raw_sql(include_str!("../bootstrap/roles.sql"))
        .execute(&mut conn)
        .await
        .expect("bootstrap/roles.sql runs");
    let quoted = role_password.replace('\'', "''");
    for role in [roles::MIGRATOR, roles::USER, roles::WORKER] {
        // Audited: `role` is a constant; the password is a quoted literal with `'` doubled
        // (ALTER ROLE cannot take a bind parameter).
        sqlx::raw_sql(AssertSqlSafe(format!(
            "ALTER ROLE {role} PASSWORD '{quoted}'"
        )))
        .execute(&mut conn)
        .await
        .expect("set test role password");
    }
    drop_stale_test_databases(&mut conn).await;
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(BOOTSTRAP_LOCK_KEY)
        .execute(&mut conn)
        .await
        .expect("advisory unlock");
    conn.close().await.ok();
}

/// A test that panics skips `drop_database`. Its database name carries a UUIDv7, i.e. its creation
/// time, so databases older than [`STALE_AFTER`] are leftovers of finished runs and are dropped.
/// Younger ones may belong to a test running right now and are kept.
async fn drop_stale_test_databases(conn: &mut PgConnection) {
    let names: Vec<String> =
        sqlx::query_scalar("SELECT datname::text FROM pg_database WHERE datname LIKE 'test\\_%'")
            .fetch_all(&mut *conn)
            .await
            .expect("list test databases");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default();
    for name in names {
        let Some(created) = name
            .strip_prefix("test_")
            .and_then(|hex| uuid::Uuid::try_parse(hex).ok())
            .and_then(|id| id.get_timestamp())
            .map(|timestamp| timestamp.to_unix().0)
        else {
            continue;
        };
        if now.saturating_sub(created) > STALE_AFTER.as_secs() {
            // Audited: `name` matched test_<uuid> above (hex only).
            sqlx::raw_sql(AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
            )))
            .execute(&mut *conn)
            .await
            .expect("drop stale test database");
        }
    }
}

fn raw(max_connections: u32) -> PgPoolOptions {
    PgPoolOptions::new().max_connections(max_connections)
}

async fn pool_as(
    admin: &PgConnectOptions,
    database: &str,
    role: &str,
    password: &str,
    pool_options: PgPoolOptions,
) -> PgPool {
    let options = admin
        .clone()
        .database(database)
        .username(role)
        .password(password);
    pool_options
        .connect_with(options)
        .await
        .unwrap_or_else(|error| panic!("login as {role} failed: {error}"))
}
