//! Roles, the permission catalog and role assignments (spec platform-core §2, §4 "Roles &
//! permissions matrix", §10; T-0040 AC-I1).
//!
//! Rules of a role change:
//! - the caller needs `platform.role.assign` over the whole company (scope ALL);
//! - nobody grants (or removes) more than they hold: every permission of the role must be held by
//!   the caller under a scope that covers the assignment's scope ([`DataScope::covers_grant`]);
//! - the OWNER role exists only at scope ALL (400 `OWNER_REQUIRES_ALL` otherwise) and is assigned
//!   and removed only by an OWNER at scope ALL;
//! - the last OWNER (scope ALL) assignment of an active membership cannot be removed (the company
//!   would be locked out);
//! - every change writes its audit row AND a security alert in the same transaction;
//! - every REFUSED change (403 for a missing permission / owner-only / escalation, 409 LAST_OWNER)
//!   writes a `security_alert.role_assignment.denied` row (reason code, outcome `denied`) in its
//!   own transaction, which commits although the request fails (T-0107). Validation errors (400)
//!   and unknown targets (404) are not security events and are not recorded.
//!
//! "Grant ≤ own" is checked when a role is handed out. When a role's permission set GROWS later
//! (T-0107 / review S4 of #196), existing holders gain the new codes without a new check. Today
//! only [`sync_system_roles`] changes a role's permissions (a release, not a user). The custom-role
//! editor (later card) must apply the same rule to the edit itself: the editor holds every added
//! code at scope ALL, and the edit is audited with a security alert like an assignment.
//!
//! Default roles are rows like any other (`is_system = true`); [`sync_system_roles`] creates them
//! for a tenant and aligns their permissions with the [`Registry`].

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use db::{Database, DbError, TenantTx};
use kernel::{AppError, EmployeeRef, ErrorCode, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::check::{held_scopes, holds_role_company_wide, read_scope};
use crate::{
    AccessAction, AccessChange, AccessDenial, AccessDenied, Caller, ChangeLog, DataScope,
    DefaultRole, DenialReason, GrantReach, Principal, ROLE_ASSIGN, ROLE_READ, Registry, ScopeKind,
    catalog, field_error, query_failed,
};

/// One entry of the permission catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PermissionView {
    /// `module.resource.action`.
    pub code: String,
    pub module: String,
    /// English description; the UI shows a translated label by code.
    pub description: String,
    /// Tree group of the roles screen.
    pub group: String,
    /// A grant of it takes a reach (SELF / TEAM / ASSIGNED).
    pub scoped: bool,
    pub sensitive: bool,
    /// Codes it needs to be useful (shown, not enforced).
    pub requires: Vec<String>,
}

/// One grant of a role.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RoleGrant {
    #[cfg_attr(
        feature = "openapi",
        schema(pattern = r"^[a-z][a-z0-9_]*\.[a-z][a-z0-9_]*\.[a-z][a-z0-9_]*$")
    )]
    pub code: String,
    pub reach: GrantReach,
}

/// A role of the company with the permission codes it grants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RoleView {
    pub id: Uuid,
    /// Stable code, e.g. `owner`, `hr_admin`.
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub description_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub description_en: Option<String>,
    /// A default role (cannot be deleted or renamed).
    pub is_system: bool,
    /// A default role whose grants the company changed.
    pub customized: bool,
    /// Grows by one on every grants change; sent back as `expected_version`.
    pub version: i32,
    /// Users (memberships, any status) holding the role.
    pub user_count: i64,
    /// Sorted permission codes.
    pub permissions: Vec<String>,
    /// Sorted by code.
    pub grants: Vec<RoleGrant>,
    /// Codes added to the system after the grants were last saved, and not granted.
    pub new_codes: Vec<String>,
    pub created_at: Timestamp,
    /// Who created the role; null for the default roles and roles made before T-0145.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub created_by_membership_id: Option<Uuid>,
    /// The creator's employee record (T-0140; filled by the api from the people module).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub created_by: Option<EmployeeRef>,
}

/// Assign a role to a membership.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RoleAssignmentInput {
    /// Code of one of the company's roles.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[a-z][a-z0-9_.]{0,62}$"))]
    pub role_code: String,
    /// The data the role applies to (ORG_UNIT = the unit and every unit below it).
    pub scope: ScopeKind,
    /// Required when `scope` is LEGAL_ENTITY, otherwise omitted or null.
    pub legal_entity_id: Option<Uuid>,
    /// Required when `scope` is ORG_UNIT, otherwise omitted or null.
    pub org_unit_id: Option<Uuid>,
}

