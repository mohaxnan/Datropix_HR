//! `/v1/exit-plans*`, `/v1/exit-plan-match` (T-0258 slice 1). Thin HTTP layer: who may read and change a
//! plan, what a plan may hold and which plan a leaver gets live in `tasks::exit_plans`. Every endpoint needs
//! an authenticated caller with `tasks.rule.manage`.

use access::Caller;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use tasks::exit_plans::{
    ExitPlan, ExitPlanDefaultInput, ExitPlanInput, ExitPlanList, ExitPlanMatch, ExitPlanStatusInput,
};
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::tasks::module;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ExitPlanPath {
    pub plan_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ExitPlanMatchQuery {
    /// The employee whose exit is asked about.
    pub employee_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/exit-plans",
    tag = "tasks",
    operation_id = "listExitPlans",
    responses(
        (status = 200, description = "Every exit plan of the company.", body = ExitPlanList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_exit_plans(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<ExitPlanList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::exit_plans::list(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/exit-plans",
    tag = "tasks",
    operation_id = "createExitPlan",
    request_body = ExitPlanInput,
    responses(
        (status = 201, description = "The new plan, a draft.", body = ExitPlan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_exit_plan(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<ExitPlanInput>,
) -> Result<(StatusCode, ApiJson<ExitPlan>), ApiError> {
    let caller = caller(&state, principal);
    let plan = tasks::exit_plans::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(plan)))
}

#[utoipa::path(
    get,
    path = "/v1/exit-plans/{plan_id}",
    tag = "tasks",
    operation_id = "getExitPlan",
    params(ExitPlanPath),
    responses(
        (status = 200, description = "The plan.", body = ExitPlan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_exit_plan(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<ExitPlanPath>,
) -> Result<ApiJson<ExitPlan>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::exit_plans::get(&module(&state), &caller, path.plan_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/exit-plans/{plan_id}",
    tag = "tasks",
    operation_id = "updateExitPlan",
    params(ExitPlanPath),
    request_body = ExitPlanInput,
    responses(
        (status = 200, description = "The edited plan.", body = ExitPlan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_exit_plan(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ExitPlanPath>,
    ApiJson(input): ApiJson<ExitPlanInput>,
) -> Result<ApiJson<ExitPlan>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::exit_plans::update(&module(&state), &caller, &meta, path.plan_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/exit-plans/{plan_id}/status",
    tag = "tasks",
    operation_id = "setExitPlanStatus",
    params(ExitPlanPath),
    request_body = ExitPlanStatusInput,
    responses(
        (status = 200, description = "The plan in its new state.", body = ExitPlan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_exit_plan_status(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ExitPlanPath>,
    ApiJson(input): ApiJson<ExitPlanStatusInput>,
) -> Result<ApiJson<ExitPlan>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::exit_plans::set_status(&module(&state), &caller, &meta, path.plan_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/exit-plans/{plan_id}/default",
    tag = "tasks",
    operation_id = "setExitPlanDefault",
    params(ExitPlanPath),
    request_body = ExitPlanDefaultInput,
    responses(
        (status = 200, description = "The plan with its new default mark.", body = ExitPlan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_exit_plan_default(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ExitPlanPath>,
    ApiJson(input): ApiJson<ExitPlanDefaultInput>,
) -> Result<ApiJson<ExitPlan>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::exit_plans::set_default(&module(&state), &caller, &meta, path.plan_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/exit-plans/{plan_id}/duplicate",
    tag = "tasks",
    operation_id = "duplicateExitPlan",
    params(ExitPlanPath),
    responses(
        (status = 201, description = "The copy, a draft.", body = ExitPlan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn duplicate_exit_plan(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ExitPlanPath>,
) -> Result<(StatusCode, ApiJson<ExitPlan>), ApiError> {
    let caller = caller(&state, principal);
    let plan = tasks::exit_plans::duplicate(&module(&state), &caller, &meta, path.plan_id).await?;
    Ok((StatusCode::CREATED, ApiJson(plan)))
}

#[utoipa::path(
    get,
    path = "/v1/exit-plan-match",
    tag = "tasks",
    operation_id = "getExitPlanMatch",
    params(ExitPlanMatchQuery),
    responses(
        (status = 200, description = "The plan his exit would get today, and why.", body = ExitPlanMatch),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_exit_plan_match(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ExitPlanMatchQuery>,
) -> Result<ApiJson<ExitPlanMatch>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::exit_plans::matching(&module(&state), &caller, query.employee_id).await?,
    ))
}
