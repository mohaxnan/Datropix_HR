//! The users of a company = its memberships with their roles (for the users screen, T-0096).
//!
//! Names and e-mail addresses live in the global identity (`users`), which the runtime role cannot
//! read; the identity crate adds them (T-0093/T-0096). This list holds ids, status and roles only.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use db::Database;
use kernel::{AppError, EmployeeRef, PageInfo, PageRequest, Timestamp};
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use crate::roles::{RoleAssignment, to_assignment};
use crate::{Caller, USER_READ, cursor, query_failed};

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
