//! `/v1/payroll/months/*` (T-0202): what stops or spoils a salary before the run, and the step the month
//! is at; and where a run takes attendance from (T-0149). Thin HTTP layer over `payroll::month` and
//! `payroll::run_attendance`.

use axum::extract::State;
use payroll::month::{PayrollMonthCheck, PayrollMonthState};
use payroll::run_attendance::RunAttendance;
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::Authenticated;
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::payroll::{PayrollRunPath, module};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayrollMonthQuery {
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`.
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: String,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/months/check",
    tag = "payroll",
    operation_id = "getPayrollMonthCheck",
    params(PayrollMonthQuery),
    responses(
        (status = 200, description = "Everyone whose salary would not be paid, or not rightly, with all reasons and where each is repaired. Needs payroll.run.read. Uses the calculation itself and keeps nothing, with or without a run; takes as long as a calculation. 404 unknown legal entity.", body = PayrollMonthCheck),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_month_check(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PayrollMonthQuery>,
) -> Result<ApiJson<PayrollMonthCheck>, ApiError> {
    let caller = access::Caller {
        principal,
        access: state.access.as_ref(),
    };
    let module = module(&state);
    Ok(ApiJson(
        payroll::month::check(&module, &caller, query.legal_entity_id, &query.month).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/months/state",
    tag = "payroll",
    operation_id = "getPayrollMonthState",
    params(PayrollMonthQuery),
    responses(
        (status = 200, description = "The steps of the month, whom each waits for, and the next one. Needs payroll.run.read. Calculates nothing. 404 unknown legal entity.", body = PayrollMonthState),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_month_state(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PayrollMonthQuery>,
) -> Result<ApiJson<PayrollMonthState>, ApiError> {
    let caller = access::Caller {
        principal,
        access: state.access.as_ref(),
    };
    let module = module(&state);
    Ok(ApiJson(
        payroll::month::state(&module, &caller, query.legal_entity_id, &query.month).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/attendance",
    tag = "payroll",
    operation_id = "getPayrollRunAttendance",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "Where the run takes attendance from, the state of its attendance sheet, and what the sheet pays by itself. Needs payroll.run.read. Reads the last calculation. 404 unknown run.", body = RunAttendance),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_run_attendance(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<RunAttendance>, ApiError> {
    let caller = access::Caller {
        principal,
        access: state.access.as_ref(),
    };
    let module = module(&state);
    Ok(ApiJson(
        payroll::run_attendance::of_run(&module, &caller, path.run_id).await?,
    ))
}
