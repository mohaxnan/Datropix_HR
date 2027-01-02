//! `/v1/me/*`: employee self-service (T-0126). Thin HTTP layer: every rule lives in the crates —
//! the home summary in `selfservice`, own payslips in `payroll::payslips` (`*_own`), own
//! violations in `discipline::violations::list_own`. Every endpoint reads ONLY the caller's own
//! employee record (resolved from the session's membership, never from the request), so there is
//! no id of another employee to try. A member not linked to an employee gets empty answers.

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use discipline::Discipline;
use discipline::case::{StatementInput, ViolationTimeline};
use discipline::objections::{Objection, ObjectionInput};
use discipline::violations::{MyViolation, MyViolationPage, ViolationStatus};
use kernel::{PageRequest, SystemClock};
use payroll::Payroll;
use payroll::payments::PayslipPayment;
use payroll::payslip_pdf::{PayslipLanguage, PayslipPdf};
use payroll::payslips::{MyPayslipPage, Payslip};
use payroll::receipts::SalaryAnswerInput;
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
    .with_leavers(Arc::new(eos::leavers::KnownLeavers))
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

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct MyScheduleQuery {
    #[param(value_type = String, format = Date)]
    pub from: kernel::CivilDate,
    /// Inclusive; at most 62 days after `from`.
    #[param(value_type = String, format = Date)]
    pub to: kernel::CivilDate,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct MyMonthPath {
    /// `YYYY-MM`, at most the current month.
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: String,
}

#[utoipa::path(
    get,
    path = "/v1/me/attendance-months/{month}",
    tag = "me",
    operation_id = "getMyAttendanceMonth",
    params(MyMonthPath),
    responses(
        (status = 200, description = "The caller's month.", body = attendance::sheet::MyAttendanceMonth),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_my_attendance_month(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<MyMonthPath>,
) -> Result<ApiJson<attendance::sheet::MyAttendanceMonth>, ApiError> {
    let caller = caller(&state, principal);
    // With the sheets of the pay groups: his month is the one his salary counts (q1106-10).
    let module = super::time::time_module(&state);
    Ok(ApiJson(
        attendance::sheet::my_month(&module, &caller, &path.month).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/me/schedule",
    tag = "me",
    operation_id = "getMySchedule",
    params(MyScheduleQuery),
    responses(
        (status = 200, description = "One day per date.", body = attendance::roster::MySchedule),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_my_schedule(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<MyScheduleQuery>,
) -> Result<ApiJson<attendance::roster::MySchedule>, ApiError> {
    let caller = caller(&state, principal);
    let module = attendance::Attendance::new(
        state.database.clone(),
        Arc::new(SystemClock),
        Arc::new(leave::calendar::LeaveCalendar),
    );
    Ok(ApiJson(
        attendance::roster::my_schedule(&module, &caller, query.from, query.to).await?,
    ))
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
    post,
    path = "/v1/me/payslips/{run_id}/receipt",
    tag = "me",
    operation_id = "answerMySalaryReceipt",
    params(MyPayslipPath),
    request_body = SalaryAnswerInput,
    responses(
        (status = 200, description = "The caller says whether his own salary of this run arrived; the payment as it is now. Possible while `payment.can_answer` is true. RECEIVED cannot be taken back; NOT_RECEIVED is told to HR at once, is possible also after HR recorded a signed sheet, and he can still confirm later. The same answer again changes nothing. Needs payroll.payslip.read_own. 404 unknown run, not locked, or no payslip of the caller; 409 `expected_version` STALE when the record changed before the answer, `status` NOT_TRACKED; 400 `note` NOT_ALLOWED / TOO_LONG. Audited.", body = PayslipPayment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn answer_my_salary_receipt(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<MyPayslipPath>,
    ApiJson(input): ApiJson<SalaryAnswerInput>,
) -> Result<ApiJson<PayslipPayment>, ApiError> {
    let caller = caller(&state, principal);
    let module = payroll_module(&state);
    Ok(ApiJson(
        payroll::receipts::answer_own(&module, &caller, &meta, path.run_id, &input).await?,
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
    Ok(ApiJson(
        discipline::violations::list_own(&discipline_module(&state), &caller, query.status, &page)
            .await?,
    ))
}

fn discipline_module(state: &AppState) -> Discipline {
    Discipline::new(state.database.clone(), Arc::new(SystemClock))
        .with_penalty_wage(Arc::new(payroll::full_month::PenaltyWages))
        .with_penalty_runs(Arc::new(payroll::penalty_runs::HoldingRuns))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct MyViolationPath {
    pub violation_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/me/violations/{violation_id}",
    tag = "me",
    operation_id = "getMyViolation",
    params(MyViolationPath),
    responses(
        (status = 200, description = "One of the caller's own violations (the employee view); 404 for anyone else's.", body = MyViolation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_my_violation(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<MyViolationPath>,
) -> Result<ApiJson<MyViolation>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::case::get_own(&discipline_module(&state), &caller, path.violation_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/me/violations/{violation_id}/statement",
    tag = "me",
    operation_id = "submitMyViolationStatement",
    params(MyViolationPath),
    request_body = StatementInput,
    responses(
        (status = 200, description = "The caller's written statement (his defence) on a PENDING_APPROVAL violation; once only.", body = MyViolation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn submit_my_violation_statement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<MyViolationPath>,
    ApiJson(input): ApiJson<StatementInput>,
) -> Result<ApiJson<MyViolation>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::case::submit_statement(
            &discipline_module(&state),
            &caller,
            &meta,
            path.violation_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/me/violations/{violation_id}/acknowledge",
    tag = "me",
    operation_id = "acknowledgeMyViolation",
    params(MyViolationPath),
    responses(
        (status = 200, description = "The caller confirmed he read the decision (APPROVED only; repeating it changes nothing).", body = MyViolation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn acknowledge_my_violation(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<MyViolationPath>,
) -> Result<ApiJson<MyViolation>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::case::acknowledge(
            &discipline_module(&state),
            &caller,
            &meta,
            path.violation_id,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/me/violations/{violation_id}/objection",
    tag = "me",
    operation_id = "fileMyObjection",
    params(MyViolationPath),
    request_body = ObjectionInput,
    responses(
        (status = 201, description = "The objection, SUBMITTED. One per violation, APPROVED violations only, until `objection_deadline` (inclusive); later = 409 `objection_deadline: OBJECTION_DEADLINE_PASSED`.", body = Objection),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn file_my_objection(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<MyViolationPath>,
    ApiJson(input): ApiJson<ObjectionInput>,
) -> Result<(StatusCode, ApiJson<Objection>), ApiError> {
    let caller = caller(&state, principal);
    let filed = discipline::objections::file(
        &discipline_module(&state),
        &caller,
        &meta,
        path.violation_id,
        &input,
    )
    .await?;
    Ok((StatusCode::CREATED, ApiJson(filed)))
}

#[utoipa::path(
    post,
    path = "/v1/me/violations/{violation_id}/objection/withdraw",
    tag = "me",
    operation_id = "withdrawMyObjection",
    params(MyViolationPath),
    responses(
        (status = 200, description = "The objection, WITHDRAWN (only while SUBMITTED). The penalty then proceeds.", body = Objection),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn withdraw_my_objection(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<MyViolationPath>,
) -> Result<ApiJson<Objection>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::objections::withdraw(
            &discipline_module(&state),
            &caller,
            &meta,
            path.violation_id,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/me/violations/{violation_id}/timeline",
    tag = "me",
    operation_id = "getMyViolationTimeline",
    params(MyViolationPath),
    responses(
        (status = 200, description = "The ordered events of one of the caller's own violations; 404 for anyone else's. No investigation notes.", body = ViolationTimeline),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_my_violation_timeline(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<MyViolationPath>,
) -> Result<ApiJson<ViolationTimeline>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::case::timeline_own(&discipline_module(&state), &caller, path.violation_id)
            .await?,
    ))
}
