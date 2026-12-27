//! Months close in order (T-0244 slice 5): `/v1/payroll/runs/{run_id}/skip` and `…/unskip`. Thin HTTP layer
//! over `payroll::month_order`; the refusal of a new run while an earlier month is open lives in
//! `payroll::runs::create` (`POST /v1/payroll/runs`, 409 `month` PREVIOUS_UNCLOSED).

use axum::extract::State;
use payroll::month_order::{self, PayrollRunSkipInput};
use payroll::runs::PayrollRun;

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
    post,
    path = "/v1/payroll/runs/{run_id}/skip",
    tag = "payroll",
    operation_id = "skipPayrollRun",
    params(PayrollRunPath),
    request_body = PayrollRunSkipInput,
    responses(
        (status = 200, description = "The run, SKIPPED with `skipped_at` and `skip_reason`: no salary run for this month. What a calculation held (loan installments, penalties, refunds, custody charges) is free again and its payslips are gone. Each loan of the legal entity's people with an installment due in this month moves that one and every later one one month on, so the next month deducts only its own installment (each moved loan gets a new schedule version and its employee is told); a loan with nothing due this month is untouched, so skipping the same month again never moves a schedule twice. The next month's run can then be created. Needs payroll.run.manage. 400 `reason` LENGTH (10-300 characters); 404 unknown run; 409 `status` RUN_NOT_OPEN (sent, approved, locked or skipped already) or WAS_SENT (it was sent for approval before); 409 `run` HAS_ENTRIES (delete its entries first); 409 `month` LATER_RUN_EXISTS (the legal entity has a run of a later month). Audited with the reason.", body = PayrollRun),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn skip_payroll_run(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<PayrollRunSkipInput>,
) -> Result<ApiJson<PayrollRun>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        month_order::skip(&module(&state), &caller, &meta, path.run_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/unskip",
    tag = "payroll",
    operation_id = "unskipPayrollRun",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "The run, DRAFT again (the skip is taken back). Loan installments moved by the skip stay where they are; reschedule a loan by hand if wanted. Needs payroll.run.manage. 404 unknown run; 409 `status` NOT_SKIPPED; 409 `month` LATER_RUN_EXISTS (the legal entity has a run of a later month). Audited.", body = PayrollRun),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn unskip_payroll_run(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<PayrollRun>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        month_order::unskip(&module(&state), &caller, &meta, path.run_id).await?,
    ))
}
