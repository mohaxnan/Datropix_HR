//! T-0242 slice 1: places of the employee's own check-in / check-out (`attendance::punch_location`): location groups,
//! an employee's own location policy and the effective one. The policies themselves are `/v1/time/policies` with
//! `kind=PUNCH_LOCATION`; fences are `/v1/people/work-locations/{id}/fence`. HTTP only; every rule and right is in the
//! module.

use attendance::punch_location::groups::{
    self, PunchLocationGroup, PunchLocationGroupInput, PunchLocationGroupList,
};
use attendance::punch_location::overrides::{self, EffectivePunchPolicy, PunchPolicyOverrideInput};
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::time::{caller, module};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PunchLocationGroupPath {
    pub group_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PunchPolicyEmployeePath {
    pub employee_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PunchPlacesVersionQuery {
    /// The `version` (for an employee's own policy: `override_version`) you read.
    pub expected_version: i32,
}

#[utoipa::path(
    get,
    path = "/v1/time/punch-location-groups",
    tag = "time",
    operation_id = "listPunchLocationGroups",
    responses(
        (status = 200, description = "The company's location groups by Arabic name. Needs a company-wide `time.attendance.read`.", body = PunchLocationGroupList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_punch_location_groups(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<PunchLocationGroupList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(groups::list(&module(&state), &caller).await?))
}

#[utoipa::path(
    post,
    path = "/v1/time/punch-location-groups",
    tag = "time",
    operation_id = "createPunchLocationGroup",
    request_body = PunchLocationGroupInput,
    responses(
        (status = 201, description = "The group. Needs `time.shift.manage`. 400 `name_ar` / `name_en` INVALID_LENGTH; `location_ids` / `check_in_location_ids` / `check_out_location_ids` REQUIRED / NOT_ALLOWED / TOO_MANY / UNKNOWN_ID. 409 `name_ar` / `name_en` NAME_TAKEN; `name_ar` TOO_MANY. Audited.", body = PunchLocationGroup),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_punch_location_group(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<PunchLocationGroupInput>,
) -> Result<(StatusCode, ApiJson<PunchLocationGroup>), ApiError> {
    let caller = caller(&state, principal);
    let created = groups::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/time/punch-location-groups/{group_id}",
    tag = "time",
    operation_id = "getPunchLocationGroup",
    params(PunchLocationGroupPath),
    responses(
        (status = 200, description = "The group. Needs a company-wide `time.attendance.read`.", body = PunchLocationGroup),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_punch_location_group(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PunchLocationGroupPath>,
) -> Result<ApiJson<PunchLocationGroup>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        groups::get(&module(&state), &caller, path.group_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/time/punch-location-groups/{group_id}",
    tag = "time",
    operation_id = "updatePunchLocationGroup",
    params(PunchLocationGroupPath),
    request_body = PunchLocationGroupInput,
    responses(
        (status = 200, description = "The changed group; policies that name it read it from the next punch on. Needs `time.shift.manage`. The refusals of create, and 400 `expected_version` REQUIRED; 409 `expected_version` STALE_VERSION. Audited.", body = PunchLocationGroup),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_punch_location_group(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PunchLocationGroupPath>,
    ApiJson(input): ApiJson<PunchLocationGroupInput>,
) -> Result<ApiJson<PunchLocationGroup>, ApiError> {
    let caller = caller(&state, principal);
    let id = path.group_id;
    Ok(ApiJson(
        groups::update(&module(&state), &caller, &meta, id, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/time/punch-location-groups/{group_id}",
    tag = "time",
    operation_id = "deletePunchLocationGroup",
    params(PunchLocationGroupPath, PunchPlacesVersionQuery),
    responses(
        (status = 204, description = "Deleted. Needs `time.shift.manage`. 409 `id` IN_USE (a location policy names it); 409 `expected_version` STALE_VERSION. Audited."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_punch_location_group(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PunchLocationGroupPath>,
    ApiQuery(query): ApiQuery<PunchPlacesVersionQuery>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    let (id, version) = (path.group_id, query.expected_version);
    groups::delete(&module(&state), &caller, &meta, id, version).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/v1/time/employees/{employee_id}/punch-policy",
    tag = "time",
    operation_id = "setEmployeePunchPolicy",
    params(PunchPolicyEmployeePath),
    request_body = PunchPolicyOverrideInput,
    responses(
        (status = 200, description = "His effective location policy: the one named here, whatever the order. Needs `time.shift.manage`. 404 unknown employee; 400 `policy_id` UNKNOWN_ID (not a PUNCH_LOCATION policy of this company); 409 `expected_version` STALE_VERSION (null while he has one, or a number while he has none). Audited with ids only.", body = EffectivePunchPolicy),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_employee_punch_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PunchPolicyEmployeePath>,
    ApiJson(input): ApiJson<PunchPolicyOverrideInput>,
) -> Result<ApiJson<EffectivePunchPolicy>, ApiError> {
    let caller = caller(&state, principal);
    let employee = path.employee_id;
    Ok(ApiJson(
        overrides::set(&module(&state), &caller, &meta, employee, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/time/employees/{employee_id}/punch-policy",
    tag = "time",
    operation_id = "clearEmployeePunchPolicy",
    params(PunchPolicyEmployeePath, PunchPlacesVersionQuery),
    responses(
        (status = 200, description = "His effective location policy, from the order again. Needs `time.shift.manage`. 404 unknown employee or no own policy; 409 `expected_version` STALE_VERSION. Audited.", body = EffectivePunchPolicy),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn clear_employee_punch_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PunchPolicyEmployeePath>,
    ApiQuery(query): ApiQuery<PunchPlacesVersionQuery>,
) -> Result<ApiJson<EffectivePunchPolicy>, ApiError> {
    let caller = caller(&state, principal);
    let (employee, version) = (path.employee_id, query.expected_version);
    Ok(ApiJson(
        overrides::clear(&module(&state), &caller, &meta, employee, version).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/time/employees/{employee_id}/punch-policy/effective",
    tag = "time",
    operation_id = "getEffectivePunchPolicy",
    params(PunchPolicyEmployeePath),
    responses(
        (status = 200, description = "The location policy that applies to him now (OVERRIDE, ORDER, DEFAULT or BUILT_IN = blocked), its mode, channels and the fenced places he may punch at. Needs `time.attendance.read` covering him (his own included); 404 unknown or out of reach.", body = EffectivePunchPolicy),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_effective_punch_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PunchPolicyEmployeePath>,
) -> Result<ApiJson<EffectivePunchPolicy>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        overrides::effective(&module(&state), &caller, path.employee_id).await?,
    ))
}
