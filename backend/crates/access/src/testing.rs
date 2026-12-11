//! Fixtures for tests of any crate (feature `test-util`): a tenant with its default roles, members
//! holding chosen roles, a change log that only collects. Synthetic data only.
//!
//! Global rows (tenants, users, the permission catalog) are written through the MIGRATOR pool:
//! the runtime role has no grant on them. Tenant rows go through the runtime role under RLS, like
//! production code.
#![allow(clippy::expect_used)] // Test fixtures: a failed setup is a test failure.

use std::sync::Mutex;

use db::{Database, TenantTx};
use kernel::{TenantContext, TenantId, UserId};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    AccessChange, AccessDenial, ChangeLog, DataScope, DefaultRole, Principal, RecordFuture,
    Registry, roles,
};

/// A [`ChangeLog`] that keeps every change and every denial in memory.
#[derive(Debug, Default)]
pub struct CollectingLog {
    changes: Mutex<Vec<AccessChange>>,
    denials: Mutex<Vec<AccessDenial>>,
}

impl CollectingLog {
    pub fn changes(&self) -> Vec<AccessChange> {
        self.changes.lock().expect("log lock").clone()
    }

    pub fn denials(&self) -> Vec<AccessDenial> {
        self.denials.lock().expect("log lock").clone()
    }
}

impl ChangeLog for CollectingLog {
    fn record<'a>(&'a self, _tx: &'a mut TenantTx, change: AccessChange) -> RecordFuture<'a> {
        self.changes.lock().expect("log lock").push(change);
        Box::pin(async { Ok(()) })
    }

    fn record_denial<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        denial: AccessDenial,
    ) -> RecordFuture<'a> {
        self.denials.lock().expect("log lock").push(denial);
        Box::pin(async { Ok(()) })
    }
}

/// Inserts every registered code into the global catalog (as the migration will).
pub async fn seed_catalog(migrator: &PgPool, registry: &Registry) {
    for (code, module, description) in registry.catalog_rows() {
        sqlx::query(
            "INSERT INTO permissions (code, module, description) VALUES ($1, $2, $3) \
             ON CONFLICT (code) DO NOTHING",
        )
        .bind(code)
        .bind(module)
        .bind(description)
        .execute(migrator)
        .await
        .expect("seed permission catalog");
    }
}

/// A new tenant with the catalog seeded and its default roles synced.
pub async fn tenant_with_roles(
    migrator: &PgPool,
    app_user: &Database,
    registry: &Registry,
) -> TenantContext {
    seed_catalog(migrator, registry).await;
    let tenant_id = TenantId::generate();
    sqlx::query(
        "INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, 'شركة تجريبية', 'Synthetic Co')",
    )
    .bind(tenant_id.as_uuid())
    .execute(migrator)
    .await
    .expect("insert tenant");
    let tenant = TenantContext { tenant_id };
    let mut tx = app_user.begin_tenant(&tenant).await.expect("begin");
    roles::sync_system_roles(&mut tx, registry, &CollectingLog::default())
        .await
        .expect("sync default roles");
    tx.commit().await.expect("commit");
    tenant
}

/// A new user with an ACTIVE membership in `tenant` holding `assignments` (role code, scope).
pub async fn member(
    migrator: &PgPool,
    app_user: &Database,
    tenant: TenantContext,
    assignments: &[(&str, DataScope)],
) -> Principal {
    let user_id = UserId::generate();
    sqlx::query(
        "INSERT INTO users (id, email, password_hash) VALUES ($1, $2, 'synthetic-not-a-hash')",
    )
    .bind(user_id.as_uuid())
    .bind(format!("user-{}@example.test", user_id.as_uuid().simple()))
    .execute(migrator)
    .await
    .expect("insert user");
    // Memberships are created only by the invite accept door (ADR-0002 A2.4 rule 1, migration 0011):
    // no runtime role may INSERT them, so the fixture writes it as the owner under tenant context.
    let mut owner = db::testing::owner_tenant_tx(migrator, &tenant)
        .await
        .expect("begin owner");
    let membership_id: Uuid = sqlx::query_scalar(
        "INSERT INTO user_memberships (tenant_id, user_id, status) VALUES ($1, $2, 'active') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(user_id.as_uuid())
    .fetch_one(&mut *owner)
    .await
    .expect("insert membership");
    owner.commit().await.expect("commit membership");
    let mut tx = app_user.begin_tenant(&tenant).await.expect("begin");
    for (role_code, scope) in assignments {
        sqlx::query(
            "INSERT INTO membership_roles (tenant_id, membership_id, role_code, scope, \
             scope_legal_entity_id, scope_org_unit_id) VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(membership_id)
        .bind(role_code)
        .bind(scope.kind().db_value())
        .bind(scope.legal_entity_id())
        .bind(scope.org_unit_id())
        .execute(&mut *tx)
        .await
        .expect("insert role assignment");
    }
    tx.commit().await.expect("commit");
    Principal {
        tenant,
        user_id,
        membership_id,
    }
}

/// A member holding one default role with its usual scope (ALL / TEAM / SELF).
pub async fn member_with_role(
    migrator: &PgPool,
    app_user: &Database,
    tenant: TenantContext,
    role: DefaultRole,
) -> Principal {
    let scope = match role.usual_scope() {
        crate::ScopeKind::Team => DataScope::Team,
        crate::ScopeKind::OwnSelf => DataScope::OwnSelf,
        _ => DataScope::All,
    };
    member(migrator, app_user, tenant, &[(role.code(), scope)]).await
}

/// Sets a membership's status (`active` / `suspended`).
pub async fn set_membership_status(app_user: &Database, principal: &Principal, status: &str) {
    let mut tx = app_user
        .begin_tenant(&principal.tenant)
        .await
        .expect("begin");
    sqlx::query("UPDATE user_memberships SET status = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(principal.tenant.tenant_id.as_uuid())
        .bind(principal.membership_id)
        .bind(status)
        .execute(&mut *tx)
        .await
        .expect("update membership status");
    tx.commit().await.expect("commit");
}
