//! `/v1/payroll/months/*` (T-0202): what stops or spoils a salary before the run, and the step the month
//! is at. Thin HTTP layer over `payroll::month`.

use axum::extract::State;
use payroll::month::{PayrollMonthCheck, PayrollMonthState};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::Authenticated;
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::AppState;
use crate::routes::payroll::module;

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
