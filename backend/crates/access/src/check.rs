//! [`RoleAccess`]: the permission lookup over the tables of migrations 0003 + 0009.
//!
//! A caller holds a permission under a scope when ALL of these hold, read fresh in the caller's
//! tenant transaction (RLS: this tenant only):
//! - the membership is the principal's (same user) and `active`;
//! - it has an assignment (`membership_roles`) of a role (`roles`, joined by code) that grants the
//!   code (`role_permissions`); the assignment's scope is the scope of the grant.
//!
//! Anything else (no membership, suspended, no role, unknown code) gives no grant: deny by default.

use db::TenantTx;
use kernel::AppError;
use sqlx::Row;
use uuid::Uuid;

use crate::{
    AccessControl, DataScope, Grants, GrantsFuture, Permission, Principal, ScopeKind, query_failed,
};

/// The real permission check (replaces the T-0092 deny-all default).
#[derive(Debug, Clone, Copy, Default)]
pub struct RoleAccess;

impl AccessControl for RoleAccess {
    fn grants<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        Box::pin(async move {
            let held = held_scopes(tx, principal, Some(permission.code())).await?;
            Ok(Grants::new(held.into_iter().map(|(_, scope)| scope)))
        })
    }
}

/// (permission code, scope) of every grant the principal holds, or of one code only.
pub(crate) async fn held_scopes(
    tx: &mut TenantTx,
    principal: &Principal,
    only: Option<&str>,
) -> Result<Vec<(String, DataScope)>, AppError> {
    if tx.tenant() != principal.tenant {
        tracing::error!("permission lookup in a transaction of another tenant");
        return Err(AppError::internal());
    }
    let rows = sqlx::query(
        "SELECT rp.permission_code, mr.scope, mr.scope_legal_entity_id, mr.scope_org_unit_id \
         FROM membership_roles mr \
         JOIN user_memberships m ON m.tenant_id = mr.tenant_id AND m.id = mr.membership_id \
         JOIN roles r ON r.tenant_id = mr.tenant_id AND r.code = mr.role_code \
         JOIN role_permissions rp ON rp.tenant_id = r.tenant_id AND rp.role_id = r.id \
         WHERE mr.tenant_id = $1 AND mr.membership_id = $2 AND m.user_id = $3 \
           AND m.status = 'active' AND ($4::text IS NULL OR rp.permission_code = $4) \
         ORDER BY rp.permission_code, mr.scope",
    )
    .bind(principal.tenant.tenant_id.as_uuid())
    .bind(principal.membership_id)
    .bind(principal.user_id.as_uuid())
    .bind(only)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read grants"))?;
    rows.iter()
        .map(|row| {
            let code: String = row.try_get("permission_code")?;
            let scope = read_scope(row)?;
            Ok((code, scope))
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode grant"))
}

/// Whether the principal's ACTIVE membership holds the role `role_code` over the whole company
/// (scope ALL). A narrower assignment does not count: OWNER powers are company-wide only.
pub(crate) async fn holds_role_company_wide(
    tx: &mut TenantTx,
    principal: &Principal,
    role_code: &str,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM membership_roles mr \
         JOIN user_memberships m ON m.tenant_id = mr.tenant_id AND m.id = mr.membership_id \
         WHERE mr.tenant_id = $1 AND mr.membership_id = $2 AND m.user_id = $3 \
           AND m.status = 'active' AND mr.role_code = $4 AND mr.scope = 'ALL')",
    )
    .bind(principal.tenant.tenant_id.as_uuid())
    .bind(principal.membership_id)
    .bind(principal.user_id.as_uuid())
    .bind(role_code)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read role holder"))
}

/// The scope of a `membership_roles` row (columns `scope`, `scope_legal_entity_id`,
/// `scope_org_unit_id`). A row that does not fit (impossible under the table CHECKs) is an error.
pub(crate) fn read_scope(row: &sqlx::postgres::PgRow) -> Result<DataScope, sqlx::Error> {
    let kind: String = row.try_get("scope")?;
    let legal_entity: Option<Uuid> = row.try_get("scope_legal_entity_id")?;
    let org_unit: Option<Uuid> = row.try_get("scope_org_unit_id")?;
    ScopeKind::from_db(&kind)
        .and_then(|kind| DataScope::from_parts(kind, legal_entity, org_unit))
        .ok_or_else(|| sqlx::Error::Decode("membership_roles scope does not fit".into()))
}
