//! Role pools (card T-0148): work offered to everyone holding a role (a task waiting in the pool of
//! "payroll officer" until someone takes it). Read inside the caller's tenant transaction; no
//! permission check (the caller decides who may see the result). Suspended members never count.

use std::collections::{HashMap, HashSet};

use db::TenantTx;
use kernel::AppError;
use sqlx::Row;
use uuid::Uuid;

use crate::query_failed;

/// A role as a pool shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleName {
    pub id: Uuid,
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
}

/// The ACTIVE memberships holding role `role_id` (any scope), by id.
pub async fn members(tx: &mut TenantTx, role_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT DISTINCT m.id FROM membership_roles mr \
         JOIN roles r ON r.tenant_id = mr.tenant_id AND r.code = mr.role_code \
         JOIN user_memberships m ON m.tenant_id = mr.tenant_id AND m.id = mr.membership_id \
         WHERE mr.tenant_id = $1 AND r.id = $2 AND m.status = 'active' ORDER BY m.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(role_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read role pool members"))
}

/// The roles `membership_id` holds (any scope); empty for a suspended member.
pub async fn roles_of(tx: &mut TenantTx, membership_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT DISTINCT r.id FROM membership_roles mr \
         JOIN roles r ON r.tenant_id = mr.tenant_id AND r.code = mr.role_code \
         JOIN user_memberships m ON m.tenant_id = mr.tenant_id AND m.id = mr.membership_id \
         WHERE mr.tenant_id = $1 AND mr.membership_id = $2 AND m.status = 'active' \
         ORDER BY r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read roles of membership"))
}

/// The names of `ids` (unknown ids are left out).
pub async fn names(tx: &mut TenantTx, ids: &[Uuid]) -> Result<HashMap<Uuid, RoleName>, AppError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        "SELECT id, code, name_ar, name_en FROM roles WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read role names"))?;
    let mut out = HashMap::new();
    for row in &rows {
        let role = RoleName {
            id: row.try_get("id").map_err(query_failed("read role name"))?,
            code: row
                .try_get("code")
                .map_err(query_failed("read role name"))?,
            name_ar: row
                .try_get("name_ar")
                .map_err(query_failed("read role name"))?,
            name_en: row
                .try_get("name_en")
                .map_err(query_failed("read role name"))?,
        };
        out.insert(role.id, role);
    }
    Ok(out)
}

/// Every role of this tenant (pool choices), by Arabic name.
pub async fn all(tx: &mut TenantTx) -> Result<Vec<RoleName>, AppError> {
    let rows: Vec<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT id, code, name_ar, name_en FROM roles WHERE tenant_id = $1 ORDER BY name_ar, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list roles"))?;
    Ok(rows
        .into_iter()
        .map(|(id, code, name_ar, name_en)| RoleName {
            id,
            code,
            name_ar,
            name_en,
        })
        .collect())
}

/// Those of `membership_ids` that are ACTIVE members of this tenant.
pub async fn active_members(
    tx: &mut TenantTx,
    membership_ids: &[Uuid],
) -> Result<HashSet<Uuid>, AppError> {
    let active: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM user_memberships WHERE tenant_id = $1 AND id = ANY($2) AND status = 'active'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("check memberships"))?;
    Ok(active.into_iter().collect())
}

/// Whether `membership_id` is an ACTIVE member of this tenant.
pub async fn is_active_member(tx: &mut TenantTx, membership_id: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM user_memberships WHERE tenant_id = $1 AND id = $2 AND status = 'active')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check membership"))
}
