//! `/v1/people/groups/*` — employee groups that keep their members up to date (card T-0172).
//! The rules live in `people::groups`; these handlers only translate HTTP.

use axum::extract::State;
use axum::http::StatusCode;
use people::groups::{Group, GroupInput, GroupList, GroupMembers, GroupMembershipInput, GroupUses};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::people::{caller, ctx};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct GroupPath {
    pub group_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct GroupVersionQuery {
    /// The `version` of the group the person saw. Another one now: 409 `expected_version`
    /// STALE_VERSION and nothing changes.
    pub expected_version: i32,
}

#[utoipa::path(
    get,
    path = "/v1/people/groups",
    tag = "people",
    operation_id = "listEmployeeGroups",
    responses(
        (status = 200, description = "Every employee group of the company, by Arabic name, with its managers and member count today (null when the group reads a PERSONAL company field and the caller lacks people.personal.read). Needs people.employee.read for the whole company.", body = GroupList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_employee_groups(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<GroupList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(people::groups::list(&ctx(&state, &caller)).await?))
}

#[utoipa::path(
    post,
    path = "/v1/people/groups",
    tag = "people",
    operation_id = "createEmployeeGroup",
    request_body = GroupInput,
    responses(
        (status = 201, description = "The created group (version 1). Needs people.employee.write for the whole company. 400 on the shape (field paths such as `rules.include[0].conditions[1].ids`) and NOT_FOUND for an id that is not of this company; `manager_employee_id` / `extra_manager_ids[i]` INACTIVE; `manager_employee_id` REQUIRED with extra managers; `extra_manager_ids[i]` DUPLICATE, `extra_manager_ids` TOO_MANY; `rules` / `people[i].mode` NOT_ALLOWED in a STATIC group; 403 for a condition on a PERSONAL company field without people.personal.read; 409 DUPLICATE `name_ar` / `name_en`. Audited.", body = Group),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_employee_group(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<GroupInput>,
) -> Result<(StatusCode, ApiJson<Group>), ApiError> {
    let caller = caller(&state, principal);
    let created = people::groups::create(&ctx(&state, &caller), &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    post,
    path = "/v1/people/groups/preview",
    tag = "people",
    operation_id = "previewEmployeeGroup",
    request_body = GroupMembershipInput,
    responses(
        (status = 200, description = "Live preview of an unsaved definition: who would be a member today and why (at most 1000 listed, `total` exact). Needs people.employee.read at any scope; only the people the caller may read are listed (`limited`). 400 as for create; 403 for a condition on a PERSONAL company field without people.personal.read.", body = GroupMembers),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_employee_group(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiJson(input): ApiJson<GroupMembershipInput>,
) -> Result<ApiJson<GroupMembers>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::groups::preview(&ctx(&state, &caller), &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/people/groups/{group_id}",
    tag = "people",
    operation_id = "getEmployeeGroup",
    params(GroupPath),
    responses(
        (status = 200, description = "The group with its rules, named people, managers and member count today (null as in the list). Needs people.employee.read for the whole company. 404 unknown group (also another company's).", body = Group),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_employee_group(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<GroupPath>,
) -> Result<ApiJson<Group>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::groups::get(&ctx(&state, &caller), path.group_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/people/groups/{group_id}",
    tag = "people",
    operation_id = "updateEmployeeGroup",
    params(GroupPath, GroupVersionQuery),
    request_body = GroupInput,
    responses(
        (status = 200, description = "The group after the change (version + 1 when something changed). Needs people.employee.write for the whole company. 404 unknown group; 409 `expected_version` STALE_VERSION; otherwise as create. Audited.", body = Group),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_employee_group(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<GroupPath>,
    ApiQuery(query): ApiQuery<GroupVersionQuery>,
    ApiJson(input): ApiJson<GroupInput>,
) -> Result<ApiJson<Group>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::groups::update(
            &ctx(&state, &caller),
            &meta,
            path.group_id,
            query.expected_version,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/people/groups/{group_id}",
    tag = "people",
    operation_id = "deleteEmployeeGroup",
    params(GroupPath, GroupVersionQuery),
    responses(
        (status = 204, description = "Deleted. Needs people.employee.write for the whole company. 404 unknown group; 409 `expected_version` STALE_VERSION; 409 `id` IN_USE while a setting names the group (see `/uses`). Audited."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_employee_group(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<GroupPath>,
    ApiQuery(query): ApiQuery<GroupVersionQuery>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    people::groups::delete(
        &ctx(&state, &caller),
        &meta,
        path.group_id,
        query.expected_version,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/people/groups/{group_id}/members",
    tag = "people",
    operation_id = "listEmployeeGroupMembers",
    params(GroupPath),
    responses(
        (status = 200, description = "The members today, oldest hire first, and why each one is in (at most 1000 listed, `total` exact). Needs people.employee.read at any scope; only the people the caller may read are listed (`limited`). 404 unknown group; 403 when the group reads a PERSONAL company field and the caller lacks people.personal.read.", body = GroupMembers),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_employee_group_members(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<GroupPath>,
) -> Result<ApiJson<GroupMembers>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::groups::members(&ctx(&state, &caller), path.group_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/people/groups/{group_id}/uses",
    tag = "people",
    operation_id = "listEmployeeGroupUses",
    params(GroupPath),
    responses(
        (status = 200, description = "Every setting that names the group (shown before a change or a delete). Needs people.employee.read for the whole company. 404 unknown group.", body = GroupUses),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_employee_group_uses(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<GroupPath>,
) -> Result<ApiJson<GroupUses>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::groups::list_uses(&ctx(&state, &caller), path.group_id).await?,
    ))
}