/// One role held by a membership.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RoleAssignment {
    pub id: Uuid,
    pub membership_id: Uuid,
    pub role_code: String,
    pub scope: ScopeKind,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub legal_entity_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
    pub created_at: Timestamp,
}

impl RoleAssignment {
    pub fn data_scope(&self) -> Option<DataScope> {
        DataScope::from_parts(self.scope, self.legal_entity_id, self.org_unit_id)
    }

    /// The audited values (ids and codes only, no personal data).
    fn snapshot(&self) -> serde_json::Value {
        json!({
            "membership_id": self.membership_id,
            "role_code": self.role_code,
            "scope": self.scope.db_value(),
            "legal_entity_id": self.legal_entity_id,
            "org_unit_id": self.org_unit_id,
        })
    }
}

/// The permission catalog (every registered code). Needs `platform.role.read`.
pub async fn list_permissions(
    database: &Database,
    caller: &Caller<'_>,
    registry: &Registry,
) -> Result<Vec<PermissionView>, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, ROLE_READ).await?;
    tx.commit().await?;
    let mut permissions: Vec<PermissionView> = registry
        .catalog_rows()
        .into_iter()
        .map(|(code, module, description)| {
            let meta = catalog::meta(code);
            PermissionView {
                code: code.to_owned(),
                module: module.to_owned(),
                description: description.to_owned(),
                group: catalog::group(code).to_owned(),
                scoped: meta.scoped,
                sensitive: meta.sensitive,
                requires: meta.requires.iter().map(|c| (*c).to_owned()).collect(),
            }
        })
        .collect();
    permissions.sort_by(|a, b| a.code.cmp(&b.code));
    Ok(permissions)
}

/// The company's roles: default roles first (in spec order), then the others by code. Needs
/// `platform.role.read`.
pub async fn list_roles(
    database: &Database,
    caller: &Caller<'_>,
    registry: &Registry,
) -> Result<Vec<RoleView>, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, ROLE_READ).await?;
    let roles = load_roles(&mut tx, registry, None).await?;
    tx.commit().await?;
    Ok(roles)
}

/// One role by code. Needs `platform.role.read`; 404 unknown.
pub async fn get_role(
    database: &Database,
    caller: &Caller<'_>,
    registry: &Registry,
    code: &str,
) -> Result<RoleView, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, ROLE_READ).await?;
    if !is_role_code(code) {
        return Err(AppError::not_found());
    }
    let role = load_roles(&mut tx, registry, Some(code))
        .await?
        .pop()
        .ok_or_else(AppError::not_found)?;
    tx.commit().await?;
    Ok(role)
}

