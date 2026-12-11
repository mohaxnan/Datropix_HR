//! `/v1/time/*`: shifts, shift assignments, punches (manual + biometric file import), daily
//! attendance, the monthly summary and attendance corrections (T-0120). Thin HTTP layer: every rule
//! (permission first, scope on the employee, the approvals request in the same transaction, audit)
//! lives in the `attendance` crate. Decisions, cancel and history of a correction go through
//! `/v1/approvals/requests/{approval_request_id}`. Every endpoint needs an authenticated caller.

use std::sync::Arc;

use access::Caller;
use attendance::Attendance;
use attendance::corrections::{
    AttendanceCorrection, AttendanceCorrectionPage, CorrectionFilter, CorrectionInput,
    CorrectionStatus,
};
use attendance::punches::{
    PunchImportInput, PunchImportResult, PunchInput, PunchPage, PunchRecord,
};
use attendance::report::{AttendanceSummary, EmployeeAttendance};
use attendance::shifts::{
    AssignmentFilter, Shift, ShiftAssignment, ShiftAssignmentInput, ShiftAssignmentList,
    ShiftDetails, ShiftInput, ShiftList,
};
use axum::extract::State;
use axum::http::StatusCode;
use kernel::{CivilDate, PageRequest, SystemClock};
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

/// The module with the leave calendar (approved leave + public holidays of the leave module).
fn module(state: &AppState) -> Attendance {
    Attendance::new(
        state.database.clone(),
        Arc::new(SystemClock),
        Arc::new(leave::calendar::LeaveCalendar),
    )
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ShiftPath {
    pub shift_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ShiftAssignmentPath {
    pub assignment_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct TimeEmployeePath {
    pub employee_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct CorrectionPath {
    pub correction_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ShiftAssignmentQuery {
    pub employee_id: Option<Uuid>,
    pub org_unit_id: Option<Uuid>,
    pub shift_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PunchQuery {
    pub employee_id: Uuid,
    /// First Saudi date (`YYYY-MM-DD`).
    #[param(value_type = String, format = Date)]
    pub from: CivilDate,
    /// Last Saudi date, inclusive; at most 62 days after `from`.
    #[param(value_type = String, format = Date)]
    pub to: CivilDate,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AttendanceRangeQuery {
    #[param(value_type = String, format = Date)]
    pub from: CivilDate,
    /// Inclusive; at most 62 days after `from`. Days are computed up to yesterday.
    #[param(value_type = String, format = Date)]
    pub to: CivilDate,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SummaryQuery {
    /// `YYYY-MM`.
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: String,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct CorrectionQuery {
    /// One employee (scope-checked). Omit: the whole company with a company-wide
    /// `time.attendance.read`, otherwise your own corrections.
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<CorrectionStatus>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

// --- shifts ---------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/time/shifts",
    tag = "time",
    operation_id = "listShifts",
    responses(
        (status = 200, description = "Every shift of the company, by code.", body = ShiftList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_shifts(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<ShiftList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::shifts::list(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/shifts",
    tag = "time",
    operation_id = "createShift",
    request_body = ShiftInput,
    responses(
        (status = 201, description = "The created shift.", body = Shift),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_shift(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<ShiftInput>,
) -> Result<(StatusCode, ApiJson<Shift>), ApiError> {
    let caller = caller(&state, principal);
    let created = attendance::shifts::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    put,
    path = "/v1/time/shifts/{shift_id}",
    tag = "time",
    operation_id = "updateShift",
    params(ShiftPath),
    request_body = ShiftDetails,
    responses(
        (status = 200, description = "The updated shift (past days are computed with it too).", body = Shift),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_shift(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ShiftPath>,
    ApiJson(input): ApiJson<ShiftDetails>,
) -> Result<ApiJson<Shift>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::shifts::update(&module(&state), &caller, &meta, path.shift_id, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/time/shift-assignments",
    tag = "time",
    operation_id = "listShiftAssignments",
    params(ShiftAssignmentQuery),
    responses(
        (status = 200, description = "Shift assignments, newest first (at most 1000).", body = ShiftAssignmentList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_shift_assignments(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ShiftAssignmentQuery>,
) -> Result<ApiJson<ShiftAssignmentList>, ApiError> {
    let caller = caller(&state, principal);
    let filter = AssignmentFilter {
        employee_id: query.employee_id,
        org_unit_id: query.org_unit_id,
        shift_id: query.shift_id,
    };
    Ok(ApiJson(
        attendance::shifts::list_assignments(&module(&state), &caller, filter).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/shift-assignments",
    tag = "time",
    operation_id = "createShiftAssignment",
    request_body = ShiftAssignmentInput,
    responses(
        (status = 201, description = "The created assignment.", body = ShiftAssignment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_shift_assignment(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<ShiftAssignmentInput>,
) -> Result<(StatusCode, ApiJson<ShiftAssignment>), ApiError> {
    let caller = caller(&state, principal);
    let created =
        attendance::shifts::create_assignment(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    delete,
    path = "/v1/time/shift-assignments/{assignment_id}",
    tag = "time",
    operation_id = "deleteShiftAssignment",
    params(ShiftAssignmentPath),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_shift_assignment(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ShiftAssignmentPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    attendance::shifts::delete_assignment(&module(&state), &caller, &meta, path.assignment_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- punches --------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/time/punches",
    tag = "time",
    operation_id = "listPunches",
    params(PunchQuery),
    responses(
        (status = 200, description = "An employee's punches between two Saudi dates, oldest first.", body = PunchPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_punches(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PunchQuery>,
) -> Result<ApiJson<PunchPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::punches::list(
            &module(&state),
            &caller,
            query.employee_id,
            query.from,
            query.to,
            &page,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/punches",
    tag = "time",
    operation_id = "createPunch",
    request_body = PunchInput,
    responses(
        (status = 201, description = "The recorded punch (source MANUAL).", body = PunchRecord),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_punch(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<PunchInput>,
) -> Result<(StatusCode, ApiJson<PunchRecord>), ApiError> {
    let caller = caller(&state, principal);
    let created = attendance::punches::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    post,
    path = "/v1/time/punches/import",
    tag = "time",
    operation_id = "importPunches",
    description = "Imports the common biometric export file: one punch per line, `employee code, timestamp, \
                   direction` (or `employee code, date, time, direction`), separated by `,` `;` or TAB; an \
                   optional header line. Timestamps in local Saudi time (`YYYY-MM-DD HH:MM[:SS]`, `YYYY/MM/DD`, \
                   `DD/MM/YYYY`) or RFC 3339; direction IN/OUT, I/O, 0/1, CHECK IN/CHECK OUT, C/IN/C/OUT. Valid \
                   lines are stored (a punch already stored is skipped), bad lines are reported by line number \
                   and code only.",
    request_body = PunchImportInput,
    responses(
        (status = 200, description = "What the import did.", body = PunchImportResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn import_punches(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<PunchImportInput>,
) -> Result<ApiJson<PunchImportResult>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::punches::import(&module(&state), &caller, &meta, &input).await?,
    ))
}

// --- attendance -----------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/time/employees/{employee_id}/attendance",
    tag = "time",
    operation_id = "getEmployeeAttendance",
    params(TimeEmployeePath, AttendanceRangeQuery),
    responses(
        (status = 200, description = "The employee's computed days (up to yesterday) and their totals.", body = EmployeeAttendance),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_employee_attendance(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<TimeEmployeePath>,
    ApiQuery(query): ApiQuery<AttendanceRangeQuery>,
) -> Result<ApiJson<EmployeeAttendance>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::report::employee_days(
            &module(&state),
            &caller,
            path.employee_id,
            query.from,
            query.to,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/time/attendance/summary",
    tag = "time",
    operation_id = "getAttendanceSummary",
    params(SummaryQuery),
    responses(
        (status = 200, description = "Monthly totals per employee in your scope, by employee id.", body = AttendanceSummary),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_attendance_summary(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<SummaryQuery>,
) -> Result<ApiJson<AttendanceSummary>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::report::monthly_summary(&module(&state), &caller, &query.month, &page).await?,
    ))
}

// --- corrections ----------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/time/corrections",
    tag = "time",
    operation_id = "listAttendanceCorrections",
    params(CorrectionQuery),
    responses(
        (status = 200, description = "A page of attendance corrections, newest work date first.", body = AttendanceCorrectionPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_attendance_corrections(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<CorrectionQuery>,
) -> Result<ApiJson<AttendanceCorrectionPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = CorrectionFilter {
        employee_id: query.employee_id,
        status: query.status,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::corrections::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/corrections",
    tag = "time",
    operation_id = "submitAttendanceCorrection",
    request_body = CorrectionInput,
    responses(
        (status = 201, description = "The correction, PENDING in its approval chain.", body = AttendanceCorrection),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn submit_attendance_correction(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<CorrectionInput>,
) -> Result<(StatusCode, ApiJson<AttendanceCorrection>), ApiError> {
    let caller = caller(&state, principal);
    let created = attendance::corrections::submit(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/time/corrections/{correction_id}",
    tag = "time",
    operation_id = "getAttendanceCorrection",
    params(CorrectionPath),
    responses(
        (status = 200, description = "The attendance correction.", body = AttendanceCorrection),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_attendance_correction(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<CorrectionPath>,
) -> Result<ApiJson<AttendanceCorrection>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::corrections::get(&module(&state), &caller, path.correction_id).await?,
    ))
}
