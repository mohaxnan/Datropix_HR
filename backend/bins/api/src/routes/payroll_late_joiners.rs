//! Who has months since he joined whose runs were locked without him (T-0280 S7): `/v1/payroll/runs/{run_id}/late-joiners`. Thin HTTP layer over
//! `payroll::late_joiners`.

use axum::extract::State;
use payroll::late_joiners::{
    self, LateJoinerDecisionInput, LateJoinerTakeBackInput, PayrollLateJoiner,
    PayrollLateJoinerList,
};

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath};
use crate::routes::AppState;
use crate::routes::payroll::{PayrollRunEmployeePath, PayrollRunPath, caller, module};

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/late-joiners",
    tag = "payroll",
    operation_id = "listPayrollLateJoiners",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "Who joined in a month whose run was locked without him, what it would have paid him, and what was decided: every month since he joined, at most 12 back.", body = PayrollLateJoinerList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_payroll_late_joiners(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<PayrollLateJoinerList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        late_joiners::list(&module(&state), &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/late-joiners/{employee_id}/decision",
    tag = "payroll",
    operation_id = "decidePayrollLateJoiner",
    params(PayrollRunEmployeePath),
    request_body = LateJoinerDecisionInput,
    responses(
        (status = 200, description = "The person with the decision.", body = PayrollLateJoiner),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn decide_payroll_late_joiner(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunEmployeePath>,
    ApiJson(input): ApiJson<LateJoinerDecisionInput>,
) -> Result<ApiJson<PayrollLateJoiner>, ApiError> {
    let caller = caller(&state, principal);
    let place = (path.run_id, path.employee_id);
    Ok(ApiJson(
        late_joiners::decide(&module(&state), &caller, &meta, place, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/late-joiners/{employee_id}/take-back",
    tag = "payroll",
    operation_id = "takeBackPayrollLateJoiner",
    params(PayrollRunEmployeePath),
    request_body = LateJoinerTakeBackInput,
    responses(
        (status = 200, description = "The whole list as it is now.", body = PayrollLateJoinerList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn take_back_payroll_late_joiner(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunEmployeePath>,
    ApiJson(input): ApiJson<LateJoinerTakeBackInput>,
) -> Result<ApiJson<PayrollLateJoinerList>, ApiError> {
    let caller = caller(&state, principal);
    let place = (path.run_id, path.employee_id);
    Ok(ApiJson(
        late_joiners::take_back(&module(&state), &caller, &meta, place, &input).await?,
    ))
}
