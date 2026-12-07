//! The connection pool of one runtime role.

use std::time::Duration;

use kernel::{RequestContext, TenantContext};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::{DbConfig, DbError, SystemTx, TenantTx};

/// How long the health probe waits for `SELECT 1`.
pub const PING_TIMEOUT: Duration = Duration::from_secs(2);

/// Pool for ONE role (`app_user` in the api, `app_worker` in the worker). Cheap to clone.
/// There is deliberately no accessor for the raw pool: every query runs in a [`TenantTx`] or [`SystemTx`].
#[derive(Clone)]
pub struct Database {
    pool: PgPool,
}

impl Database {
    /// Connects now and fails if the database is unreachable (use at process start).
    pub async fn connect(config: &DbConfig) -> Result<Self, DbError> {
        let pool = pool_options(config)
            .connect_with(config.connect_options())
            .await
            .map_err(DbError::Unavailable)?;
        Ok(Database { pool })
    }

    /// Creates the pool without connecting; connections open on first use.
    pub fn connect_lazy(config: &DbConfig) -> Self {
        Database {
            pool: pool_options(config).connect_lazy_with(config.connect_options()),
        }
    }

    /// Opens a transaction bound to `tenant` (`set_config('app.tenant_id', tenant, true)`).
    pub async fn begin_tenant(&self, tenant: &TenantContext) -> Result<TenantTx, DbError> {
        let tx = self.pool.begin().await?;
        TenantTx::begin(tx, *tenant).await
    }

    /// Opens a tenant transaction for a request. Refuses with [`DbError::MissingTenantContext`]
    /// (before touching the database) when the request has no tenant.
    pub async fn begin_for_request(&self, context: &RequestContext) -> Result<TenantTx, DbError> {
        let tenant = context.tenant.ok_or(DbError::MissingTenantContext)?;
        self.begin_tenant(&tenant).await
    }

    /// Opens a transaction with no tenant, for SECURITY DEFINER function calls only.
    pub async fn begin_without_tenant(&self) -> Result<SystemTx, DbError> {
        let tx = self.pool.begin().await?;
        SystemTx::begin(tx).await
    }

    /// Connectivity probe for `/health`: `SELECT 1` within [`PING_TIMEOUT`].
    pub async fn ping(&self) -> Result<(), DbError> {
        let probe = sqlx::query("SELECT 1").execute(&self.pool);
        match tokio::time::timeout(PING_TIMEOUT, probe).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(error)) => Err(DbError::Unavailable(error)),
            Err(_elapsed) => Err(DbError::Unavailable(sqlx::Error::PoolTimedOut)),
        }
    }

    /// Closes every connection; waits for checked-out connections to come back.
    pub async fn close(&self) {
        self.pool.close().await;
    }

    #[cfg(feature = "test-util")]
    pub(crate) fn from_pool(pool: PgPool) -> Self {
        Database { pool }
    }

    /// TEST ONLY (feature `test-util`): a raw pooled connection, bypassing the transaction
    /// wrappers, to prove what a connection carries when it comes back from the pool.
    #[cfg(feature = "test-util")]
    pub async fn acquire_raw_for_test(
        &self,
    ) -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>, DbError> {
        Ok(self.pool.acquire().await?)
    }
}

fn pool_options(config: &DbConfig) -> PgPoolOptions {
    reset_session_on_release(
        PgPoolOptions::new()
            .max_connections(config.max_connections)
            .acquire_timeout(config.acquire_timeout),
    )
}

/// Defense in depth for ADR-0002 §3: every connection that goes back to the pool runs `RESET ALL`,
/// so a session-level `SET app.tenant_id = …` (forbidden, but possible through a bug or a raw
/// COMMIT) can never reach the next borrower. `TenantTx` / `SystemTx` still set the value first in
/// every transaction. If the reset fails, the connection is closed instead of reused.
pub(crate) fn reset_session_on_release(options: PgPoolOptions) -> PgPoolOptions {
    options.after_release(|conn, _meta| {
        Box::pin(async move {
            sqlx::raw_sql("RESET ALL").execute(&mut *conn).await?;
            Ok(true)
        })
    })
}
