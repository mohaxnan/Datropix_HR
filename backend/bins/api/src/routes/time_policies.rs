//! T-0237 slice 1: named attendance policies (`attendance::policies::manage`). HTTP only; every rule and right is
//! in the module.

use attendance::policies::TimePolicyKind;
use attendance::policies::manage::{
    self, EffectiveTimePolicies, TimePolicy, TimePolicyConflicts, TimePolicyInput, TimePolicyList,
    TimePolicyOrderInput,
};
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
pub struct TimePolicyPath {
    pub policy_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct TimePolicyKindQuery {
    #[param(inline)]
    pub kind: TimePolicyKind,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct TimePolicyVersionQuery {
    /// The `version` you read.
    pub expected_version: i32,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct TimePolicyConflictsQuery {
    /// The policy being changed; omit for a new one.
    pub policy_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct EffectiveTimePoliciesQuery {
    pub employee_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/time/policies",
    tag = "time",
    operation_id = "listTimePolicies",
    params(TimePolicyKindQuery),
    responses(
        (status = 200, description = "The policies of a kind in position order: the first one that covers an employee wins. A kind without any policy gets its default one (everybody, the behaviour before policies) first. Needs a company-wide `time.attendance.read`.", body = TimePolicyList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_time_policies(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<TimePolicyKindQuery>,
) -> Result<ApiJson<TimePolicyList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        manage::list(&module(&state), &caller, query.kind).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/policies",
    tag = "time",
    operation_id = "createTimePolicy",
    request_body = TimePolicyInput,
    responses(
        (status = 201, description = "The policy, directly above a last policy that covers everybody when it names people or is a location policy, else at the bottom of its list. Needs `time.shift.manage`. 400 `name` INVALID_LENGTH; `applies_to_all` NO_TARGETS / TARGETS_WITH_ALL; `org_unit_ids` / `employee_ids` UNKNOWN_ID / TOO_MANY; `overtime` / `excuse` / `punch_correction` REQUIRED / NOT_FOR_KIND; `overtime` NO_COMPENSATION; `overtime.money.multiplier_bp` REQUIRED / BELOW_LEGAL_MINIMUM / TOO_HIGH / NOT_THE_RATE; `overtime.limits` AT_LEAST_ONE; a limit INVALID_VALUE; `excuse.kinds` INVALID_VALUE; `excuse.personal` / `excuse.work` REASON_NOT_ALLOWED; `excuse.whole_lateness_from` INVALID_VALUE (more than 366 days from today); `punch_location.channels` INVALID_VALUE; `punch_location.location_group_id` REQUIRED / NOT_FOR_MODE / UNKNOWN_ID; `is_default` NOT_FOR_KIND. 409 `name` NAME_TAKEN; `kind` TOO_MANY; `excuse.whole_lateness_from` SHEET_CONFIRMED (a day of a confirmed attendance sheet would change). A PUNCH_LOCATION policy goes above a last policy that covers everybody; `is_default` true takes the mark from the previous default.", body = TimePolicy),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_time_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<TimePolicyInput>,
) -> Result<(StatusCode, ApiJson<TimePolicy>), ApiError> {
    let caller = caller(&state, principal);
    let created = manage::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/time/policies/{policy_id}",
    tag = "time",
    operation_id = "getTimePolicy",
    params(TimePolicyPath),
    responses(
        (status = 200, description = "The policy. Needs a company-wide `time.attendance.read`.", body = TimePolicy),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_time_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<TimePolicyPath>,
) -> Result<ApiJson<TimePolicy>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        manage::get(&module(&state), &caller, path.policy_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/time/policies/{policy_id}",
    tag = "time",
    operation_id = "updateTimePolicy",
    params(TimePolicyPath),
    request_body = TimePolicyInput,
    responses(
        (status = 200, description = "The changed policy; its position stays. Needs `time.shift.manage`. The refusals of create, and 400 `expected_version` REQUIRED; `kind` KIND_FIXED; 409 `expected_version` STALE_VERSION; 409 `is_default` DEFAULT_REQUIRED (unmarking the default location policy).", body = TimePolicy),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_time_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<TimePolicyPath>,
    ApiJson(input): ApiJson<TimePolicyInput>,
) -> Result<ApiJson<TimePolicy>, ApiError> {
    let caller = caller(&state, principal);
    let id = path.policy_id;
    Ok(ApiJson(
        manage::update(&module(&state), &caller, &meta, id, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/time/policies/{policy_id}",
    tag = "time",
    operation_id = "deleteTimePolicy",
    params(TimePolicyPath, TimePolicyVersionQuery),
    responses(
        (status = 204, description = "Deleted. Needs `time.shift.manage`. 409 `id` LAST_POLICY (the last one of a kind stays); 409 `id` IS_DEFAULT (the default location policy) / IN_USE (a location policy some employee has as his own); 409 `expected_version` STALE_VERSION."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_time_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<TimePolicyPath>,
    ApiQuery(query): ApiQuery<TimePolicyVersionQuery>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    let (id, version) = (path.policy_id, query.expected_version);
    manage::delete(&module(&state), &caller, &meta, id, version).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/v1/time/policies/order",
    tag = "time",
    operation_id = "orderTimePolicies",
    request_body = TimePolicyOrderInput,
    responses(
        (status = 200, description = "The policies of the kind in their new order. Needs `time.shift.manage`. 400 `policy_ids` NOT_THE_SAME_SET (every policy of the kind, each once).", body = TimePolicyList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn order_time_policies(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<TimePolicyOrderInput>,
) -> Result<ApiJson<TimePolicyList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        manage::order(&module(&state), &caller, &meta, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/policies/conflicts",
    tag = "time",
    operation_id = "previewTimePolicyConflicts",
    params(TimePolicyConflictsQuery),
    request_body = TimePolicyInput,
    responses(
        (status = 200, description = "The employees more than one policy of the kind would name if this policy were saved (as a new one, or in place of `policy_id`), each with the policy that wins. Nothing is stored and nothing is refused for a conflict. A policy not saved yet has the nil id. Needs `time.shift.manage`. The 400 refusals of create; 400 `group_ids` UNKNOWN_ID; 403 for a group that reads personal data you may not see; 404 for an unknown `policy_id`.", body = TimePolicyConflicts),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_time_policy_conflicts(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<TimePolicyConflictsQuery>,
    ApiJson(input): ApiJson<TimePolicyInput>,
) -> Result<ApiJson<TimePolicyConflicts>, ApiError> {
    let caller = caller(&state, principal);
    let id = query.policy_id;
    Ok(ApiJson(
        manage::conflicts_preview(&module(&state), &caller, id, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/time/policies/effective",
    tag = "time",
    operation_id = "getEffectiveTimePolicies",
    params(EffectiveTimePoliciesQuery),
    responses(
        (status = 200, description = "The overtime, excuse and punch-correction policy that applies to the employee now. Needs `time.attendance.read` covering him (his own included).", body = EffectiveTimePolicies),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_effective_time_policies(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<EffectiveTimePoliciesQuery>,
) -> Result<ApiJson<EffectiveTimePolicies>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        manage::effective(&module(&state), &caller, query.employee_id).await?,
    ))
}
