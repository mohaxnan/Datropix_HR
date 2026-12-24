//! `/v1/people/employee-views/*` — saved views of the employee list (card T-0239). The rules live
//! in `people::employee_views`; these handlers only translate HTTP.

use axum::extract::State;
use axum::http::StatusCode;
use people::employee_views::{EmployeeView, EmployeeViewInput, EmployeeViewList};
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
pub struct EmployeeViewPath {
    pub view_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct EmployeeViewVersionQuery {
    /// The `version` of the view the person saw. Another one now: 409 `expected_version`
    /// STALE_VERSION and nothing changes.
    pub expected_version: i32,
}

#[utoipa::path(
    get,
    path = "/v1/people/employee-views",
    tag = "people",
    operation_id = "listEmployeeViews",
    responses(
        (status = 200, description = "The caller's own saved views of the employee list, then those shared with the company, each by name. Needs people.employee.read at any scope. A view is applied through the list with the reader's own reach and rights.", body = EmployeeViewList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_employee_views(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<EmployeeViewList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::employee_views::list(&ctx(&state, &caller)).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employee-views",
    tag = "people",
    operation_id = "createEmployeeView",
    request_body = EmployeeViewInput,
    responses(
        (status = 201, description = "The saved view (version 1), the caller's own. Needs people.employee.read at any scope; `shared` needs people.employee.write for the whole company (403). 400 `filters.<name>` as the list answers it, `filters.q` NOT_ALLOWED (a search is never stored), `columns` / `sort.column` INVALID_VALUE or DUPLICATE, `name` TOO_MANY (50 views a person); 409 `name` DUPLICATE. Audited.", body = EmployeeView),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_employee_view(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<EmployeeViewInput>,
) -> Result<(StatusCode, ApiJson<EmployeeView>), ApiError> {
    let caller = caller(&state, principal);
    let created = people::employee_views::create(&ctx(&state, &caller), &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    put,
    path = "/v1/people/employee-views/{view_id}",
    tag = "people",
    operation_id = "updateEmployeeView",
    params(EmployeeViewPath, EmployeeViewVersionQuery),
    request_body = EmployeeViewInput,
    responses(
        (status = 200, description = "The view after the change (version + 1 when something changed). Only the caller's own view: 404 unknown (also another person's private view), 403 another person's shared view; 409 `expected_version` STALE_VERSION; otherwise as create. Audited.", body = EmployeeView),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_employee_view(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeeViewPath>,
    ApiQuery(query): ApiQuery<EmployeeViewVersionQuery>,
    ApiJson(input): ApiJson<EmployeeViewInput>,
) -> Result<ApiJson<EmployeeView>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::employee_views::update(
            &ctx(&state, &caller),
            &meta,
            path.view_id,
            query.expected_version,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/people/employee-views/{view_id}",
    tag = "people",
    operation_id = "deleteEmployeeView",
    params(EmployeeViewPath, EmployeeViewVersionQuery),
    responses(
        (status = 204, description = "Deleted. Only the caller's own view: 404 / 403 / 409 as for update. Audited."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_employee_view(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeeViewPath>,
    ApiQuery(query): ApiQuery<EmployeeViewVersionQuery>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    people::employee_views::delete(
        &ctx(&state, &caller),
        &meta,
        path.view_id,
        query.expected_version,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
