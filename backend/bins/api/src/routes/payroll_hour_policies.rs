//! The hour rate policies of the company (T-0285, migration 0150): `/v1/payroll/hour-policies`. Thin HTTP layer over
//! `payroll::hour_policies`.

use axum::extract::State;
use axum::http::StatusCode;
use kernel::PageRequest;
use payroll::hour_policies::{
    self, HourPolicyEmployeePage, HourPolicyInput, HourPolicyList, HourPolicySaved,
    HourPolicyUpdate,
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::payroll::module;

fn caller(state: &AppState, principal: access::Principal) -> access::Caller<'_> {
    access::Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct HourPolicyPath {
    pub policy_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct DeleteHourPolicyQuery {
    /// The `version` that was read.
    pub expected_version: i32,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct HourPolicyEmployeesQuery {
    /// Only whoever was placed in this policy, also those who left. Left out: every active employee with the policy he has.
    pub policy_id: Option<Uuid>,
    /// Part of the name or the employee number, at most 100 characters.
    pub q: Option<String>,
    /// Items per page (1-200, default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/hour-policies",
    tag = "payroll",
    operation_id = "listHourPolicies",
    responses(
        (status = 200, description = "The hour rate policies of the company: how many hours a day has when an hour is priced (T-0285). Empty, or none of them the default: the contract decides for everybody who was not placed, weekly hours over work days, as before. Overtime: the wage over 30 and over the hours of the policy, at most 8, and never below what the law gives. Lateness, early leave and short hours: over the hours of the policy or of his day by the contract, whichever is longer. The formula of an allowance that uses the hours of a day takes those of the policy too, so an allowance can change with it. Needs payroll.run.read.", body = HourPolicyList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_hour_policies(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<HourPolicyList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        hour_policies::list(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/hour-policies",
    tag = "payroll",
    operation_id = "createHourPolicy",
    request_body = HourPolicyInput,
    responses(
        (status = 201, description = "The new policy, and who left another one for it. Calculated runs are marked for a new calculation; a run that was sent or ever locked keeps its hours. There is no date: whoever is placed has the hours for the whole of every month that was not sent yet, its days before the change included. 400 `name_ar`, `name_en` REQUIRED, TOO_LONG, INVALID_VALUE; `hours` OUT_OF_RANGE; `employee_ids` TOO_MANY; `employee_ids[n]` DUPLICATE, NOT_FOUND (no active employee of the company); `all_employees` INVALID_VALUE (together with `employee_ids`). 409 `name_ar`, `name_en` NAME_TAKEN; `hours` HOURS_TAKEN. Needs payroll.component.manage. Audited.", body = HourPolicySaved),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_hour_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<HourPolicyInput>,
) -> Result<(StatusCode, ApiJson<HourPolicySaved>), ApiError> {
    let caller = caller(&state, principal);
    let saved = hour_policies::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(saved)))
}

#[utoipa::path(
    put,
    path = "/v1/payroll/hour-policies/{policy_id}",
    tag = "payroll",
    operation_id = "replaceHourPolicy",
    params(HourPolicyPath),
    request_body = HourPolicyUpdate,
    responses(
        (status = 200, description = "The policy after the change, and who left another one for it. Its people stay but for those who are added and removed. As with createHourPolicy, a move counts for the whole of every month that was not sent yet. 404 unknown policy; 400 `add_employee_ids`, `remove_employee_ids` TOO_MANY, `[n]` DUPLICATE; `add_employee_ids[n]` NOT_FOUND; `remove_employee_ids` INVALID_VALUE (somebody is in both); 409 `expected_version` STALE_VERSION; else as createHourPolicy. Needs payroll.component.manage. Audited.", body = HourPolicySaved),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn replace_hour_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<HourPolicyPath>,
    ApiJson(input): ApiJson<HourPolicyUpdate>,
) -> Result<ApiJson<HourPolicySaved>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        hour_policies::replace(&module, &caller, &meta, path.policy_id, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/payroll/hour-policies/{policy_id}",
    tag = "payroll",
    operation_id = "deleteHourPolicy",
    params(HourPolicyPath, DeleteHourPolicyQuery),
    responses(
        (status = 204, description = "Deleted. The default policy holds for its employees from then on, else their contract. 404 unknown policy; 409 `expected_version` STALE_VERSION, `policy_id` DEFAULT_POLICY (make another one the default, or none, first). Needs payroll.component.manage. Audited."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_hour_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<HourPolicyPath>,
    ApiQuery(query): ApiQuery<DeleteHourPolicyQuery>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    let (id, version) = (path.policy_id, query.expected_version);
    hour_policies::delete(&module(&state), &caller, &meta, id, version).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/payroll/hour-policies/employees",
    tag = "payroll",
    operation_id = "listHourPolicyEmployees",
    params(HourPolicyEmployeesQuery),
    responses(
        (status = 200, description = "Who can be placed: the active employees by name, number and job title, each with the policy he was placed in; or with `policy_id` the employees of that policy. 404 unknown `policy_id`; 400 `q` TOO_LONG, `cursor` INVALID_VALUE (the list changed: begin again). Needs payroll.run.read.", body = HourPolicyEmployeePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_hour_policy_employees(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<HourPolicyEmployeesQuery>,
) -> Result<ApiJson<HourPolicyEmployeePage>, ApiError> {
    let caller = caller(&state, principal);
    let page = PageRequest::new(query.limit, query.cursor)?;
    let (policy, q) = (query.policy_id, query.q.as_deref());
    Ok(ApiJson(
        hour_policies::employees(&module(&state), &caller, policy, q, &page).await?,
    ))
}
