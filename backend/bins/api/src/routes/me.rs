//! `/v1/me/*`: employee self-service (T-0126). Thin HTTP layer: every rule lives in the crates —
//! the home summary in `selfservice`, own payslips in `payroll::payslips` (`*_own`), own
//! violations in `discipline::violations::list_own`. Every endpoint reads ONLY the caller's own
//! employee record (resolved from the session's membership, never from the request), so there is
//! no id of another employee to try. A member not linked to an employee gets empty answers.

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use discipline::Discipline;
use discipline::violations::{MyViolationPage, ViolationStatus};
use kernel::{PageRequest, SystemClock};
use payroll::Payroll;
use payroll::payslip_pdf::{PayslipLanguage, PayslipPdf};
use payroll::payslips::{MyPayslipPage, Payslip};
use selfservice::{MySummary, SelfService};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::letters::PdfDocument;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

fn payroll_module(state: &AppState) -> Payroll {
    Payroll::new(
        state.database.clone(),
        Arc::new(SystemClock),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    )
}

/// A payslip PDF as an attachment, never cached.
pub fn pdf_response(pdf: PayslipPdf) -> Result<Response, ApiError> {
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", pdf.file_name))
        .map_err(|_| ApiError(kernel::AppError::internal()))?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/pdf"),
            ),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        pdf.bytes,
    )
        .into_response())
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct MyPayslipPath {
    pub run_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PageQuery {
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PdfQuery {
    /// The PDF language (default `AR`).
    #[param(inline)]
    pub language: Option<PayslipLanguage>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct MyViolationQuery {
    #[param(inline)]
    pub status: Option<ViolationStatus>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/me/summary",
    tag = "me",
    operation_id = "getMySummary",
    responses(
        (status = 200, description = "The caller's employee home in one call. A section is null when the caller may not read it (or is not linked to an employee).", body = MySummary),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_my_summary(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<MySummary>, ApiError> {
    let caller = caller(&state, principal);
    let module = SelfService::new(state.database.clone(), Arc::new(SystemClock));
    Ok(ApiJson(selfservice::summary(&module, &caller).await?))
}

#[utoipa::path(
    get,
    path = "/v1/me/payslips",
    tag = "me",
    operation_id = "listMyPayslips",
    params(PageQuery),
    responses(
        (status = 200, description = "The caller's payslips of LOCKED payroll runs, newest month first (empty when not linked to an employee).", body = MyPayslipPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_my_payslips(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<MyPayslipPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::payslips::list_own(&payroll_module(&state), &caller, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/me/payslips/{run_id}",
    tag = "me",
    operation_id = "getMyPayslip",
    params(MyPayslipPath),
    responses(
        (status = 200, description = "The caller's payslip of a LOCKED run. 404 when the run is unknown, not locked, or has no payslip of the caller.", body = Payslip),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_my_payslip(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<MyPayslipPath>,
) -> Result<ApiJson<Payslip>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::payslips::get_own(&payroll_module(&state), &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/me/payslips/{run_id}/pdf",
    tag = "me",
    operation_id = "downloadMyPayslipPdf",
    params(MyPayslipPath, PdfQuery),
    responses(
        (status = 200, description = "The caller's payslip of a LOCKED run as a PDF (Arabic or English; attachment, not cached). 404 as for the JSON payslip. Audited.", content_type = "application/pdf", body = PdfDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_my_payslip_pdf(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<MyPayslipPath>,
    ApiQuery(query): ApiQuery<PdfQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let pdf = payroll::payslips::pdf_own(
        &payroll_module(&state),
        &caller,
        &meta,
        path.run_id,
        query.language.unwrap_or_default(),
    )
    .await?;
    pdf_response(pdf)
}

#[utoipa::path(
    get,
    path = "/v1/me/violations",
    tag = "me",
    operation_id = "listMyViolations",
    params(MyViolationQuery),
    responses(
        (status = 200, description = "The caller's own violations, newest first, pending ones included (read-only; empty when not linked to an employee). The employee view: no investigation notes or other HR-internal fields.", body = MyViolationPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_my_violations(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<MyViolationQuery>,
) -> Result<ApiJson<MyViolationPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    let module = Discipline::new(state.database.clone(), Arc::new(SystemClock));
    Ok(ApiJson(
        discipline::violations::list_own(&module, &caller, query.status, &page).await?,
    ))
}
