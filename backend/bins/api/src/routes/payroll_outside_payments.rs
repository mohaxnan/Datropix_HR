//! What was paid by hand outside a locked payroll run (T-0280 S3m-3): `/v1/payroll/runs/{run_id}/outside-payments`. Thin HTTP
//! layer over `payroll::outside_payments`. It records what a person handed over; nothing here sends money.

use axum::extract::State;
use payroll::outside_payments::{
    self, OutsidePaymentInput, OutsidePaymentTakeBackInput, OutsidePayments,
};

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath};
use crate::routes::AppState;
use crate::routes::payroll::{PayrollRunPath, module};

fn caller(state: &AppState, principal: access::Principal) -> access::Caller<'_> {
    access::Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/outside-payments",
    tag = "payroll",
    operation_id = "listOutsidePayments",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "What the payslips of a LOCKED run pay by hand outside it, by person and item, and which of it is recorded as paid (T-0280). People the run leaves out are here too. Everybody in one answer, with the sums. Nothing is paid until somebody records it. Needs payroll.run.read. 404 unknown run; 409 `status` RUN_NOT_LOCKED.", body = OutsidePayments),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_outside_payments(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<OutsidePayments>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        outside_payments::list(&module, &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/outside-payments/record",
    tag = "payroll",
    operation_id = "recordOutsidePayments",
    params(PayrollRunPath),
    request_body = OutsidePaymentInput,
    responses(
        (status = 200, description = "Records that these amounts were paid by hand: the whole list as it is now. All of them or none. The system sends no money, and no run, payslip or total changes. While a record stands the run is not reopened. Needs payroll.run.pay_outside; nobody records an amount of his own, the account owner excepted. 404 unknown run; 409 `status` RUN_NOT_LOCKED; the other refusals are in OutsidePaymentInput. Audited.", body = OutsidePayments),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn record_outside_payments(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<OutsidePaymentInput>,
) -> Result<ApiJson<OutsidePayments>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        outside_payments::record(&module, &caller, &meta, path.run_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/outside-payments/take-back",
    tag = "payroll",
    operation_id = "takeBackOutsidePayments",
    params(PayrollRunPath),
    request_body = OutsidePaymentTakeBackInput,
    responses(
        (status = 200, description = "Takes records back, with a reason: the whole list as it is now, these amounts due again, the records in `taken_back`. All of them or none. Needs payroll.run.pay_outside; nobody takes back a record of his own amount, the account owner excepted. 404 unknown run; 409 `status` RUN_NOT_LOCKED; the other refusals are in OutsidePaymentTakeBackInput. Audited.", body = OutsidePayments),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn take_back_outside_payments(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<OutsidePaymentTakeBackInput>,
) -> Result<ApiJson<OutsidePayments>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        outside_payments::take_back(&module, &caller, &meta, path.run_id, &input).await?,
    ))
}
