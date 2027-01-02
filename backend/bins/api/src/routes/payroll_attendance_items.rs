//! The deductions attendance and leave work out, as the company and each pay group set them (T-0280 S3d, migration 0135):
//! `/v1/payroll/attendance-items`. Thin HTTP layer over `payroll::attendance_items`.

use axum::extract::State;
use payroll::attendance_items::{
    self, AttendanceItem, AttendanceItemCheck, AttendanceItemCheckInput, AttendanceItemInput,
    AttendanceItemList,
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
pub struct AttendanceItemPath {
    /// `code` of the item.
    pub code: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AttendanceItemQuery {
    /// What is set for this pay group. Left out: for the company.
    pub pay_group_id: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/attendance-items",
    tag = "payroll",
    operation_id = "listAttendanceItems",
    params(AttendanceItemQuery),
    responses(
        (status = 200, description = "What is in force there, and which of it is inherited. Needs payroll.run.read.", body = AttendanceItemList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_attendance_items(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<AttendanceItemQuery>,
) -> Result<ApiJson<AttendanceItemList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance_items::list(&module(&state), &caller, query.pay_group_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/payroll/attendance-items/{code}",
    tag = "payroll",
    operation_id = "setAttendanceItem",
    params(AttendanceItemPath, AttendanceItemQuery),
    request_body = AttendanceItemInput,
    responses(
        (status = 200, description = "What is in force now.", body = AttendanceItem),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_attendance_item(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<AttendanceItemPath>,
    ApiQuery(query): ApiQuery<AttendanceItemQuery>,
    ApiJson(input): ApiJson<AttendanceItemInput>,
) -> Result<ApiJson<AttendanceItem>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        attendance_items::set(
            &module,
            &caller,
            &meta,
            &path.code,
            query.pay_group_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/attendance-items/{code}/base-check",
    tag = "payroll",
    operation_id = "checkAttendanceItemBase",
    params(AttendanceItemPath),
    request_body = AttendanceItemCheckInput,
    responses(
        (status = 200, description = "Every problem of the base, or of a whole formula of overtime, each with its place, and the whole formula in words; with `sample` also what the line would be for these amounts. Nothing is saved.", body = AttendanceItemCheck),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn check_attendance_item_base(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<AttendanceItemPath>,
    ApiJson(input): ApiJson<AttendanceItemCheckInput>,
) -> Result<ApiJson<AttendanceItemCheck>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance_items::check(&module(&state), &caller, &path.code, &input).await?,
    ))
}
