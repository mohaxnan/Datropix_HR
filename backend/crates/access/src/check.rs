//! [`RoleAccess`]: the permission lookup over the tables of migrations 0003 + 0009.
//!
//! A caller holds a permission under a scope when ALL of these hold, read fresh in the caller's
//! tenant transaction (RLS: this tenant only):
//! - the membership is the principal's (same user) and `active`;
//! - it has an assignment (`membership_roles`) of a role (`roles`, joined by code) that grants the
//!   code (`role_permissions`); the scope of the grant is the OVERLAP of the grant's reach
//!   (`role_permissions.reach`, T-0145) and the assignment's scope ([`DataScope::narrow`]); an
//!   empty overlap gives nothing. Several roles add up (union). ASSIGNED (the default) = the
//!   assignment scope, i.e. the behaviour before T-0145.
//!
//! Anything else (no membership, suspended, no role, unknown code) gives no grant: deny by default.
//! Every module checks through [`Grants`] (`covers`, `has_all`, `people::insights::scope_of`), so
//! a narrower reach limits every existing endpoint on the next request; nothing is cached across
//! requests (T-0156: within ONE request the grants are read once, see [`crate::request_cache`]).

use db::TenantTx;
use kernel::AppError;
use sqlx::Row;
use uuid::Uuid;

use crate::{
    AccessControl, DataScope, GrantReach, Grants, GrantsFuture, Permission, Principal, ScopeKind,
    query_failed, request_cache,
};

/// One (assignment × grant) row: the role a membership holds, one code of it, the grant's reach
/// and the assignment's scope. The effective scope is `assignment.narrow(reach)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantRow {
    pub membership_id: Uuid,
    pub user_id: Uuid,
    pub role_code: String,
    pub code: String,
    pub reach: GrantReach,
    pub assignment: DataScope,
}

impl GrantRow {
    /// `None` when the overlap is empty.
    pub fn effective(&self) -> Option<DataScope> {
        self.assignment.narrow(self.reach)
    }
}

/// Every (assignment × grant) row of ACTIVE memberships of the transaction's tenant, optionally of
/// one membership and/or one code. Ordered by membership, code, role.
pub(crate) async fn grant_rows(
    tx: &mut TenantTx,
    membership: Option<Uuid>,
    code: Option<&str>,
) -> Result<Vec<GrantRow>, AppError> {
    let rows = sqlx::query(
        "SELECT m.id AS membership_id, m.user_id, mr.role_code, rp.permission_code, rp.reach, \
           mr.scope, mr.scope_legal_entity_id, mr.scope_org_unit_id \
         FROM membership_roles mr \
         JOIN user_memberships m ON m.tenant_id = mr.tenant_id AND m.id = mr.membership_id \
         JOIN roles r ON r.tenant_id = mr.tenant_id AND r.code = mr.role_code \
         JOIN role_permissions rp ON rp.tenant_id = r.tenant_id AND rp.role_id = r.id \
         WHERE mr.tenant_id = $1 AND m.status = 'active' \
           AND ($2::uuid IS NULL OR mr.membership_id = $2) \
           AND ($3::text IS NULL OR rp.permission_code = $3) \
         ORDER BY m.id, rp.permission_code, mr.role_code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership)
    .bind(code)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read grants"))?;
    rows.iter()
        .map(|row| {
            let reach: String = row.try_get("reach")?;
            Ok(GrantRow {
                membership_id: row.try_get("membership_id")?,
                user_id: row.try_get("user_id")?,
                role_code: row.try_get("role_code")?,
                code: row.try_get("permission_code")?,
                reach: GrantReach::from_db(&reach)
                    .ok_or_else(|| sqlx::Error::Decode("unknown grant reach".into()))?,
                assignment: read_scope(row)?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode grant"))
}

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
            if request_cache::active() {
                // T-0156: inside a request, all of the caller's grants are read once and every
                // later check filters them in memory (same rows, same order as the code filter).
                if tx.tenant() != principal.tenant {
                    tracing::error!("permission lookup in a transaction of another tenant");
                    return Err(AppError::internal());
                }
                let held = match request_cache::lookup(principal) {
                    Some(held) => held,
                    None => {
                        let held = std::sync::Arc::new(held_scopes(tx, principal, None).await?);
                        request_cache::store(principal, &held);
                        held
                    }
                };
                return Ok(Grants::new(
                    held.iter()
                        .filter(|(code, _)| code == permission.code())
                        .map(|(_, scope)| *scope),
                ));
            }
            let held = held_scopes(tx, principal, Some(permission.code())).await?;
            Ok(Grants::new(held.into_iter().map(|(_, scope)| scope)))
        })
    }
}

/// (permission code, effective scope) of every grant the principal holds, or of one code only.
/// Grants whose overlap is empty are left out.
pub(crate) async fn held_scopes(
    tx: &mut TenantTx,
    principal: &Principal,
    only: Option<&str>,
) -> Result<Vec<(String, DataScope)>, AppError> {
    if tx.tenant() != principal.tenant {
        tracing::error!("permission lookup in a transaction of another tenant");
        return Err(AppError::internal());
    }
    let rows = grant_rows(tx, Some(principal.membership_id), only).await?;
    Ok(rows
        .into_iter()
        // The membership must be the principal's own (same user), as before T-0145.
        .filter(|row| row.user_id == *principal.user_id.as_uuid())
        .filter_map(|row| row.effective().map(|scope| (row.code, scope)))
        .collect())
}

/// Every ACTIVE member of the transaction's tenant who holds `permission`, with the effective
/// scopes he holds it under (T-0130: the recipients of an alert are the holders whose grants cover
/// its subject). Same rule as [`RoleAccess`] (reach × assignment scope, union over roles); a member
/// whose every overlap is empty is left out. Ordered by membership id.
pub async fn permission_holders(
    tx: &mut TenantTx,
    permission: Permission,
) -> Result<Vec<(Principal, Grants)>, AppError> {
    let tenant = tx.tenant();
    let rows = grant_rows(tx, None, Some(permission.code())).await?;
    let mut holders: Vec<(Principal, Vec<DataScope>)> = Vec::new();
    for row in rows {
        let Some(scope) = row.effective() else {
            continue;
        };
        match holders.last_mut() {
            Some((principal, scopes)) if principal.membership_id == row.membership_id => {
                scopes.push(scope);
            }
            _ => holders.push((
                Principal {
                    tenant,
                    user_id: kernel::UserId::from_uuid(row.user_id),
                    membership_id: row.membership_id,
                },
                vec![scope],
            )),
        }
    }
    Ok(holders
        .into_iter()
        .map(|(principal, scopes)| (principal, Grants::new(scopes)))
        .collect())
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
