//! The users of a company = its memberships with their roles (for the users screen, T-0096).
//!
//! Names and e-mail addresses live in the global identity (`users`), which the runtime role cannot
//! read; the identity crate adds them (T-0093/T-0096). This list holds ids, status and roles only.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use db::{Database, TenantTx};
use kernel::{AppError, EmployeeRef, ErrorCode, PageInfo, PageRequest, Timestamp};
use serde::Serialize;
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::roles::{
    RoleAssignment, find_role, grant_denial, is_only_active_owner, lock_owner_set, refuse,
    to_assignment,
};
use crate::{
    AccessAction, AccessChange, AccessDenial, AccessDenied, Caller, ChangeLog, DenialReason,
    ROLE_ASSIGN, USER_READ, cursor, field_error, query_failed,
};

/// Status of a membership in this company (deactivating a user changes only this, spec §13 G3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MembershipStatus {
    Active,
    Suspended,
}

/// One user of the company.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Member {
    pub membership_id: Uuid,
    pub user_id: Uuid,
    pub status: MembershipStatus,
    pub created_at: Timestamp,
    /// Roles held, sorted by role code.
    pub roles: Vec<RoleAssignment>,
    /// The employee record linked to this user (T-0140; filled by the api from the people module).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee: Option<EmployeeRef>,
}

/// A page of users (oldest membership first).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MemberPage {
    pub items: Vec<Member>,
    pub page: PageInfo,
}