/// The roles of the transaction's tenant (or one), sorted: default roles in spec order, then by code.
pub(crate) async fn load_roles(
    tx: &mut TenantTx,
    registry: &Registry,
    only: Option<&str>,
) -> Result<Vec<RoleView>, AppError> {
    let rows = sqlx::query(
        "SELECT r.id, r.code, r.name_ar, r.name_en, r.description_ar, r.description_en, r.is_system, \
           r.customized, r.version, r.reviewed_codes, r.created_at, r.created_by_membership_id, \
           (SELECT count(*) FROM membership_roles mr WHERE mr.tenant_id = r.tenant_id AND mr.role_code = r.code) \
             AS user_count, \
           COALESCE(array_agg(rp.permission_code ORDER BY rp.permission_code) \
                    FILTER (WHERE rp.permission_code IS NOT NULL), '{}') AS permissions, \
           COALESCE(array_agg(rp.reach ORDER BY rp.permission_code) \
                    FILTER (WHERE rp.permission_code IS NOT NULL), '{}') AS reaches \
         FROM roles r \
         LEFT JOIN role_permissions rp ON rp.tenant_id = r.tenant_id AND rp.role_id = r.id \
         WHERE r.tenant_id = $1 AND ($2::text IS NULL OR r.code = $2) GROUP BY r.id ORDER BY r.code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(only)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list roles"))?;
    let mut roles = rows
        .iter()
        .map(|row| {
            let permissions: Vec<String> = row.try_get("permissions")?;
            let reaches: Vec<String> = row.try_get("reaches")?;
            let grants = permissions
                .iter()
                .zip(&reaches)
                .map(|(code, reach)| {
                    Ok(RoleGrant {
                        code: code.clone(),
                        reach: GrantReach::from_db(reach)
                            .ok_or_else(|| sqlx::Error::Decode("unknown grant reach".into()))?,
                    })
                })
                .collect::<Result<Vec<_>, sqlx::Error>>()?;
            let reviewed: Option<Vec<String>> = row.try_get("reviewed_codes")?;
            let new_codes = match reviewed {
                Some(reviewed) => registry
                    .catalog_rows()
                    .into_iter()
                    .map(|(code, _, _)| code)
                    .filter(|code| {
                        !reviewed.iter().any(|r| r.as_str() == *code)
                            && !permissions.iter().any(|p| p.as_str() == *code)
                    })
                    .map(str::to_owned)
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
                None => Vec::new(),
            };
            Ok(RoleView {
                id: row.try_get("id")?,
                code: row.try_get("code")?,
                name_ar: row.try_get("name_ar")?,
                name_en: row.try_get("name_en")?,
                description_ar: row.try_get("description_ar")?,
                description_en: row.try_get("description_en")?,
                is_system: row.try_get("is_system")?,
                customized: row.try_get("customized")?,
                version: row.try_get("version")?,
                user_count: row.try_get("user_count")?,
                permissions,
                grants,
                new_codes,
                created_at: Timestamp::from(row.try_get::<DateTime<Utc>, _>("created_at")?),
                created_by_membership_id: row.try_get("created_by_membership_id")?,
                created_by: None,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("read role"))?;
    roles.sort_by_key(|role| {
        (
            DefaultRole::from_code(&role.code).map_or(DefaultRole::ALL.len(), |d| d as usize),
            role.code.clone(),
        )
    });
    Ok(roles)
}

/// Assigns a role to a membership of the caller's company. Needs `platform.role.assign` and the
/// escalation rules of this module. Audited (`access.role_assignment.create`) with a security alert.
pub async fn assign_role(
    database: &Database,
    caller: &Caller<'_>,
    log: &dyn ChangeLog,
    membership_id: Uuid,
    input: &RoleAssignmentInput,
) -> Result<RoleAssignment, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    let denial = |reason, scope| AccessDenial {
        attempted: AccessAction::AssignmentCreate,
        reason,
        membership_id,
        target: denial_target(&input.role_code, scope),
    };
    if let Err(error) = caller.require(&mut tx, ROLE_ASSIGN).await {
        if error.code != ErrorCode::Forbidden {
            return Err(error);
        }
        drop(tx);
        let scope = DataScope::from_parts(input.scope, input.legal_entity_id, input.org_unit_id);
        let denial = denial(DenialReason::MissingPermission, scope);
        return Err(refuse(database, caller, log, denial, error).await);
    }
    let scope = validate_assignment(input)?;
    if !membership_exists(&mut tx, membership_id).await? {
        return Err(AppError::not_found());
    }
    let role = find_role(&mut tx, &input.role_code)
        .await?
        .ok_or_else(|| AppError::validation(vec![field_error("role_code", "UNKNOWN_ROLE")]))?;
    if let Some(reason) = grant_denial(&mut tx, &caller.principal, &role, scope).await? {
        drop(tx);
        let denial = denial(reason, Some(scope));
        return Err(refuse(database, caller, log, denial, AccessDenied.into()).await);
    }
    let row = sqlx::query(
        "INSERT INTO membership_roles (tenant_id, membership_id, role_code, role_id, scope, \
         scope_legal_entity_id, scope_org_unit_id) VALUES ($1, $2, $3, $4, $5, $6, $7) \
         RETURNING id, membership_id, role_code, scope, scope_legal_entity_id, scope_org_unit_id, created_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .bind(&role.code)
    .bind(role.id)
    .bind(scope.kind().db_value())
    .bind(scope.legal_entity_id())
    .bind(scope.org_unit_id())
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| assignment_write_failed(error, scope))?;
    crate::request_cache::clear();
    let assignment = to_assignment(&row).map_err(query_failed("read role assignment"))?;
    log.record(
        &mut tx,
        AccessChange {
            action: AccessAction::AssignmentCreate,
            entity_id: Some(assignment.id),
            before: None,
            after: Some(assignment.snapshot()),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(assignment)
}

/// Removes a role from a membership. Same rules as [`assign_role`]; the last OWNER cannot be
/// removed (409 `LAST_OWNER`). Audited (`access.role_assignment.delete`) with a security alert.
pub async fn unassign_role(
    database: &Database,
    caller: &Caller<'_>,
    log: &dyn ChangeLog,
    membership_id: Uuid,
    role_code: &str,
) -> Result<(), AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    let denial = |reason, scope| AccessDenial {
        attempted: AccessAction::AssignmentDelete,
        reason,
        membership_id,
        target: denial_target(role_code, scope),
    };
    if let Err(error) = caller.require(&mut tx, ROLE_ASSIGN).await {
        if error.code != ErrorCode::Forbidden {
            return Err(error);
        }
        drop(tx);
        let denial = denial(DenialReason::MissingPermission, None);
        return Err(refuse(database, caller, log, denial, error).await);
    }
    if !is_role_code(role_code) {
        return Err(AppError::not_found());
    }
    let owner = DefaultRole::Owner.code();
    if role_code == owner {
        // Before reading anything: two concurrent removals must not both see "one owner left".
        lock_owner_set(&mut tx).await?;
    }
    let row = sqlx::query(
        "SELECT id, membership_id, role_code, scope, scope_legal_entity_id, scope_org_unit_id, created_at \
         FROM membership_roles WHERE tenant_id = $1 AND membership_id = $2 AND role_code = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .bind(role_code)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find role assignment"))?
    .ok_or_else(AppError::not_found)?;
    let assignment = to_assignment(&row).map_err(query_failed("read role assignment"))?;
    let scope = assignment.data_scope().ok_or_else(|| {
        tracing::error!("stored role assignment scope does not fit");
        AppError::internal()
    })?;
    let role = find_role(&mut tx, role_code).await?.ok_or_else(|| {
        tracing::error!("role assignment names a missing role");
        AppError::internal()
    })?;
    if let Some(reason) = grant_denial(&mut tx, &caller.principal, &role, scope).await? {
        drop(tx);
        let denial = denial(reason, Some(scope));
        return Err(refuse(database, caller, log, denial, AccessDenied.into()).await);
    }
    // Only a company-wide owner counts; removing a (legacy) narrower owner row never locks out.
    if role_code == owner
        && assignment.scope == ScopeKind::All
        && active_owners_except(&mut tx, assignment.id).await? == 0
    {
        drop(tx);
        let error = AppError {
            code: ErrorCode::Conflict,
            message: "The company must keep at least one active owner.".to_owned(),
            details: vec![field_error("role_code", "LAST_OWNER")],
        };
        let denial = denial(DenialReason::LastOwner, Some(scope));
        return Err(refuse(database, caller, log, denial, error).await);
    }
    let deleted = sqlx::query("DELETE FROM membership_roles WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(assignment.id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete role assignment"))?;
    crate::request_cache::clear();
    if deleted.rows_affected() == 0 {
        // Removed concurrently by another request.
        return Err(AppError::not_found());
    }
    log.record(
        &mut tx,
        AccessChange {
            action: AccessAction::AssignmentDelete,
            entity_id: Some(assignment.id),
            before: Some(assignment.snapshot()),
            after: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The new scope of an assignment (T-0145 `PUT /v1/access/users/{id}/roles/{code}`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AssignmentScopeInput {
    pub scope: ScopeKind,
    /// Required when `scope` is LEGAL_ENTITY, otherwise omitted or null.
    pub legal_entity_id: Option<Uuid>,
    /// Required when `scope` is ORG_UNIT, otherwise omitted or null.
    pub org_unit_id: Option<Uuid>,
}

/// Changes the scope of a role a membership holds, in place (one UPDATE: the assignment keeps its
/// id and there is no moment without the role). Same rules as [`assign_role`] and
/// [`unassign_role`] together: the caller may grant the role at BOTH the old and the new scope; an
/// owner stays at ALL. Audited (`access.role_assignment.update`, before/after) with a security alert.
pub async fn change_scope(
    database: &Database,
    caller: &Caller<'_>,
    log: &dyn ChangeLog,
    membership_id: Uuid,
    role_code: &str,
    input: &AssignmentScopeInput,
) -> Result<RoleAssignment, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    let denial = |reason, scope| AccessDenial {
        attempted: AccessAction::AssignmentUpdate,
        reason,
        membership_id,
        target: denial_target(role_code, scope),
    };
    if let Err(error) = caller.require(&mut tx, ROLE_ASSIGN).await {
        if error.code != ErrorCode::Forbidden {
            return Err(error);
        }
        drop(tx);
        let denial = denial(DenialReason::MissingPermission, None);
        return Err(refuse(database, caller, log, denial, error).await);
    }
    if !is_role_code(role_code) {
        return Err(AppError::not_found());
    }
    let new_scope = validate_assignment(&RoleAssignmentInput {
        role_code: role_code.to_owned(),
        scope: input.scope,
        legal_entity_id: input.legal_entity_id,
        org_unit_id: input.org_unit_id,
    })?;
    let row = sqlx::query(
        "SELECT id, membership_id, role_code, scope, scope_legal_entity_id, scope_org_unit_id, created_at \
         FROM membership_roles WHERE tenant_id = $1 AND membership_id = $2 AND role_code = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .bind(role_code)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find role assignment"))?
    .ok_or_else(AppError::not_found)?;
    let before = to_assignment(&row).map_err(query_failed("read role assignment"))?;
    let old_scope = before.data_scope().ok_or_else(|| {
        tracing::error!("stored role assignment scope does not fit");
        AppError::internal()
    })?;
    let role = find_role(&mut tx, role_code).await?.ok_or_else(|| {
        tracing::error!("role assignment names a missing role");
        AppError::internal()
    })?;
    for scope in [old_scope, new_scope] {
        if let Some(reason) = grant_denial(&mut tx, &caller.principal, &role, scope).await? {
            drop(tx);
            let denial = denial(reason, Some(new_scope));
            return Err(refuse(database, caller, log, denial, AccessDenied.into()).await);
        }
    }
    let row = sqlx::query(
        "UPDATE membership_roles SET scope = $3, scope_legal_entity_id = $4, scope_org_unit_id = $5 \
         WHERE tenant_id = $1 AND id = $2 \
         RETURNING id, membership_id, role_code, scope, scope_legal_entity_id, scope_org_unit_id, created_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(before.id)
    .bind(new_scope.kind().db_value())
    .bind(new_scope.legal_entity_id())
    .bind(new_scope.org_unit_id())
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| assignment_write_failed(error, new_scope))?
    .ok_or_else(AppError::not_found)?;
    crate::request_cache::clear();
    let after = to_assignment(&row).map_err(query_failed("read role assignment"))?;
    log.record(
        &mut tx,
        AccessChange {
            action: AccessAction::AssignmentUpdate,
            entity_id: Some(after.id),
            before: Some(before.snapshot()),
            after: Some(after.snapshot()),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Serializes every change that can reduce the tenant's set of active owners (removing the owner
/// role here; deactivating a membership in T-0096 must call it too), until the transaction ends.
/// A transaction-level advisory lock keyed by tenant: row locks (`FOR UPDATE`) are not available,
/// the runtime role has no UPDATE privilege on `membership_roles`.
pub async fn lock_owner_set(tx: &mut TenantTx) -> Result<(), AppError> {
    let key = format!("access.owner_set.{}", tx.tenant().tenant_id.as_uuid());
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(key)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock owner set"))?;
    Ok(())
}

/// SQL condition over the owner membership `m`: its person has an exit case under way (DRAFT or
/// IN_PROGRESS, T-0152), or left with a COMPLETED one and was not hired again (T-0290 S-H). Such an owner is leaving and does not keep the company owned (security
/// review s596-1): two owners cannot confirm each other out, nor remove each other's owner role.
macro_rules! leaving_owner {
    () => {
        "EXISTS (SELECT 1 FROM employees e \
         JOIN exit_cases ec ON ec.tenant_id = e.tenant_id AND ec.employee_id = e.id \
         WHERE e.tenant_id = m.tenant_id AND e.membership_id = m.id \
           AND (ec.status IN ('DRAFT', 'IN_PROGRESS') \
             OR (ec.status = 'COMPLETED' AND ec.last_working_day >= e.hire_date)))"
    };
}

/// Active memberships holding the owner role over the whole company (scope ALL), not counting
/// assignment `except` nor owners who are leaving (fresh snapshot: call after [`lock_owner_set`]).
async fn active_owners_except(tx: &mut TenantTx, except: Uuid) -> Result<i64, AppError> {
    sqlx::query_scalar(concat!(
        "SELECT count(*) FROM membership_roles mr \
         JOIN user_memberships m ON m.tenant_id = mr.tenant_id AND m.id = mr.membership_id \
         WHERE mr.tenant_id = $1 AND mr.role_code = $2 AND mr.scope = 'ALL' \
           AND m.status = 'active' AND mr.id <> $3 AND NOT ",
        leaving_owner!(),
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(DefaultRole::Owner.code())
    .bind(except)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count owners"))
}

/// True when `membership_id` holds the owner role over the whole company and no other active
/// membership that is not itself leaving (see `leaving_owner!`) does (T-0152 R11: such a person
/// cannot be let go before another holds it). Call [`lock_owner_set`] first when the answer guards
/// a change.
pub async fn is_only_active_owner(
    tx: &mut TenantTx,
    membership_id: Uuid,
) -> Result<bool, AppError> {
    let (his, others): (bool, bool) = sqlx::query_as(concat!(
        "SELECT coalesce(bool_or(mr.membership_id = $3), false), \
                coalesce(bool_or(mr.membership_id <> $3 AND NOT ",
        leaving_owner!(),
        "), false) \
         FROM membership_roles mr \
         JOIN user_memberships m ON m.tenant_id = mr.tenant_id AND m.id = mr.membership_id \
         WHERE mr.tenant_id = $1 AND mr.role_code = $2 AND mr.scope = 'ALL' AND m.status = 'active'",
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(DefaultRole::Owner.code())
    .bind(membership_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count owners"))?;
    Ok(his && !others)
}

/// A role row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleRef {
    pub id: Uuid,
    pub code: String,
}

/// T-0040 AC-I1 for every path that hands out a role (assignment here, invites in identity): fails
/// with 403 unless `principal` may grant `role` with `scope`:
/// - OWNER only by an OWNER;
/// - every permission of the role held by `principal` under a scope covering `scope`.
pub async fn ensure_can_grant(
    tx: &mut TenantTx,
    principal: &Principal,
    role: &RoleRef,
    scope: DataScope,
) -> Result<(), AppError> {
    match grant_denial(tx, principal, role, scope).await? {
        None => Ok(()),
        Some(_) => Err(AccessDenied.into()),
    }
}

/// [`ensure_can_grant`] with the reason of a refusal (`None` = allowed).
pub(crate) async fn grant_denial(
    tx: &mut TenantTx,
    principal: &Principal,
    role: &RoleRef,
    scope: DataScope,
) -> Result<Option<DenialReason>, AppError> {
    if role.code == DefaultRole::Owner.code()
        && !holds_role_company_wide(tx, principal, DefaultRole::Owner.code()).await?
    {
        tracing::info!("access denied: only an owner grants the owner role");
        return Ok(Some(DenialReason::OwnerOnly));
    }
    let needed: Vec<String> = sqlx::query_scalar(
        "SELECT permission_code FROM role_permissions WHERE tenant_id = $1 AND role_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(role.id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read role permissions"))?;
    let held = held_scopes(tx, principal, None).await?;
    let missing = needed.iter().any(|code| {
        !held
            .iter()
            .any(|(held_code, held_scope)| held_code == code && held_scope.covers_grant(scope))
    });
    if missing {
        tracing::info!("access denied: the role grants more than the caller holds");
        return Ok(Some(DenialReason::ExceedsHeld));
    }
    Ok(None)
}

/// Records a refused role assignment change in a fresh transaction (the request's transaction is
/// already rolled back) and returns `error`, the answer of the request. A failed alert write is
/// logged and does not change the answer: the change stays refused.
pub(crate) async fn refuse(
    database: &Database,
    caller: &Caller<'_>,
    log: &dyn ChangeLog,
    denial: AccessDenial,
    error: AppError,
) -> AppError {
    let reason = denial.reason.code();
    let written = async {
        let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
        log.record_denial(&mut tx, denial).await?;
        tx.commit().await?;
        Ok::<(), AppError>(())
    }
    .await;
    if written.is_err() {
        tracing::error!(reason, "could not record a refused role change");
    }
    error
}

/// The audited target of a refused change: ids and codes only. `role_code` is kept only when it is
/// a well-formed code (it may come straight from the request).
fn denial_target(role_code: &str, scope: Option<DataScope>) -> serde_json::Value {
    let mut target = serde_json::Map::new();
    if is_role_code(role_code) {
        target.insert("role_code".to_owned(), json!(role_code));
    }
    if let Some(scope) = scope {
        target.insert("scope".to_owned(), json!(scope.kind().db_value()));
        target.insert("legal_entity_id".to_owned(), json!(scope.legal_entity_id()));
        target.insert("org_unit_id".to_owned(), json!(scope.org_unit_id()));
    }
    serde_json::Value::Object(target)
}

/// The audited target of a refused role edit: the role code (when well-formed) and the permission
/// codes involved (registered codes only: the editor validates them first).
pub(crate) fn denial_target_role(role_code: &str, codes: &[String]) -> serde_json::Value {
    let mut target = serde_json::Map::new();
    if is_role_code(role_code) {
        target.insert("role_code".to_owned(), json!(role_code));
    }
    if !codes.is_empty() {
        target.insert("permission_codes".to_owned(), json!(codes));
    }
    serde_json::Value::Object(target)
}

/// Looks up a role of the transaction's tenant by code.
pub async fn find_role(tx: &mut TenantTx, code: &str) -> Result<Option<RoleRef>, AppError> {
    let row = sqlx::query("SELECT id, code FROM roles WHERE tenant_id = $1 AND code = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(code)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find role"))?;
    row.map(|row| {
        Ok(RoleRef {
            id: row.try_get("id")?,
            code: row.try_get("code")?,
        })
    })
    .transpose()
    .map_err(query_failed("read role"))
}

/// Creates the default roles of the transaction's tenant if missing and aligns their permissions
/// with `registry` (adds new codes, removes codes no longer granted by default). Every change is
/// recorded through `log` (`access.system_role.sync`). Idempotent. Called when a tenant is created
/// (T-0099) and when a release changes the defaults.
///
/// Every registered code must already be in the global `permissions` catalog (a migration), or
/// this fails on the foreign key.
pub async fn sync_system_roles(
    tx: &mut TenantTx,
    registry: &Registry,
    log: &dyn ChangeLog,
) -> Result<(), AppError> {
    let tenant_id = *tx.tenant().tenant_id.as_uuid();
    for role in DefaultRole::ALL {
        let created: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO roles (tenant_id, code, name_ar, name_en, is_system) VALUES ($1, $2, $3, $4, true) \
             ON CONFLICT (tenant_id, code) DO NOTHING RETURNING id",
        )
        .bind(tenant_id)
        .bind(role.code())
        .bind(role.name_ar())
        .bind(role.name_en())
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("create default role"))?;
        let row = sqlx::query(
            "SELECT id, is_system, customized FROM roles WHERE tenant_id = $1 AND code = $2",
        )
        .bind(tenant_id)
        .bind(role.code())
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("find default role"))?;
        let role_id: Uuid = row.try_get("id").map_err(query_failed("read role"))?;
        let is_system: bool = row
            .try_get("is_system")
            .map_err(query_failed("read role"))?;
        let customized: bool = row
            .try_get("customized")
            .map_err(query_failed("read role"))?;
        if !is_system {
            tracing::error!(
                role = role.code(),
                "a custom role uses the code of a default role"
            );
            return Err(AppError::internal());
        }
        // T-0145 D6: a default role the company tuned is never changed by a release; new codes
        // show up as "new" in the editor instead. The owner role is never customized.
        if customized && role != DefaultRole::Owner {
            continue;
        }
        let current: BTreeSet<String> = sqlx::query_scalar::<_, String>(
            "SELECT permission_code FROM role_permissions WHERE tenant_id = $1 AND role_id = $2",
        )
        .bind(tenant_id)
        .bind(role_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read role permissions"))?
        .into_iter()
        .collect();
        let desired: BTreeSet<String> = registry
            .defaults_of(role)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let add: Vec<String> = desired.difference(&current).cloned().collect();
        let remove: Vec<String> = current.difference(&desired).cloned().collect();
        if !add.is_empty() {
            sqlx::query(
                "INSERT INTO role_permissions (tenant_id, role_id, permission_code) \
                 SELECT $1, $2, code FROM unnest($3::text[]) AS code",
            )
            .bind(tenant_id)
            .bind(role_id)
            .bind(&add)
            .execute(&mut **tx)
            .await
            .map_err(query_failed("grant default permissions"))?;
            crate::request_cache::clear();
        }
        if !remove.is_empty() {
            sqlx::query(
                "DELETE FROM role_permissions WHERE tenant_id = $1 AND role_id = $2 \
                 AND permission_code = ANY($3::text[])",
            )
            .bind(tenant_id)
            .bind(role_id)
            .bind(&remove)
            .execute(&mut **tx)
            .await
            .map_err(query_failed("revoke default permissions"))?;
            crate::request_cache::clear();
        }
        if created.is_some() || !add.is_empty() || !remove.is_empty() {
            log.record(
                tx,
                AccessChange {
                    action: AccessAction::SystemRoleSync,
                    entity_id: Some(role_id),
                    before: created
                        .is_none()
                        .then(|| json!({"code": role.code(), "permissions": current})),
                    after: Some(json!({"code": role.code(), "permissions": desired})),
                },
            )
            .await?;
        }
    }
    Ok(())
}

async fn membership_exists(tx: &mut TenantTx, membership_id: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM user_memberships WHERE tenant_id = $1 AND id = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find membership"))
}

pub(crate) fn validate_assignment(input: &RoleAssignmentInput) -> Result<DataScope, AppError> {
    let mut errors = Vec::new();
    if !is_role_code(&input.role_code) {
        errors.push(field_error("role_code", "INVALID_VALUE"));
    }
    match input.scope {
        ScopeKind::OrgUnit if input.org_unit_id.is_none() => {
            errors.push(field_error("org_unit_id", "REQUIRED"));
        }
        ScopeKind::LegalEntity if input.legal_entity_id.is_none() => {
            errors.push(field_error("legal_entity_id", "REQUIRED"));
        }
        _ => {}
    }
    // OWNER powers (role changes, security settings) are company-wide: a narrower OWNER would
    // count as an owner nowhere and could leave the company without one.
    if input.role_code == DefaultRole::Owner.code() && input.scope != ScopeKind::All {
        errors.push(field_error("scope", "OWNER_REQUIRES_ALL"));
    }
    if input.scope != ScopeKind::LegalEntity && input.legal_entity_id.is_some() {
        errors.push(field_error("legal_entity_id", "NOT_ALLOWED"));
    }
    if input.scope != ScopeKind::OrgUnit && input.org_unit_id.is_some() {
        errors.push(field_error("org_unit_id", "NOT_ALLOWED"));
    }
    if !errors.is_empty() {
        return Err(AppError::validation(errors));
    }
    DataScope::from_parts(input.scope, input.legal_entity_id, input.org_unit_id)
        .ok_or_else(|| AppError::validation(vec![field_error("scope", "INVALID_VALUE")]))
}

/// `^[a-z][a-z0-9_.]{0,62}$` (roles.code CHECK).
pub(crate) fn is_role_code(value: &str) -> bool {
    let mut bytes = value.bytes();
    value.len() <= 63
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
}

/// 23505: the membership already holds the role → 409. 23503 (legal entity / org unit of another
/// tenant or unknown) → 400 on the field of `scope`. Anything else → logged by SQLSTATE, 500.
fn assignment_write_failed(error: sqlx::Error, scope: DataScope) -> AppError {
    let error = DbError::from(error);
    match error.sqlstate().as_deref() {
        Some("23505") => AppError {
            code: ErrorCode::Conflict,
            message: "The user already has this role.".to_owned(),
            details: vec![field_error("role_code", "ALREADY_ASSIGNED")],
        },
        Some("23503") if scope.kind() == ScopeKind::OrgUnit => {
            AppError::validation(vec![field_error("org_unit_id", "UNKNOWN")])
        }
        Some("23503") => AppError::validation(vec![field_error("legal_entity_id", "UNKNOWN")]),
        sqlstate => {
            tracing::error!(
                sqlstate = sqlstate.unwrap_or("none"),
                "role assignment write failed"
            );
            AppError::from(error)
        }
    }
}

pub(crate) fn to_assignment(row: &sqlx::postgres::PgRow) -> Result<RoleAssignment, sqlx::Error> {
    let scope = read_scope(row)?;
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    Ok(RoleAssignment {
        id: row.try_get("id")?,
        membership_id: row.try_get("membership_id")?,
        role_code: row.try_get("role_code")?,
        scope: scope.kind(),
        legal_entity_id: scope.legal_entity_id(),
        org_unit_id: scope.org_unit_id(),
        created_at: Timestamp::from(created_at),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(scope: ScopeKind, legal_entity_id: Option<Uuid>) -> RoleAssignmentInput {
        RoleAssignmentInput {
            role_code: "hr_officer".to_owned(),
            scope,
            legal_entity_id,
            org_unit_id: None,
        }
    }

    #[test]
    fn assignment_validation() {
        let id = Uuid::now_v7();
        assert_eq!(
            validate_assignment(&input(ScopeKind::All, None)).unwrap(),
            DataScope::All
        );
        assert_eq!(
            validate_assignment(&input(ScopeKind::LegalEntity, Some(id))).unwrap(),
            DataScope::LegalEntity(id)
        );
        let codes = |input: RoleAssignmentInput| {
            validate_assignment(&input)
                .unwrap_err()
                .details
                .into_iter()
                .map(|detail| format!("{}:{}", detail.field, detail.code))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            codes(input(ScopeKind::LegalEntity, None)),
            ["legal_entity_id:REQUIRED"]
        );
        assert_eq!(
            codes(input(ScopeKind::Team, Some(id))),
            ["legal_entity_id:NOT_ALLOWED"]
        );
        assert_eq!(
            codes(input(ScopeKind::OrgUnit, None)),
            ["org_unit_id:REQUIRED"]
        );
        let unit = RoleAssignmentInput {
            org_unit_id: Some(id),
            ..input(ScopeKind::OrgUnit, None)
        };
        assert_eq!(validate_assignment(&unit).unwrap(), DataScope::OrgUnit(id));
        let mut bad = input(ScopeKind::All, None);
        bad.role_code = "Owner".to_owned();
        assert_eq!(codes(bad), ["role_code:INVALID_VALUE"]);
        let mut owner = input(ScopeKind::All, None);
        owner.role_code = "owner".to_owned();
        assert_eq!(validate_assignment(&owner).unwrap(), DataScope::All);
        for (scope, entity) in [
            (ScopeKind::LegalEntity, Some(id)),
            (ScopeKind::Team, None),
            (ScopeKind::OwnSelf, None),
        ] {
            let mut owner = input(scope, entity);
            owner.role_code = "owner".to_owned();
            assert_eq!(codes(owner), ["scope:OWNER_REQUIRES_ALL"]);
        }
    }

    #[test]
    fn role_codes() {
        assert!(is_role_code("owner"));
        assert!(is_role_code("custom.payroll_2"));
        assert!(!is_role_code(""));
        assert!(!is_role_code("1owner"));
        assert!(!is_role_code(&"a".repeat(64)));
    }
}
