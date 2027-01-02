//! T-0207 slice 2: overtime requests (`attendance::overtime_request`). HTTP only; every rule and right is in
//! the module.

use attendance::overtime_request::{
    self, OvertimePreviewQuery, OvertimeRequest, OvertimeRequestFilter, OvertimeRequestInput,
    OvertimeRequestPage, OvertimeRequestPreview, OvertimeRequestStatus,
    OvertimeRequestWithdrawInput,
};
use axum::extract::State;
use axum::http::StatusCode;
use kernel::{CivilDate, PageRequest};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::time::{caller, module, time_module};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct OvertimeRequestPath {
    pub overtime_request_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct OvertimeRequestQuery {
    /// One employee (scope-checked). Omit: the whole company with a company-wide
    /// `time.attendance.read`, otherwise your own.
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<OvertimeRequestStatus>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct OvertimeRequestPreviewQuery {
    /// Omit for yourself.
    pub employee_id: Option<Uuid>,
    #[param(value_type = String, format = Date)]
    pub work_date: CivilDate,
    /// Omit: only the day is answered.
    pub minutes: Option<i64>,
}

#[utoipa::path(
    get,
    path = "/v1/time/overtime-requests",
    tag = "time",
    operation_id = "listOvertimeRequests",
    params(OvertimeRequestQuery),
    responses(
        (status = 200, description = "A page of overtime requests, newest work date first.", body = OvertimeRequestPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_overtime_requests(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<OvertimeRequestQuery>,
) -> Result<ApiJson<OvertimeRequestPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = OvertimeRequestFilter {
        employee_id: query.employee_id,
        status: query.status,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        overtime_request::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/overtime-requests",
    tag = "time",
    operation_id = "submitOvertimeRequest",
    request_body = OvertimeRequestInput,
    responses(
        (status = 201, description = "The overtime request, PENDING in its approval chain. 400 `work_date` TOO_FAR_AHEAD / NOT_COUNTED / ON_LEAVE; `minutes` INVALID_VALUE / BELOW_MINIMUM; `reason` INVALID_VALUE. 409 `work_date` ALREADY_ASKED.", body = OvertimeRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn submit_overtime_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<OvertimeRequestInput>,
) -> Result<(StatusCode, ApiJson<OvertimeRequest>), ApiError> {
    let caller = caller(&state, principal);
    let created = overtime_request::submit(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/time/overtime-requests/preview",
    tag = "time",
    operation_id = "previewOvertimeRequest",
    params(OvertimeRequestPreviewQuery),
    responses(
        (status = 200, description = "What attendance counted on the day, whether the request would be accepted, and how it reaches the salary. Nothing is stored.", body = OvertimeRequestPreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_overtime_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<OvertimeRequestPreviewQuery>,
) -> Result<ApiJson<OvertimeRequestPreview>, ApiError> {
    let caller = caller(&state, principal);
    let query = OvertimePreviewQuery {
        employee_id: query.employee_id,
        work_date: query.work_date,
        minutes: query.minutes,
    };
    Ok(ApiJson(
        overtime_request::preview(&time_module(&state), &caller, &query).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/time/overtime-requests/{overtime_request_id}",
    tag = "time",
    operation_id = "getOvertimeRequest",
    params(OvertimeRequestPath),
    responses(
        (status = 200, description = "The overtime request.", body = OvertimeRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_overtime_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<OvertimeRequestPath>,
) -> Result<ApiJson<OvertimeRequest>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        overtime_request::get(&module(&state), &caller, path.overtime_request_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/overtime-requests/{overtime_request_id}/withdrawal",
    tag = "time",
    operation_id = "withdrawOvertimeRequest",
    params(OvertimeRequestPath),
    request_body = OvertimeRequestWithdrawInput,
    responses(
        (status = 200, description = "The overtime request, WITHDRAWN: what was accepted on its day waits for HR again; on a confirmed sheet that is a difference. Sent again: the same answer. 403 `overtime_request_id` OWN_RECORD for your own from its day on; 409 `status` NOT_APPROVED (cancel a waiting one in its approval request).", body = OvertimeRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn withdraw_overtime_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<OvertimeRequestPath>,
    ApiJson(input): ApiJson<OvertimeRequestWithdrawInput>,
) -> Result<ApiJson<OvertimeRequest>, ApiError> {
    let caller = caller(&state, principal);
    let id = path.overtime_request_id;
    Ok(ApiJson(
        overtime_request::withdraw(&time_module(&state), &caller, &meta, id, &input).await?,
    ))
}
