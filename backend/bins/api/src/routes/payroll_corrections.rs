//! The corrections of locked payslips (T-0203): `/v1/payroll/runs/{run_id}/payslips/{employee_id}/corrections`
//! and `/v1/payroll/payslip-corrections`. Thin HTTP layer over `payroll::corrections`.

use axum::extract::State;
use axum::http::StatusCode;
use payroll::corrections::{
    self, PayslipCorrection, PayslipCorrectionCancelInput, PayslipCorrectionDraft,
    PayslipCorrectionInput, PayslipCorrectionList, PayslipCorrectionPreview,
};
use payroll::sick_review::{self, UnderpaidSickLeaveList};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::me::PdfQuery;
use crate::routes::payroll::{PayslipPath, module};

fn caller(state: &AppState, principal: access::Principal) -> access::Caller<'_> {
    access::Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PayslipCorrectionPath {
    pub correction_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/payslips/{employee_id}/corrections",
    tag = "payroll",
    operation_id = "listPayslipCorrections",
    params(PayslipPath),
    responses(
        (status = 200, description = "The corrections of one payslip, the first one first, the cancelled ones too. Needs payroll.run.read. 404 unknown run or no payslip of that employee.", body = PayslipCorrectionList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_payslip_corrections(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayslipPath>,
) -> Result<ApiJson<PayslipCorrectionList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        corrections::list(&module(&state), &caller, path.run_id, path.employee_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/payslips/{employee_id}/corrections/preview",
    tag = "payroll",
    operation_id = "previewPayslipCorrection",
    params(PayslipPath),
    request_body = PayslipCorrectionDraft,
    responses(
        (status = 200, description = "Paid, right and difference as the draft would store them; nothing is stored. Needs payroll.run.manage. 404 unknown run or no payslip of that employee; 403 `employee_id` OWN_PAYSLIP; 409 `status` NOT_LOCKED, `draft.start_from` NOT_IN_RUN / NO_CONTRACT (the month cannot be calculated again for him: start from PAID) / WAGE_UNKNOWN (start from DATA); 400 `draft.lines[n].code` NOT_ALLOWED / ONE_VALUE / DUPLICATE / USE_SHEET (the payslip used a confirmed attendance sheet: correct the day there), `.days` / `.minutes` / `.amount` OUT_OF_RANGE, `.minutes` NEEDS_DATA, `draft.keep[n]` INVALID_FORMAT / ALSO_IN_LINES.", body = PayslipCorrectionPreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_payslip_correction(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayslipPath>,
    ApiJson(draft): ApiJson<PayslipCorrectionDraft>,
) -> Result<ApiJson<PayslipCorrectionPreview>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        corrections::preview(&module, &caller, path.run_id, path.employee_id, &draft).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/payslips/{employee_id}/corrections",
    tag = "payroll",
    operation_id = "createPayslipCorrection",
    params(PayslipPath),
    request_body = PayslipCorrectionInput,
    responses(
        (status = 201, description = "The stored correction. The payslip and its run do not change; the next calculation of an open run of a later month takes the difference as its own line. A later run that is calculated and not sent is marked needs_recalculation; one that was sent is left alone. Needs payroll.run.manage and payroll.run.edit_amounts. The errors of the preview, and: 409 `check` CHANGED, `draft` NO_DIFFERENCE, `employee_id` TOO_MANY; 400 `reason` OUT_OF_RANGE, `consent_on` REQUIRED / NOT_ALLOWED / IN_THE_FUTURE. Audited.", body = PayslipCorrection),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_payslip_correction(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayslipPath>,
    ApiJson(input): ApiJson<PayslipCorrectionInput>,
) -> Result<(StatusCode, ApiJson<PayslipCorrection>), ApiError> {
    let caller = caller(&state, principal);
    let (run, employee) = (path.run_id, path.employee_id);
    let created =
        corrections::create(&module(&state), &caller, &meta, run, employee, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/payslip-corrections",
    tag = "payroll",
    operation_id = "listOpenPayslipCorrections",
    responses(
        (status = 200, description = "Every correction of the company that locked runs have not settled in full, the oldest month first (at most 1000), also of people who left. Needs payroll.run.read.", body = PayslipCorrectionList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_open_payslip_corrections(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<PayslipCorrectionList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(corrections::open(&module(&state), &caller).await?))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/underpaid-sick-leave",
    tag = "payroll",
    operation_id = "listUnderpaidSickLeave",
    responses(
        (status = 200, description = "The locked payslips that took more for sick leave than Art. 117 allows (its year starts with the first sick leave) and are not corrected yet, the oldest month first, also of people who left. Reads only: HR corrects each one with a payslip correction. Needs payroll.run.read.", body = UnderpaidSickLeaveList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_underpaid_sick_leave(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<UnderpaidSickLeaveList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(sick_review::list(&module(&state), &caller).await?))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/payslip-corrections/{correction_id}/cancel",
    tag = "payroll",
    operation_id = "cancelPayslipCorrection",
    params(PayslipCorrectionPath),
    request_body = PayslipCorrectionCancelInput,
    responses(
        (status = 200, description = "The correction, closed without a run; it stays in the list and no run pays or takes it any more. MISTAKE: only the last one of a payslip, and only while no sent, approved or locked run has a part of it. FINAL_SETTLEMENT: HR entered what was still owed in the final settlement of an employee who left; what locked runs settled stays settled. Needs payroll.run.manage and payroll.run.edit_amounts. 404 unknown; 403 `employee_id` OWN_PAYSLIP; 409 `status` CANCELLED (closed already) / IN_SENT_RUN, `seq` LATER_CORRECTION, `reason` NOT_LEFT / NOTHING_OWED. Audited.", body = PayslipCorrection),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn cancel_payslip_correction(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayslipCorrectionPath>,
    ApiJson(input): ApiJson<PayslipCorrectionCancelInput>,
) -> Result<ApiJson<PayslipCorrection>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        corrections::cancel(
            &module(&state),
            &caller,
            &meta,
            path.correction_id,
            input.reason,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/payslip-corrections/{correction_id}/pdf",
    tag = "payroll",
    operation_id = "downloadPayslipCorrectionPdf",
    params(PayslipCorrectionPath, PdfQuery),
    responses(
        (status = 200, description = "The paper of a correction (A4 PDF, attachment, not cached): paid, right and difference of every changed line, the totals, the reason, which run settles it, places to sign. Says so while it is not settled in full, or cancelled. Needs payroll.run.read. 404 unknown. Audited.", content_type = "application/pdf", body = crate::routes::letters::PdfDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_payslip_correction_pdf(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayslipCorrectionPath>,
    ApiQuery(query): ApiQuery<PdfQuery>,
) -> Result<axum::response::Response, ApiError> {
    let caller = caller(&state, principal);
    let language = query.language.unwrap_or_default();
    let module = module(&state);
    let pdf = corrections::pdf(&module, &caller, &meta, path.correction_id, language).await?;
    crate::routes::me::pdf_response(pdf)
}
