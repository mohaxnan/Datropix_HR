//! `/v1/company-tasks*`, the tasks of an approval path and what a waiting request will open (T-0209,
//! T-0236). Thin HTTP layer: the rules live in `tasks::company_tasks`, `tasks::chain_tasks` and
//! `tasks::upcoming`. The list and the paths need `tasks.rule.manage`; the last one is read by whoever may
//! open the request.

use access::Caller;
use approvals::requests::RequestStatus;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use tasks::chain_tasks::{ChainTasks, ChainTasksInput, ChainTasksList};
use tasks::company_tasks::{
    CompanyTask, CompanyTaskActiveInput, CompanyTaskInput, CompanyTaskList,
};
use tasks::upcoming::UpcomingTasks;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::approvals::{ChainPath, RequestPath, RequestTypePath, engine};
use crate::routes::tasks::module;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct CompanyTaskPath {
    pub task_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct CompanyTaskVersionQuery {
    /// The `version` the person saw.
    pub version: i32,
}

#[utoipa::path(
    get,
    path = "/v1/company-tasks",
    tag = "tasks",
    operation_id = "listCompanyTasks",
    responses(
        (status = 200, description = "Every task of the company.", body = CompanyTaskList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_company_tasks(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<CompanyTaskList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::company_tasks::list(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/company-tasks",
    tag = "tasks",
    operation_id = "createCompanyTask",
    request_body = CompanyTaskInput,
    responses(
        (status = 201, description = "The new task.", body = CompanyTask),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_company_task(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<CompanyTaskInput>,
) -> Result<(StatusCode, ApiJson<CompanyTask>), ApiError> {
    let caller = caller(&state, principal);
    let task = tasks::company_tasks::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(task)))
}

#[utoipa::path(
    put,
    path = "/v1/company-tasks/{task_id}",
    tag = "tasks",
    operation_id = "updateCompanyTask",
    params(CompanyTaskPath),
    request_body = CompanyTaskInput,
    responses(
        (status = 200, description = "The changed task.", body = CompanyTask),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_company_task(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<CompanyTaskPath>,
    ApiJson(input): ApiJson<CompanyTaskInput>,
) -> Result<ApiJson<CompanyTask>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::company_tasks::update(&module(&state), &caller, &meta, path.task_id, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/company-tasks/{task_id}",
    tag = "tasks",
    operation_id = "removeCompanyTask",
    params(CompanyTaskPath, CompanyTaskVersionQuery),
    responses(
        (status = 204, description = "Removed."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn remove_company_task(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<CompanyTaskPath>,
    ApiQuery(query): ApiQuery<CompanyTaskVersionQuery>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    tasks::company_tasks::remove(&module(&state), &caller, &meta, path.task_id, query.version)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/v1/company-tasks/{task_id}/active",
    tag = "tasks",
    operation_id = "setCompanyTaskActive",
    params(CompanyTaskPath),
    request_body = CompanyTaskActiveInput,
    responses(
        (status = 200, description = "The task, on or off.", body = CompanyTask),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_company_task_active(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<CompanyTaskPath>,
    ApiJson(input): ApiJson<CompanyTaskActiveInput>,
) -> Result<ApiJson<CompanyTask>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::company_tasks::set_active(&module(&state), &caller, &meta, path.task_id, input)
            .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/approvals/request-types/{request_type_id}/chain-tasks",
    tag = "tasks",
    operation_id = "listChainTasks",
    params(RequestTypePath),
    responses(
        (status = 200, description = "Every approval path of the type with its tasks.", body = ChainTasksList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_chain_tasks(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<RequestTypePath>,
) -> Result<ApiJson<ChainTasksList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::chain_tasks::list(&module(&state), &caller, path.request_type_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/approvals/chains/{chain_id}/tasks",
    tag = "tasks",
    operation_id = "setChainTasks",
    params(ChainPath),
    request_body = ChainTasksInput,
    responses(
        (status = 200, description = "The path with its new tasks.", body = ChainTasks),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_chain_tasks(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ChainPath>,
    ApiJson(input): ApiJson<ChainTasksInput>,
) -> Result<ApiJson<ChainTasks>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tasks::chain_tasks::set(&module(&state), &caller, &meta, path.chain_id, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/approvals/requests/{request_id}/tasks-after-approval",
    tag = "tasks",
    operation_id = "getTasksAfterApproval",
    params(RequestPath),
    responses(
        (status = 200, description = "What the approval will open, and for whom.", body = UpcomingTasks),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_tasks_after_approval(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<RequestPath>,
) -> Result<ApiJson<UpcomingTasks>, ApiError> {
    let caller = caller(&state, principal);
    let status =
        approvals::requests::status_for_reader(&engine(&state), &caller, path.request_id).await?;
    if status != RequestStatus::InApproval {
        return Ok(ApiJson(UpcomingTasks::none()));
    }
    Ok(ApiJson(
        tasks::upcoming::of_request(&module(&state), &caller.principal.tenant, path.request_id)
            .await?,
    ))
}
