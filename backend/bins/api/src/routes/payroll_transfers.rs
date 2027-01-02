//! Salaries of a locked run that are paid together (T-0261): `/v1/payroll/runs/{run_id}/payment-blocks`,
//! `/v1/payroll/runs/{run_id}/transfers`, `/v1/payroll/transfers` and below. Thin HTTP layer over `payroll::transfers`. It records
//! what a person did at the bank or by hand; nothing here sends money.

use axum::extract::State;
use axum::response::Response;
use kernel::{CivilDate, PageRequest};
use payroll::payment_blocks::{RunPaymentBlocks, SalaryPaymentWay};
use payroll::transfers::{
    self, PayrollTransferCancelInput, PayrollTransferDayInput, PayrollTransferDetail,
    PayrollTransferInput, PayrollTransferPage, PayrollTransferPayInput, PayrollTransferResult,
    PayrollTransferState, TransferFilter,
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::payroll::{PayrollRunPath, module};
use crate::routes::reports::{XlsxWorkbook, xlsx_attachment};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PayrollTransferPath {
    pub transfer_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayrollTransferListQuery {
    pub run_id: Option<Uuid>,
    pub legal_entity_id: Option<Uuid>,
    pub pay_group_id: Option<Uuid>,
    /// The month of the run, `YYYY-MM`.
    pub month: Option<String>,
    pub way: Option<SalaryPaymentWay>,
    pub state: Option<PayrollTransferState>,
    /// From this day on, the day itself too: when it was paid, else the planned day, else the day it was made.
    pub from: Option<CivilDate>,
    /// Up to this day, as `from`.
    pub to: Option<CivilDate>,
    /// The number of the transfer (`12` or `#12`), or a part of the name of its pay group or of its `reference`; up to 100 characters, else 400 `q` TOO_LONG.
    pub q: Option<String>,
    /// Page size; default 50.
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PaymentBlockFileQuery {
    pub way: SalaryPaymentWay,
}

fn caller(state: &AppState, principal: access::Principal) -> access::Caller<'_> {
    access::Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/payment-blocks",
    tag = "payroll",
    operation_id = "getRunPaymentBlocks",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "The salaries of a LOCKED run by way of payment, with the transfers of each and how the sums lead to the net of the run (T-0261). Needs payroll.run.read, or a role in the pay group of the run. 404 unknown run; 409 `status` RUN_NOT_LOCKED.", body = RunPaymentBlocks),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_run_payment_blocks(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<RunPaymentBlocks>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        transfers::blocks(&module, &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/payment-blocks/export",
    tag = "payroll",
    operation_id = "exportRunPaymentBlock",
    params(PayrollRunPath, PaymentBlockFileQuery),
    responses(
        (status = 200, description = "One block of getRunPaymentBlocks as an Excel workbook (attachment, not cached): its people in the same order and their sum. Account and identity numbers stand masked to the last 4, only for readers with people.employee.read for the whole company; the columns are empty for others. Needs payroll.run.read and payroll.run.export, or a role in the pay group that exports. 404 unknown run; 409 `status` RUN_NOT_LOCKED; 400 `way` EMPTY (nobody is in that block). Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_run_payment_block(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiQuery(query): ApiQuery<PaymentBlockFileQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    let file =
        reports::payment_block::export(&module, &caller, &meta, path.run_id, query.way).await?;
    xlsx_attachment(&file.file_name, file.bytes)
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/transfers",
    tag = "payroll",
    operation_id = "createPayrollTransfer",
    params(PayrollRunPath),
    request_body = PayrollTransferInput,
    responses(
        (status = 200, description = "Prepares a transfer of a block, or records it as paid at once: all of its people or nobody, without the caller himself. Each paid salary is recorded as by recordRunPayments. Needs payroll.run.manage, or a role in the pay group that records payments. 404 unknown run; 409 `status` RUN_NOT_LOCKED / NOT_TRACKED; the other refusals are in PayrollTransferInput. Audited.", body = PayrollTransferResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_payroll_transfer(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<PayrollTransferInput>,
) -> Result<ApiJson<PayrollTransferResult>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        transfers::create(&module, &caller, &meta, path.run_id, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/transfers",
    tag = "payroll",
    operation_id = "listPayrollTransfers",
    params(PayrollTransferListQuery),
    responses(
        (status = 200, description = "The log of transfers of all runs the caller may see, the newest first, the cancelled ones too. Salaries recorded before there were transfers are not in it. Needs payroll.run.read, or a role in a pay group for the transfers of its runs.", body = PayrollTransferPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_payroll_transfers(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PayrollTransferListQuery>,
) -> Result<ApiJson<PayrollTransferPage>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = TransferFilter {
        run_id: query.run_id,
        legal_entity_id: query.legal_entity_id,
        pay_group_id: query.pay_group_id,
        month: query.month,
        way: query.way,
        state: query.state,
        from: query.from,
        to: query.to,
        q: query.q,
    };
    Ok(ApiJson(
        transfers::list(&module, &caller, &filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/transfers/{transfer_id}",
    tag = "payroll",
    operation_id = "getPayrollTransfer",
    params(PayrollTransferPath),
    responses(
        (status = 200, description = "A transfer with everybody it has or had. Needs payroll.run.read, or a role in the pay group of the run. 404 unknown transfer.", body = PayrollTransferDetail),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_transfer(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollTransferPath>,
) -> Result<ApiJson<PayrollTransferDetail>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        transfers::get(&module, &caller, path.transfer_id).await?,
    ))
}

#[utoipa::path(
    patch,
    path = "/v1/payroll/transfers/{transfer_id}",
    tag = "payroll",
    operation_id = "changePayrollTransferDay",
    params(PayrollTransferPath),
    request_body = PayrollTransferDayInput,
    responses(
        (status = 200, description = "Another planned day for a PREPARED transfer. Needs payroll.run.manage, or a role in the pay group that records payments. 404 unknown transfer; 409 `state` NOT_PREPARED. Audited.", body = PayrollTransferResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn change_payroll_transfer_day(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollTransferPath>,
    ApiJson(input): ApiJson<PayrollTransferDayInput>,
) -> Result<ApiJson<PayrollTransferResult>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        transfers::change_day(&module, &caller, &meta, path.transfer_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/transfers/{transfer_id}/cancel",
    tag = "payroll",
    operation_id = "cancelPayrollTransfer",
    params(PayrollTransferPath),
    request_body = PayrollTransferCancelInput,
    responses(
        (status = 200, description = "Cancels a PREPARED or PAID transfer with a reason: every salary of it is to be paid again, a loan paid with one waits again, and the transfer stays in the log. All of it or nothing. Needs payroll.run.manage, or a role in the pay group that records payments. 404 unknown transfer; 409 `state` CANCELLED; 409 `acknowledge_bank_file` BANK_FILE_EXPORTED (see the input); 409 `people[<employee id>]` RECEIVED_BY_EMPLOYEE, RECEIPT_RECORDED (take the signed sheet back first), LOAN_REPAID; 400 `people` OWN_SALARY (a paid one has the caller's own salary). Audited.", body = PayrollTransferResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn cancel_payroll_transfer(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollTransferPath>,
    ApiJson(input): ApiJson<PayrollTransferCancelInput>,
) -> Result<ApiJson<PayrollTransferResult>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        transfers::cancel(&module, &caller, &meta, path.transfer_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/transfers/{transfer_id}/pay",
    tag = "payroll",
    operation_id = "payPayrollTransfer",
    params(PayrollTransferPath),
    request_body = PayrollTransferPayInput,
    responses(
        (status = 200, description = "Marks a PREPARED transfer paid, with the day and a reason. The caller's own salary leaves it, stays to be paid, and is named in the answer. Needs payroll.run.manage, or a role in the pay group that records payments. 404 unknown transfer; 409 `state` NOT_PREPARED; 409 `people` OWN_SALARY_IN_FILE: the bank file of it was made with the caller's own salary in it, so somebody else marks it paid (then PAY is not in `allowed_actions` either); 400 `people` OWN_SALARY (it has only himself), `way` CASH_NOT_EXEMPT. The same answer for the same save sent again. Audited.", body = PayrollTransferResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn pay_payroll_transfer(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollTransferPath>,
    ApiJson(input): ApiJson<PayrollTransferPayInput>,
) -> Result<ApiJson<PayrollTransferResult>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        transfers::pay(&module, &caller, &meta, path.transfer_id, &input).await?,
    ))
}
