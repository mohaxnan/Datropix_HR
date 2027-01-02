//! `/v1/access/*`: the permission catalog, the company's roles, its users with their roles, and
//! role assignment (T-0094). Thin HTTP layer: every rule (permission first, escalation rules,
//! audit + security alert in the same transaction) lives in the `access` crate. Every endpoint
//! needs an authenticated caller (401) and a permission (403).

use access::editor::{
    Editor, RestoreDefaultsInput, RoleCreateInput, RoleGrantsChange, RoleGrantsInput,
    RoleUpdateInput,
};
use access::effective::{
    EffectivePermissionList, HoldersExport, PermissionHolder, PermissionHolderList,
};
use access::roles::{
    AssignmentScopeInput, PermissionView, RoleAssignment, RoleAssignmentInput, RoleView,
};
use std::collections::HashMap;

use access::users::MemberPage;
use access::{Caller, Principal};
use audit::{AccessChangeLog, Actor};
use axum::extract::State;
use axum::http::StatusCode;
use kernel::{EmployeeRef, PageRequest};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::tenancy::PageQuery;

fn caller(state: &AppState, principal: Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

/// The employee records behind `memberships` (T-0140): the access crate holds membership ids only
/// and may not read employees, so the composition root asks the people module. Called only after
/// the access service checked the caller's permission for the list.
async fn employees_of(
    state: &AppState,
    principal: &Principal,
    memberships: &[Uuid],
) -> Result<HashMap<Uuid, EmployeeRef>, ApiError> {
    if memberships.is_empty() {
        return Ok(HashMap::new());
    }
    let mut tx = state
        .database
        .begin_tenant(&principal.tenant)
        .await
        .map_err(kernel::AppError::from)?;
    let names = people::insights::refs_by_employee_or_membership(&mut tx, memberships).await?;
    tx.commit().await.map_err(kernel::AppError::from)?;
    Ok(names)
}

/// Fills `created_by` of `roles` (the caller may read roles).
async fn with_creators(
    state: &AppState,
    principal: &Principal,
    roles: &mut [RoleView],
) -> Result<(), ApiError> {
    let creators: Vec<Uuid> = roles
        .iter()
        .filter_map(|role| role.created_by_membership_id)
        .collect();
    let names = employees_of(state, principal, &creators).await?;
    for role in roles {
        role.created_by = role
            .created_by_membership_id
            .and_then(|id| names.get(&id).cloned());
    }
    Ok(())
}

/// Every permission code the API checks.
#[derive(Debug, Serialize, ToSchema)]
pub struct PermissionListResponse {
    /// Sorted by code.
    pub permissions: Vec<PermissionView>,
}

/// The company's roles.
#[derive(Debug, Serialize, ToSchema)]
pub struct RoleListResponse {
    /// Default roles first (owner, hr_admin, hr_officer, manager, employee), then others by code.
    pub roles: Vec<RoleView>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct MembershipPath {
    pub membership_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct MembershipRolePath {
    pub membership_id: Uuid,
    #[param(pattern = r"^[a-z][a-z0-9_.]{0,62}$")]
    pub role_code: String,
}

#[utoipa::path(
    get,
    path = "/v1/access/permissions",
    tag = "access",
    operation_id = "listPermissions",
    responses(
        (status = 200, description = "The permission catalog.", body = PermissionListResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_permissions(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<PermissionListResponse>, ApiError> {
    let permissions = access::roles::list_permissions(
        &state.database,
        &caller(&state, principal),
        &state.registry,
    )
    .await?;
    Ok(ApiJson(PermissionListResponse { permissions }))
}

#[utoipa::path(
    get,
    path = "/v1/access/roles",
    tag = "access",
    operation_id = "listRoles",
    responses(
        (status = 200, description = "The company's roles with their permissions.", body = RoleListResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_roles(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<RoleListResponse>, ApiError> {
    let mut roles =
        access::roles::list_roles(&state.database, &caller(&state, principal), &state.registry)
            .await?;
    with_creators(&state, &principal, &mut roles).await?;
    Ok(ApiJson(RoleListResponse { roles }))
}

#[utoipa::path(
    get,
    path = "/v1/access/users",
    tag = "access",
    operation_id = "listUsers",
    params(PageQuery),
    responses(
        (status = 200, description = "A page of the company's users (memberships) with their roles, oldest first.", body = MemberPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_users(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<MemberPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let mut members =
        access::users::list_members(&state.database, &caller(&state, principal), &page).await?;
    let ids: Vec<Uuid> = members.items.iter().map(|m| m.membership_id).collect();
    let names = employees_of(&state, &principal, &ids).await?;
    for member in &mut members.items {
        member.employee = names.get(&member.membership_id).cloned();
    }
    Ok(ApiJson(members))
}

#[utoipa::path(
    post,
    path = "/v1/access/users/{membership_id}/roles",
    tag = "access",
    operation_id = "assignRole",
    params(MembershipPath),
    request_body = RoleAssignmentInput,
    responses(
        (status = 201, description = "The new role assignment.", body = RoleAssignment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn assign_role(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<MembershipPath>,
    ApiJson(input): ApiJson<RoleAssignmentInput>,
) -> Result<(StatusCode, ApiJson<RoleAssignment>), ApiError> {
    let log = AccessChangeLog::new(Actor::from_principal(&principal), meta);
    let assignment = access::roles::assign_role(
        &state.database,
        &caller(&state, principal),
        &log,
        path.membership_id,
        &input,
    )
    .await?;
    Ok((StatusCode::CREATED, ApiJson(assignment)))
}

#[utoipa::path(
    delete,
    path = "/v1/access/users/{membership_id}/roles/{role_code}",
    tag = "access",
    operation_id = "unassignRole",
    params(MembershipRolePath),
    responses(
        (status = 204, description = "The role was removed."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn unassign_role(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<MembershipRolePath>,
) -> Result<StatusCode, ApiError> {
    let log = AccessChangeLog::new(Actor::from_principal(&principal), meta);
    access::roles::unassign_role(
        &state.database,
        &caller(&state, principal),
        &log,
        path.membership_id,
        &path.role_code,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- T-0145: role editor ---------------------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct RolePath {
    #[param(pattern = r"^[a-z][a-z0-9_.]{0,62}$")]
    pub role_code: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PermissionPath {
    #[param(pattern = r"^[a-z][a-z0-9_]*\.[a-z][a-z0-9_]*\.[a-z][a-z0-9_]*$")]
    pub code: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct HoldersQuery {
    /// Keep only users whose effective reach covers this employee.
    pub employee_id: Option<Uuid>,
}

/// Employees reached per permission of the role.
#[derive(Debug, Serialize, ToSchema)]
pub struct PreviewCount {
    pub code: String,
    /// Employees the permission would reach; null for a permission not about people.
    #[schema(required = true)]
    pub people: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AssignmentPreview {
    /// One entry per permission of the role, sorted by code.
    pub counts: Vec<PreviewCount>,
}

fn editor<'a>(state: &'a AppState, caller: &'a Caller<'a>, log: &'a AccessChangeLog) -> Editor<'a> {
    Editor {
        database: &state.database,
        caller,
        log,
        registry: &state.registry,
    }
}

#[utoipa::path(
    post,
    path = "/v1/access/roles",
    tag = "access",
    operation_id = "createRole",
    request_body = RoleCreateInput,
    responses(
        (status = 201, description = "The new role.", body = RoleView),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_role(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<RoleCreateInput>,
) -> Result<(StatusCode, ApiJson<RoleView>), ApiError> {
    let log = AccessChangeLog::new(Actor::from_principal(&principal), meta);
    let caller = caller(&state, principal);
    let mut role = access::editor::create_role(editor(&state, &caller, &log), &input).await?;
    with_creators(&state, &principal, std::slice::from_mut(&mut role)).await?;
    Ok((StatusCode::CREATED, ApiJson(role)))
}

#[utoipa::path(
    get,
    path = "/v1/access/roles/{role_code}",
    tag = "access",
    operation_id = "getRole",
    params(RolePath),
    responses(
        (status = 200, description = "The role.", body = RoleView),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_role(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<RolePath>,
) -> Result<ApiJson<RoleView>, ApiError> {
    let mut role = access::roles::get_role(
        &state.database,
        &caller(&state, principal),
        &state.registry,
        &path.role_code,
    )
    .await?;
    with_creators(&state, &principal, std::slice::from_mut(&mut role)).await?;
    Ok(ApiJson(role))
}

#[utoipa::path(
    patch,
    path = "/v1/access/roles/{role_code}",
    tag = "access",
    operation_id = "updateRole",
    params(RolePath),
    request_body = RoleUpdateInput,
    responses(
        (status = 200, description = "The changed role.", body = RoleView),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_role(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RolePath>,
    ApiJson(input): ApiJson<RoleUpdateInput>,
) -> Result<ApiJson<RoleView>, ApiError> {
    let log = AccessChangeLog::new(Actor::from_principal(&principal), meta);
    let caller = caller(&state, principal);
    let mut role =
        access::editor::update_role(editor(&state, &caller, &log), &path.role_code, &input).await?;
    with_creators(&state, &principal, std::slice::from_mut(&mut role)).await?;
    Ok(ApiJson(role))
}

#[utoipa::path(
    delete,
    path = "/v1/access/roles/{role_code}",
    tag = "access",
    operation_id = "deleteRole",
    params(RolePath),
    responses(
        (status = 204, description = "The role was deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_role(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RolePath>,
) -> Result<StatusCode, ApiError> {
    let log = AccessChangeLog::new(Actor::from_principal(&principal), meta);
    let caller = caller(&state, principal);
    let deleted = access::editor::delete_role(editor(&state, &caller, &log), &path.role_code).await;
    if let Err(error) = deleted {
        return Err(tasks::company_tasks::role_not_deleted(
            &super::tasks::module(&state),
            &caller.principal.tenant,
            &path.role_code,
            error,
        )
        .await?
        .into());
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/v1/access/roles/{role_code}/grants",
    tag = "access",
    operation_id = "replaceRoleGrants",
    params(RolePath),
    request_body = RoleGrantsInput,
    responses(
        (status = 200, description = "The role after the change and the difference.", body = RoleGrantsChange),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn replace_role_grants(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RolePath>,
    ApiJson(input): ApiJson<RoleGrantsInput>,
) -> Result<ApiJson<RoleGrantsChange>, ApiError> {
    let log = AccessChangeLog::new(Actor::from_principal(&principal), meta);
    let caller = caller(&state, principal);
    let change =
        access::editor::replace_grants(editor(&state, &caller, &log), &path.role_code, &input)
            .await?;
    Ok(ApiJson(change))
}

#[utoipa::path(
    post,
    path = "/v1/access/roles/{role_code}/restore-defaults",
    tag = "access",
    operation_id = "restoreRoleDefaults",
    params(RolePath),
    request_body = RestoreDefaultsInput,
    responses(
        (status = 200, description = "The role after the change and the difference.", body = RoleGrantsChange),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn restore_role_defaults(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RolePath>,
    ApiJson(input): ApiJson<RestoreDefaultsInput>,
) -> Result<ApiJson<RoleGrantsChange>, ApiError> {
    let log = AccessChangeLog::new(Actor::from_principal(&principal), meta);
    let caller = caller(&state, principal);
    let change =
        access::editor::restore_defaults(editor(&state, &caller, &log), &path.role_code, &input)
            .await?;
    Ok(ApiJson(change))
}

#[utoipa::path(
    put,
    path = "/v1/access/users/{membership_id}/roles/{role_code}",
    tag = "access",
    operation_id = "changeRoleScope",
    params(MembershipRolePath),
    request_body = AssignmentScopeInput,
    responses(
        (status = 200, description = "The changed role assignment.", body = RoleAssignment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn change_role_scope(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<MembershipRolePath>,
    ApiJson(input): ApiJson<AssignmentScopeInput>,
) -> Result<ApiJson<RoleAssignment>, ApiError> {
    let log = AccessChangeLog::new(Actor::from_principal(&principal), meta);
    let assignment = access::roles::change_scope(
        &state.database,
        &caller(&state, principal),
        &log,
        path.membership_id,
        &path.role_code,
        &input,
    )
    .await?;
    Ok(ApiJson(assignment))
}

#[utoipa::path(
    post,
    path = "/v1/access/users/{membership_id}/roles/preview",
    tag = "access",
    operation_id = "previewRoleAssignment",
    params(MembershipPath),
    request_body = RoleAssignmentInput,
    responses(
        (status = 200, description = "Employees reached per permission of the role.", body = AssignmentPreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_role_assignment(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<MembershipPath>,
    ApiJson(input): ApiJson<RoleAssignmentInput>,
) -> Result<ApiJson<AssignmentPreview>, ApiError> {
    let (target, grants) = access::effective::preview_assignment(
        &state.database,
        &caller(&state, principal),
        path.membership_id,
        &input,
    )
    .await?;
    // People counts come from the people module (the access crate cannot read employees).
    let mut tx = state
        .database
        .begin_tenant(&target.tenant)
        .await
        .map_err(kernel::AppError::from)?;
    let mut counts = Vec::with_capacity(grants.len());
    for (code, grants) in grants {
        let people = match grants {
            None => None,
            Some(grants) if grants.is_empty() => Some(0),
            Some(grants) => {
                let scope = people::insights::scope_of(&mut tx, &target, &grants).await?;
                Some(people::insights::headcount(&mut tx, &scope).await?.total)
            }
        };
        counts.push(PreviewCount { code, people });
    }
    tx.commit().await.map_err(kernel::AppError::from)?;
    Ok(ApiJson(AssignmentPreview { counts }))
}

#[utoipa::path(
    get,
    path = "/v1/access/users/{membership_id}/effective-permissions",
    tag = "access",
    operation_id = "getEffectivePermissions",
    params(MembershipPath),
    responses(
        (status = 200, description = "The user's effective permissions, sorted by code.", body = EffectivePermissionList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_effective_permissions(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<MembershipPath>,
) -> Result<ApiJson<EffectivePermissionList>, ApiError> {
    let list = access::effective::effective_permissions(
        &state.database,
        &caller(&state, principal),
        path.membership_id,
    )
    .await?;
    Ok(ApiJson(list))
}

/// The holders of `code`, narrowed to those covering `employee_id` when given (404 unknown employee).
async fn holder_views(
    state: &AppState,
    principal: Principal,
    code: &str,
    employee_id: Option<Uuid>,
) -> Result<Vec<PermissionHolder>, ApiError> {
    let caller = caller(state, principal);
    let holders =
        access::effective::holders(&state.database, &caller, &state.registry, code).await?;
    let mut views: Vec<PermissionHolder> = match employee_id {
        None => holders.into_iter().map(|holder| holder.view).collect(),
        Some(employee_id) => {
            let mut tx = state
                .database
                .begin_tenant(&principal.tenant)
                .await
                .map_err(kernel::AppError::from)?;
            let subject = people::directory::subject_of_employee(&mut tx, employee_id)
                .await?
                .ok_or_else(kernel::AppError::not_found)?;
            tx.commit().await.map_err(kernel::AppError::from)?;
            holders
                .into_iter()
                .filter(|holder| holder.covers(&subject))
                .map(|holder| holder.view)
                .collect()
        }
    };
    let ids: Vec<Uuid> = views.iter().map(|view| view.membership_id).collect();
    let names = employees_of(state, &principal, &ids).await?;
    for view in &mut views {
        view.employee = names.get(&view.membership_id).cloned();
    }
    Ok(views)
}

#[utoipa::path(
    get,
    path = "/v1/access/permissions/{code}/holders",
    tag = "access",
    operation_id = "listPermissionHolders",
    params(PermissionPath, HoldersQuery),
    responses(
        (status = 200, description = "The holders.", body = PermissionHolderList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_permission_holders(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PermissionPath>,
    ApiQuery(query): ApiQuery<HoldersQuery>,
) -> Result<ApiJson<PermissionHolderList>, ApiError> {
    let items = holder_views(&state, principal, &path.code, query.employee_id).await?;
    Ok(ApiJson(PermissionHolderList {
        code: path.code,
        items,
    }))
}

#[utoipa::path(
    get,
    path = "/v1/access/permissions/{code}/holders/export",
    tag = "access",
    operation_id = "exportPermissionHolders",
    params(PermissionPath, HoldersQuery),
    responses(
        (status = 200, description = "The CSV file.", body = HoldersExport),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_permission_holders(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PermissionPath>,
    ApiQuery(query): ApiQuery<HoldersQuery>,
) -> Result<ApiJson<HoldersExport>, ApiError> {
    let items = holder_views(&state, principal, &path.code, query.employee_id).await?;
    let log = AccessChangeLog::new(Actor::from_principal(&principal), meta);
    let export = access::effective::export_holders(
        &state.database,
        &caller(&state, principal),
        &log,
        &path.code,
        query.employee_id,
        &items,
    )
    .await?;
    Ok(ApiJson(export))
}
