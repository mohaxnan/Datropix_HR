//! `/v1/access/*`: the permission catalog, the company's roles, its users with their roles, and
//! role assignment (T-0094). Thin HTTP layer: every rule (permission first, escalation rules,
//! audit + security alert in the same transaction) lives in the `access` crate. Every endpoint
//! needs an authenticated caller (401) and a permission (403).

use access::roles::{PermissionView, RoleAssignment, RoleAssignmentInput, RoleView};
use access::users::MemberPage;
use access::{Caller, Principal};
use audit::{AccessChangeLog, Actor};
use axum::extract::State;
use axum::http::StatusCode;
use kernel::PageRequest;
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
    let roles = access::roles::list_roles(&state.database, &caller(&state, principal)).await?;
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
    let members =
        access::users::list_members(&state.database, &caller(&state, principal), &page).await?;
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
