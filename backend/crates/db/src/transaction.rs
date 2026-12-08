//! Transaction wrappers. Both deref to `PgConnection`, so queries run as
//! `sqlx::query("...").fetch_all(&mut *tx)`.

use std::ops::{Deref, DerefMut};

use kernel::TenantContext;
use sqlx::{PgConnection, Postgres, Transaction};

use crate::DbError;

/// A transaction bound to ONE tenant: `app.tenant_id` is set transaction-locally before it is handed
/// out, so every RLS policy sees exactly this tenant. Dropping it without `commit` rolls back.
pub struct TenantTx {
    tx: Transaction<'static, Postgres>,
    tenant: TenantContext,
}

impl TenantTx {
    pub(crate) async fn begin(
        mut tx: Transaction<'static, Postgres>,
        tenant: TenantContext,
    ) -> Result<Self, DbError> {
        set_tenant_setting(&mut tx, &tenant.tenant_id.to_string()).await?;
        Ok(TenantTx { tx, tenant })
    }

    /// The tenant this transaction is bound to (use it for the app-side tenant filter too, ADR-0002 §6).
    pub fn tenant(&self) -> TenantContext {
        self.tenant
    }

    pub async fn commit(self) -> Result<(), DbError> {
        self.tx.commit().await.map_err(DbError::from)
    }

    pub async fn rollback(self) -> Result<(), DbError> {
        self.tx.rollback().await.map_err(DbError::from)
    }
}

impl Deref for TenantTx {
    type Target = PgConnection;
    fn deref(&self) -> &PgConnection {
        &self.tx
    }
}

impl DerefMut for TenantTx {
    fn deref_mut(&mut self) -> &mut PgConnection {
        &mut self.tx
    }
}

/// A transaction with NO tenant (`app.tenant_id` = '' transaction-locally). For the SECURITY DEFINER
/// functions (`auth_*`, `jobs_*`) only; every tenant table reads as empty here (RLS fails closed).
pub struct SystemTx {
    tx: Transaction<'static, Postgres>,
}

impl SystemTx {
    pub(crate) async fn begin(mut tx: Transaction<'static, Postgres>) -> Result<Self, DbError> {
        // Explicitly clear it, whatever an earlier user of this pooled connection did.
        set_tenant_setting(&mut tx, "").await?;
        Ok(SystemTx { tx })
    }

    pub async fn commit(self) -> Result<(), DbError> {
        self.tx.commit().await.map_err(DbError::from)
    }

    pub async fn rollback(self) -> Result<(), DbError> {
        self.tx.rollback().await.map_err(DbError::from)
    }
}

impl Deref for SystemTx {
    type Target = PgConnection;
    fn deref(&self) -> &PgConnection {
        &self.tx
    }
}

impl DerefMut for SystemTx {
    fn deref_mut(&mut self) -> &mut PgConnection {
        &mut self.tx
    }
}

/// Transaction-local (`is_local = true`): reverts at COMMIT/ROLLBACK, so a pooled connection can
/// never carry a tenant into the next request. Never use a session-level `SET` (ADR-0002 §4).
async fn set_tenant_setting(conn: &mut PgConnection, value: &str) -> Result<(), DbError> {
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(value)
        .execute(conn)
        .await?;
    Ok(())
}
