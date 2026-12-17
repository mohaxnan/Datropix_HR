//! Who was paid from a locked payroll run (T-0150): `/v1/payroll/runs/{run_id}/payments` and
//! `/v1/payroll/payslips/{payslip_id}/payment-history`. Thin HTTP layer over `payroll::payments`. It records
//! payments that a person made; nothing here sends money.

use axum::extract::State;
use payroll::carry::{self, RunCarriedSalaries, SalaryCarryInput};
use payroll::payments::{
    self, RunPayments, SalaryPaymentHistory, SalaryPaymentInput, SalaryPaymentUndoInput,
};
use payroll::receipts::{self, SalaryReceiptInput};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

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

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PaidPayslipPath {
    pub payslip_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/payments",
    tag = "payroll",
    operation_id = "listRunPayments",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "Who was paid and who is still due in a LOCKED run, everybody in one answer, with the sums of these rows. Needs payroll.run.read. 404 unknown run; 409 `status` RUN_NOT_LOCKED. A run locked before payments were recorded answers `summary.state` NOT_TRACKED and nobody.", body = RunPayments),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_run_payments(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<RunPayments>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payments::list(&module(&state), &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/payments/record",
    tag = "payroll",
    operation_id = "recordRunPayments",
    params(PayrollRunPath),
    request_body = SalaryPaymentInput,
    responses(
        (status = 200, description = "Records that these people were paid, each his whole net pay: the changed rows and the new sums of the run. All of them or nobody. The system sends no money. Needs payroll.run.manage; nobody records his own salary. 404 unknown run; 409 `status` RUN_NOT_LOCKED / NOT_TRACKED; the other refusals are in SalaryPaymentInput. Audited.", body = RunPayments),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn record_run_payments(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<SalaryPaymentInput>,
) -> Result<ApiJson<RunPayments>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payments::record(&module(&state), &caller, &meta, path.run_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/payments/undo",
    tag = "payroll",
    operation_id = "undoRunPayments",
    params(PayrollRunPath),
    request_body = SalaryPaymentUndoInput,
    responses(
        (status = 200, description = "Takes recorded payments back, with a reason: the changed rows, due again, and the new sums of the run. All of them or none. Needs payroll.run.manage; nobody undoes the payment of his own salary. Refusals as for recording. Audited.", body = RunPayments),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn undo_run_payments(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<SalaryPaymentUndoInput>,
) -> Result<ApiJson<RunPayments>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payments::undo(&module(&state), &caller, &meta, path.run_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/payments/received",
    tag = "payroll",
    operation_id = "recordSignedSalarySheet",
    params(PayrollRunPath),
    request_body = SalaryReceiptInput,
    responses(
        (status = 200, description = "Records the sheet these people signed: their money arrived. The changed rows and the new sums of the run; all of them or nobody. Needs payroll.run.manage; nobody records the receipt of his own salary here. 404 unknown run; 409 `status` RUN_NOT_LOCKED / NOT_TRACKED; the other refusals are in SalaryReceiptInput. Audited.", body = RunPayments),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn record_signed_salary_sheet(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<SalaryReceiptInput>,
) -> Result<ApiJson<RunPayments>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        receipts::record_sheet(&module(&state), &caller, &meta, path.run_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/payments/received/undo",
    tag = "payroll",
    operation_id = "undoSignedSalarySheet",
    params(PayrollRunPath),
    request_body = SalaryPaymentUndoInput,
    responses(
        (status = 200, description = "Takes recorded sheets back, with a reason: each payment is again what it was, also NOT_RECEIVED when the employee had said so. The changed rows and the new sums; all of them or none. Needs payroll.run.manage. 409 `payslips[n]` RECEIVED_BY_EMPLOYEE: what the employee confirmed himself stays. The other refusals as for recording. Audited.", body = RunPayments),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn undo_signed_salary_sheet(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<SalaryPaymentUndoInput>,
) -> Result<ApiJson<RunPayments>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        receipts::undo_sheet(&module(&state), &caller, &meta, path.run_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/payments/carry",
    tag = "payroll",
    operation_id = "carryRunSalaries",
    params(PayrollRunPath),
    request_body = SalaryCarryInput,
    responses(
        (status = 200, description = "Puts unpaid salaries with the next one: they are paid together with the next open run of the legal entity, beside its net pay and in none of its totals. The changed rows and the new sums; a salary of an earlier month that moves on from this run is no longer in the answer. All of them or nobody. Needs payroll.run.manage; nobody does it for his own salary. 404 unknown run; 409 `status` RUN_NOT_LOCKED / NOT_TRACKED / NO_OPEN_RUN (the next run was sent or locked: pay it alone); the other refusals are in SalaryCarryInput. Audited.", body = RunPayments),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn carry_run_salaries(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<SalaryCarryInput>,
) -> Result<ApiJson<RunPayments>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        carry::carry(&module(&state), &caller, &meta, path.run_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/payments/carry/undo",
    tag = "payroll",
    operation_id = "undoCarriedRunSalaries",
    params(PayrollRunPath),
    request_body = SalaryPaymentUndoInput,
    responses(
        (status = 200, description = "Takes salaries of this run back from the next one, with a reason: due again in this month. The changed rows and the new sums; all of them or none. Needs payroll.run.manage. 409 `payslips[n]` CARRY_FIXED when the later run was sent for approval or locked, STALE when the salary does not go with a later one. The other refusals as for recording. Audited.", body = RunPayments),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn undo_carried_run_salaries(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<SalaryPaymentUndoInput>,
) -> Result<ApiJson<RunPayments>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        carry::undo(&module(&state), &caller, &meta, path.run_id, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/carried-salaries",
    tag = "payroll",
    operation_id = "listCarriedSalaries",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "Unpaid salaries of earlier months that are paid with this run, for the run page and the approver: in none of the totals of the run, and no reason to calculate it again. Any status of the run. Needs payroll.run.read. 404 unknown run.", body = RunCarriedSalaries),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_carried_salaries(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<RunCarriedSalaries>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        carry::of_run(&module(&state), &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/payslips/{payslip_id}/payment-history",
    tag = "payroll",
    operation_id = "getPayslipPaymentHistory",
    params(PaidPayslipPath),
    responses(
        (status = 200, description = "The payment of one payslip now, and every step so far, the newest first. Needs payroll.run.read. 404 unknown payslip; 409 `status` RUN_NOT_LOCKED / NOT_TRACKED.", body = SalaryPaymentHistory),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payslip_payment_history(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PaidPayslipPath>,
) -> Result<ApiJson<SalaryPaymentHistory>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payments::history(&module(&state), &caller, path.payslip_id).await?,
    ))
}
