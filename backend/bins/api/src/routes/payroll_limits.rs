//! What the labor law asks for before a salary is cut (T-0229): who stops a run from being sent, court decisions
//! about the half of the wage, and the consent to take an attendance difference back. Thin HTTP layer over
//! `payroll::sending` and `payroll::deduction_limit`.

use axum::extract::State;
use axum::http::StatusCode;
use payroll::deduction_limit::{
    self, CourtDecision, CourtDecisionInput, CourtDecisionList, PayrollDifferenceConsentInput,
};
use payroll::runs::PayrollRun;
use payroll::sending::{self, PayrollSendingStops};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath};
use crate::routes::AppState;
use crate::routes::payroll::{PayrollEmployeePath, PayrollRunPath, module};

fn caller(state: &AppState, principal: access::Principal) -> access::Caller<'_> {
    access::Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct CourtDecisionPath {
    pub decision_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/sending-stops",
    tag = "payroll",
    operation_id = "listPayrollSendingStops",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "Who stops this run from being sent for approval, why, how much, and which typed entries can be split or moved. The law does not let the company send it as it is (reviewPayrollRun answers 409 `run` SENDING_STOPPED). `items` is empty when nobody does, before the first calculation and when the run was sent. `allowed_by_court` names, in every status, from whom more than half of the wage due is deducted with a court decision: show it to whoever approves the run. Needs payroll.run.read. 404 unknown run.", body = PayrollSendingStops),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_payroll_sending_stops(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<PayrollSendingStops>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sending::of_run(&module(&state), &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/attendance-differences/consent",
    tag = "payroll",
    operation_id = "recordAttendanceDifferenceConsent",
    params(PayrollRunPath),
    request_body = PayrollDifferenceConsentInput,
    responses(
        (status = 200, description = "The run. The date of the employee's written consent to take back one attendance difference (`waiting_differences` of getPayrollRunAttendance with CONSENT_MISSING) is recorded, for exactly this amount; calculate the run again to take it. Until then it waits and stays owed. `consent_on` null takes a wrong record back. The same date again changes nothing. Needs payroll.run.manage and payroll.run.edit_amounts. 404 unknown run; 403 `employee_id` OWN_PAYSLIP; 409 `status` RUN_NOT_OPEN, `amount` CHANGED (the difference is another one by now: read it again); 400 `month` INVALID_FORMAT, `consent_on` IN_THE_FUTURE. Audited.", body = PayrollRun),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn record_attendance_difference_consent(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<PayrollDifferenceConsentInput>,
) -> Result<ApiJson<PayrollRun>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        deduction_limit::record_consent(&module, &caller, &meta, path.run_id, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/employees/{employee_id}/court-decisions",
    tag = "payroll",
    operation_id = "listCourtDecisions",
    params(PayrollEmployeePath),
    responses(
        (status = 200, description = "The court decisions that allow more than half of the wage due to be deducted from this employee (Art. 93), the newest first, the ended ones too. Needs payroll.run.read. 404 unknown employee.", body = CourtDecisionList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_court_decisions(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollEmployeePath>,
) -> Result<ApiJson<CourtDecisionList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        deduction_limit::court_decisions(&module(&state), &caller, path.employee_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/employees/{employee_id}/court-decisions",
    tag = "payroll",
    operation_id = "createCourtDecision",
    params(PayrollEmployeePath),
    request_body = CourtDecisionInput,
    responses(
        (status = 201, description = "The recorded decision. It counts from the next time a run is sent or locked, until it is ended; it is never changed or deleted. Needs payroll.run.manage and payroll.run.edit_amounts. 404 unknown employee; 403 `employee_id` OWN_PAYSLIP; 409 `employee_id` DECISION_IN_FORCE (end that one first); 400 `reference` REQUIRED / TOO_LONG, `decided_on` IN_THE_FUTURE, `month_amount` ONE_OF_TWO / OUT_OF_RANGE, `share_bp` OUT_OF_RANGE. Audited without the reference.", body = CourtDecision),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_court_decision(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollEmployeePath>,
    ApiJson(input): ApiJson<CourtDecisionInput>,
) -> Result<(StatusCode, ApiJson<CourtDecision>), ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    let created =
        deduction_limit::create_court_decision(&module, &caller, &meta, path.employee_id, &input)
            .await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/court-decisions/{decision_id}/end",
    tag = "payroll",
    operation_id = "endCourtDecision",
    params(CourtDecisionPath),
    responses(
        (status = 200, description = "The decision, ended for good. Runs that are not locked keep to half of the wage due again: an approved run above it is refused at the lock. Ended already: nothing changes. Needs payroll.run.manage and payroll.run.edit_amounts. 404 unknown decision; 403 `employee_id` OWN_PAYSLIP. Audited.", body = CourtDecision),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn end_court_decision(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<CourtDecisionPath>,
) -> Result<ApiJson<CourtDecision>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        deduction_limit::end_court_decision(&module, &caller, &meta, path.decision_id).await?,
    ))
}
