//! PostgreSQL access for every crate (ADR-0002 tenant isolation).
//!
//! - [`Database`]: connection pool for ONE runtime role (`app_user` for the api, `app_worker` for the
//!   worker). It never hands out a raw connection.
//! - [`TenantTx`]: the only way to run tenant queries. Opening one runs
//!   `SELECT set_config('app.tenant_id', $1, true)` (transaction-local) first, so RLS sees the tenant.
//!   Opening one needs a [`kernel::TenantContext`]; without it you get [`DbError::MissingTenantContext`].
//! - [`SystemTx`]: a transaction with NO tenant (`app.tenant_id` = ''), for calling the SECURITY DEFINER
//!   functions (`auth_*`, `jobs_*`). Tenant tables are empty there: RLS fails closed.
//! - [`migrations`]: the embedded migrations (`backend/migrations/`), applied by the `migrate` binary.
//! - `testing` (feature `test-util`): a throwaway database per test.

pub mod config;
mod database;
mod error;
pub mod migrations;
mod transaction;

#[cfg(feature = "test-util")]
pub mod testing;

pub use config::DbConfig;
pub use database::Database;
pub use error::DbError;
pub use transaction::{SystemTx, TenantTx};

/// The names of the four PostgreSQL roles (ADR-0002 A1.2), created by `bootstrap/roles.sql`.
pub mod roles {
    /// Owns every table; runs migrations only.
    pub const MIGRATOR: &str = "app_migrator";
    /// Runtime role of the api.
    pub const USER: &str = "app_user";
    /// Runtime role of the worker.
    pub const WORKER: &str = "app_worker";
    /// NOLOGIN owner of the SECURITY DEFINER functions.
    pub const DEFINER: &str = "app_definer";
}
