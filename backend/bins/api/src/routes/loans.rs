//! `/v1/loans/*`: loans and salary advances (T-0122). Thin HTTP layer: every rule (permission
//! first, scope on the employee, the approvals request in the same transaction, audit) lives in the
//! `loans` crate. The approval decision itself goes through
//! `/v1/approvals/requests/{approval_request_id}`; installments are deducted by payroll runs.
//! Every endpoint needs an authenticated caller.

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::StatusCode;
use kernel::{PageRequest, SystemClock};
use loans::Loans;
use loans::loans::{EarlySettlement, Loan, LoanFilter, LoanInput, LoanPage, LoanStatus};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

pub(crate) fn module(state: &AppState) -> Loans {
    Loans::new(state.database.clone(), Arc::new(SystemClock))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct LoanPath {
    pub loan_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct LoanQuery {
    /// One employee's loans (needs read on him); omit for the whole company (scope ALL).
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<LoanStatus>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/loans",
    tag = "loans",
    operation_id = "listLoans",
    params(LoanQuery),
    responses(
        (status = 200, description = "Loans and advances with their schedule and balance, newest first.", body = LoanPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_loans(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<LoanQuery>,
) -> Result<ApiJson<LoanPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = LoanFilter {
        employee_id: query.employee_id,
        status: query.status,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::loans::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans",
    tag = "loans",
    operation_id = "requestLoan",
    request_body = LoanInput,
    responses(
        (status = 201, description = "The PENDING loan with its planned schedule; the approvals request is created in the same transaction.", body = Loan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn request_loan(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<LoanInput>,
) -> Result<(StatusCode, ApiJson<Loan>), ApiError> {
    let caller = caller(&state, principal);
    let created = loans::loans::request(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/loans/{loan_id}",
    tag = "loans",
    operation_id = "getLoan",
    params(LoanPath),
    responses(
        (status = 200, description = "The loan with its schedule, repaid and outstanding amounts.", body = Loan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_loan(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LoanPath>,
) -> Result<ApiJson<Loan>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::loans::get(&module(&state), &caller, path.loan_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/settle",
    tag = "loans",
    operation_id = "settleLoanEarly",
    params(LoanPath),
    responses(
        (status = 200, description = "Early settlement: the installments no payroll run holds are settled; the loan is COMPLETED when nothing is left.", body = EarlySettlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn settle_loan_early(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
) -> Result<ApiJson<EarlySettlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::loans::settle_early(&module(&state), &caller, &meta, path.loan_id).await?,
    ))
}
