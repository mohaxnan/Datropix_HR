//! Locked payslips that took another unpaid leave than is right today (T-0294): `/v1/payroll/late-unpaid-leave`. Thin HTTP layer over
//! `payroll::late_unpaid_leave`.

use axum::extract::State;
use kernel::PageRequest;
use payroll::late_unpaid_leave::{
    self, LateUnpaidLeave, LateUnpaidLeaveFilter, LateUnpaidLeaveInput, LateUnpaidLeavePage,
    LateUnpaidLeaveState,
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::payroll::{PayrollRunEmployeePath, caller, module};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct LateUnpaidLeaveQuery {
    /// OPEN (default) or LEFT.
    #[param(inline)]
    pub state: Option<LateUnpaidLeaveState>,
    pub legal_entity_id: Option<Uuid>,
    /// The month of the payslip (`YYYY-MM`).
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: Option<String>,
    pub employee_id: Option<Uuid>,
    /// Part of the name or the employee code (at most 100 characters).
    pub q: Option<String>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/late-unpaid-leave",
    tag = "payroll",
    operation_id = "listLateUnpaidLeave",
    params(LateUnpaidLeaveQuery),
    responses(
        (status = 200, description = "Locked payslips that took another unpaid leave than is right today, on days no attendance sheet settles. Nothing is taken by itself: correct the payslip, or leave the row with a reason.", body = LateUnpaidLeavePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_late_unpaid_leave(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<LateUnpaidLeaveQuery>,
) -> Result<ApiJson<LateUnpaidLeavePage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = LateUnpaidLeaveFilter {
        state: query.state,
        legal_entity_id: query.legal_entity_id,
        month: query.month,
        employee_id: query.employee_id,
        q: query.q,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        late_unpaid_leave::list(&module(&state), &caller, &filter, &page).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/payroll/late-unpaid-leave/{run_id}/{employee_id}/left",
    tag = "payroll",
    operation_id = "leaveLateUnpaidLeave",
    params(PayrollRunEmployeePath),
    request_body = LateUnpaidLeaveInput,
    responses(
        (status = 200, description = "The row, left as it was paid; open again by itself when its days or amount change.", body = LateUnpaidLeave),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn leave_late_unpaid_leave(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunEmployeePath>,
    ApiJson(input): ApiJson<LateUnpaidLeaveInput>,
) -> Result<ApiJson<LateUnpaidLeave>, ApiError> {
    let caller = caller(&state, principal);
    let place = (path.run_id, path.employee_id);
    Ok(ApiJson(
        late_unpaid_leave::leave(&module(&state), &caller, &meta, place, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/payroll/late-unpaid-leave/{run_id}/{employee_id}/left",
    tag = "payroll",
    operation_id = "takeBackLeftUnpaidLeave",
    params(PayrollRunEmployeePath),
    responses(
        (status = 200, description = "The row, open again.", body = LateUnpaidLeave),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn take_back_left_unpaid_leave(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunEmployeePath>,
) -> Result<ApiJson<LateUnpaidLeave>, ApiError> {
    let caller = caller(&state, principal);
    let place = (path.run_id, path.employee_id);
    Ok(ApiJson(
        late_unpaid_leave::take_back(&module(&state), &caller, &meta, place).await?,
    ))
}