/// Needs `platform.user.read` (scope ALL).
pub async fn list_members(
    database: &Database,
    caller: &Caller<'_>,
    page: &PageRequest,
) -> Result<MemberPage, AppError> {
    let after = page.cursor.as_deref().map(cursor::decode).transpose()?;
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, USER_READ).await?;
    let tenant_id = *tx.tenant().tenant_id.as_uuid();
    let rows = sqlx::query(
        "SELECT id, user_id, status, created_at FROM user_memberships WHERE tenant_id = $1 \
           AND ($2::timestamptz IS NULL OR (created_at, id) > ($2, $3)) \
         ORDER BY created_at, id LIMIT $4",
    )
    .bind(tenant_id)
    .bind(after.map(|(at, _)| at))
    .bind(after.map(|(_, id)| id))
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list memberships"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let has_more = rows.len() > limit;
    let mut members = rows
        .iter()
        .take(limit)
        .map(|row| {
            let status: String = row.try_get("status")?;
            let created_at: DateTime<Utc> = row.try_get("created_at")?;
            Ok(Member {
                membership_id: row.try_get("id")?,
                user_id: row.try_get("user_id")?,
                status: match status.as_str() {
                    "active" => MembershipStatus::Active,
                    "suspended" => MembershipStatus::Suspended,
                    _ => return Err(sqlx::Error::Decode("unknown membership status".into())),
                },
                created_at: Timestamp::from(created_at),
                roles: Vec::new(),
                employee: None,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("read membership"))?;

    let ids: Vec<Uuid> = members.iter().map(|member| member.membership_id).collect();
    let role_rows = sqlx::query(
        "SELECT id, membership_id, role_code, scope, scope_legal_entity_id, scope_org_unit_id, created_at \
         FROM membership_roles WHERE tenant_id = $1 AND membership_id = ANY($2) \
         ORDER BY membership_id, role_code",
    )
    .bind(tenant_id)
    .bind(&ids)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list role assignments"))?;
    tx.commit().await?;
    let mut by_member: HashMap<Uuid, Vec<RoleAssignment>> = HashMap::new();
    for row in &role_rows {
        let assignment = to_assignment(row).map_err(query_failed("read role assignment"))?;
        by_member
            .entry(assignment.membership_id)
            .or_default()
            .push(assignment);
    }
    for member in &mut members {
        member.roles = by_member.remove(&member.membership_id).unwrap_or_default();
    }

    let page = match members.last() {
        Some(last) if has_more => PageInfo::more(cursor::encode(
            last.created_at.as_datetime(),
            last.membership_id,
        ))
        .map_err(|_| {
            tracing::error!("membership cursor is not URL-safe");
            AppError::internal()
        })?,
        _ => PageInfo::last(),
    };
    Ok(MemberPage {
        items: members,
        page,
    })
}

/// Deactivates (`active = false`) or reactivates a membership of the caller's company (spec §4
/// "Users (invite, deactivate)", §13 G3; card T-0093 part 3). Only the membership changes: the
/// person's global account, password and MFA are never touched, and the person keeps every other
/// company. A deactivated membership opens no session; its live sessions in this company are
/// revoked in the same transaction (door `auth_revoke_membership_sessions`, migration 0088).
///
/// Rules (the same as removing roles, [`crate::roles::unassign_role`]):
/// - the caller needs `platform.role.assign` over the whole company;
/// - not one's own membership (409 `OWN_MEMBERSHIP`);
/// - grant ≤ own: the caller must be able to hand out every role the member holds, at its scope
///   (403; so an HR admin cannot switch off an owner);
/// - the last active owner cannot be deactivated (409 `LAST_OWNER`);
/// - a membership already in the asked status is answered as is (no change, no audit row).
///
/// Every change writes its audit row AND a security alert in the same transaction; a refused one
/// (403 / 409 last owner) writes a denial alert in its own transaction (T-0107).
pub async fn set_member_status(
    database: &Database,
    caller: &Caller<'_>,
    log: &dyn ChangeLog,
    membership_id: Uuid,
    active: bool,
) -> Result<MembershipStatus, AppError> {
    let attempted = if active {
        AccessAction::MembershipReactivate
    } else {
        AccessAction::MembershipDeactivate
    };
    let denial = |reason| AccessDenial {
        attempted,
        reason,
        membership_id,
        target: json!({ "active": active }),
    };
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    if let Err(error) = caller.require(&mut tx, ROLE_ASSIGN).await {
        if error.code != ErrorCode::Forbidden {
            return Err(error);
        }
        drop(tx);
        return Err(refuse(
            database,
            caller,
            log,
            denial(DenialReason::MissingPermission),
            error,
        )
        .await);
    }
    if membership_id == caller.principal.membership_id {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "You cannot change your own access.".to_owned(),
            details: vec![field_error("membership_id", "OWN_MEMBERSHIP")],
        });
    }
    // Before reading anything: two concurrent changes must not both see "another owner left".
    lock_owner_set(&mut tx).await?;
    let tenant_id = *tx.tenant().tenant_id.as_uuid();
    let status: String = sqlx::query_scalar(
        "SELECT status FROM user_memberships WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tenant_id)
    .bind(membership_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("lock membership"))?
    .ok_or_else(AppError::not_found)?;
    let before = status_of(&status)?;
    let after = if active {
        MembershipStatus::Active
    } else {
        MembershipStatus::Suspended
    };
    if before == after {
        return Ok(before);
    }

    let rows = sqlx::query(
        "SELECT id, membership_id, role_code, scope, scope_legal_entity_id, scope_org_unit_id, created_at \
         FROM membership_roles WHERE tenant_id = $1 AND membership_id = $2 ORDER BY role_code",
    )
    .bind(tenant_id)
    .bind(membership_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read role assignments"))?;
    for row in &rows {
        let assignment = to_assignment(row).map_err(query_failed("read role assignment"))?;
        let scope = assignment.data_scope().ok_or_else(|| {
            tracing::error!("stored role assignment scope does not fit");
            AppError::internal()
        })?;
        let role = find_role(&mut tx, &assignment.role_code)
            .await?
            .ok_or_else(|| {
                tracing::error!("role assignment names a missing role");
                AppError::internal()
            })?;
        if let Some(reason) = grant_denial(&mut tx, &caller.principal, &role, scope).await? {
            drop(tx);
            return Err(refuse(database, caller, log, denial(reason), AccessDenied.into()).await);
        }
    }
    if !active && is_only_active_owner(&mut tx, membership_id).await? {
        drop(tx);
        let error = AppError {
            code: ErrorCode::Conflict,
            message: "The company must keep at least one active owner.".to_owned(),
            details: vec![field_error("membership_id", "LAST_OWNER")],
        };
        return Err(refuse(
            database,
            caller,
            log,
            denial(DenialReason::LastOwner),
            error,
        )
        .await);
    }

    sqlx::query("UPDATE user_memberships SET status = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tenant_id)
        .bind(membership_id)
        .bind(after.db_value())
        .execute(&mut *tx)
        .await
        .map_err(query_failed("change membership status"))?;
    if !active {
        // Every live session of the person in THIS company ends now (the door acts only on an
        // inactive membership of the transaction's tenant), so a later reactivation cannot bring
        // an old session back.
        sqlx::query("SELECT auth_revoke_membership_sessions($1)")
            .bind(membership_id)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("revoke membership sessions"))?;
    }
    crate::request_cache::clear();
    log.record(
        &mut tx,
        AccessChange {
            action: attempted,
            entity_id: Some(membership_id),
            before: Some(json!({ "status": before.db_value() })),
            after: Some(json!({ "status": after.db_value() })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// T-0264: ends the access of a pre-hire person (his space was cancelled or his draft discarded), in
/// the caller's transaction; the owning module (people) has checked its own right. Only a
/// membership of kind `prehire` that is active changes: it is suspended and every live session of
/// it in this company ends now. Answers whether it changed. Never touches a member.
pub async fn end_prehire_access(tx: &mut TenantTx, membership_id: Uuid) -> Result<bool, AppError> {
    let changed = sqlx::query(
        "UPDATE user_memberships SET status = 'suspended' \
         WHERE tenant_id = $1 AND id = $2 AND kind = 'prehire' AND status = 'active'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("end pre-hire access"))?
    .rows_affected()
        > 0;
    if changed {
        sqlx::query("SELECT auth_revoke_membership_sessions($1)")
            .bind(membership_id)
            .execute(&mut **tx)
            .await
            .map_err(query_failed("revoke pre-hire sessions"))?;
        crate::request_cache::clear();
    }
    Ok(changed)
}

/// T-0264: the pre-hire person is hired. His membership becomes an ordinary one (`member`) with no
/// role: he sees nothing until somebody who may hand out roles gives him one. In the caller's
/// transaction; answers whether it changed (only a `prehire` membership does).
pub async fn prehire_to_member(tx: &mut TenantTx, membership_id: Uuid) -> Result<bool, AppError> {
    let changed = sqlx::query(
        "UPDATE user_memberships SET kind = 'member' WHERE tenant_id = $1 AND id = $2 AND kind = 'prehire'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("make pre-hire a member"))?
    .rows_affected()
        > 0;
    if changed {
        crate::request_cache::clear();
    }
    Ok(changed)
}

impl MembershipStatus {
    /// The `user_memberships.status` value.
    pub const fn db_value(self) -> &'static str {
        match self {
            MembershipStatus::Active => "active",
            MembershipStatus::Suspended => "suspended",
        }
    }
}

fn status_of(value: &str) -> Result<MembershipStatus, AppError> {
    match value {
        "active" => Ok(MembershipStatus::Active),
        "suspended" => Ok(MembershipStatus::Suspended),
        _ => {
            tracing::error!("unknown membership status");
            Err(AppError::internal())
        }
    }
}
