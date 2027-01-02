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
use attendance::patterns::{WorkPattern, WorkPatternInput, WorkPatternList};
use attendance::punches::{
    PunchImportInput, PunchImportResult, PunchInput, PunchPage, PunchRecord,
};
use attendance::report::{AttendanceSummary, EmployeeAttendance};
use attendance::roster::{
    Roster, RosterChangeInput, RosterChangeResult, RosterDiscardResult, RosterExport, RosterFilter,
    RosterPublishInput, RosterPublishPreview, RosterPublishResult, RosterScopeInput,
    RosterUnpublishInput, RosterUnpublishResult,
};
use attendance::rules::{
    EmployeeRule, EmployeeRuleBatchInput, EmployeeRuleBatchResult, EmployeeRuleDetails,
    EmployeeRuleEndInput, EmployeeRuleInput, EmployeeRuleList, RuleFilter, RuleKind,
};
use attendance::sheet::{
    self, BoardFilter, DifferenceFilter, ItemFilter, PeopleFilter, SheetBoard,
    SheetBoardActionInput, SheetBoardActionResult, SheetBoardKind, SheetBoardState, SheetChange,
    SheetConfirmInput, SheetDecisionsInput, SheetDecisionsResult, SheetDifference,
    SheetDifferenceInput, SheetDifferenceMoveInput, SheetDifferencePage, SheetDifferenceStatus,
    SheetEmployeePage, SheetEmployeeState, SheetExclusion, SheetExclusionInput, SheetHistory,
    SheetItemGroup, SheetItemPage, SheetItemSort, SheetItemState, SheetItemType, SheetOf,
    SheetOpinion, SheetOpinionCode, SheetOpinionInput, SheetReadyChange, SheetReadyDays,
    SheetReadyInput, SheetReopenInput, SheetTeamReviewResult, TimeSheet, TimeSheetList,
};
use attendance::shifts::{
    AssignmentFilter, Shift, ShiftAssignment, ShiftAssignmentInput, ShiftAssignmentList,
    ShiftDetails, ShiftInput, ShiftList,
};
use attendance::short_absence::{
    PreviewQuery, ShortAbsence, ShortAbsenceFilter, ShortAbsenceInput, ShortAbsencePage,
    ShortAbsencePreview, ShortAbsenceStatus, ShortAbsenceWithdrawInput,
};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use kernel::{AppError, CivilDate, PageRequest, SystemClock, Timestamp};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::letters::PdfDocument;
use crate::routes::reports::{XlsxWorkbook, attachment};

pub(super) fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

/// The module with the leave calendar (approved leave + public holidays of the leave module).
pub(super) fn module(state: &AppState) -> Attendance {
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
    let created = attendance::punches::create(&time_module(&state), &caller, &meta, &input).await?;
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
        attendance::punches::import(&time_module(&state), &caller, &meta, &input).await?,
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

// --- T-0207: short absences -----------------------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ShortAbsencePath {
    pub short_absence_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ShortAbsenceQuery {
    /// One employee (scope-checked). Omit: the whole company with a company-wide
    /// `time.attendance.read`, otherwise your own.
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<ShortAbsenceStatus>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ShortAbsencePreviewQuery {
    /// Omit for yourself.
    pub employee_id: Option<Uuid>,
    #[param(value_type = String, format = Date)]
    pub work_date: CivilDate,
    /// Together with `ends_at`; without them only the day and the limit are answered.
    #[param(value_type = Option<Timestamp>)]
    pub starts_at: Option<Timestamp>,
    #[param(value_type = Option<Timestamp>)]
    pub ends_at: Option<Timestamp>,
    /// True: the whole work day; then without the two times.
    #[serde(default)]
    pub whole_day: bool,
    /// PERSONAL when left out: the excuse policy limits each reason kind separately.
    #[param(inline)]
    pub reason_kind: Option<attendance::policies::ExcuseReasonKind>,
}

#[utoipa::path(
    get,
    path = "/v1/time/short-absences",
    tag = "time",
    operation_id = "listShortAbsences",
    params(ShortAbsenceQuery),
    responses(
        (status = 200, description = "A page of short absences, newest work date first.", body = ShortAbsencePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_short_absences(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ShortAbsenceQuery>,
) -> Result<ApiJson<ShortAbsencePage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = ShortAbsenceFilter {
        employee_id: query.employee_id,
        status: query.status,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::short_absence::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/short-absences",
    tag = "time",
    operation_id = "submitShortAbsence",
    request_body = ShortAbsenceInput,
    responses(
        (status = 201, description = "The short absence, PENDING in its approval chain. 400 `work_date` TOO_FAR_AHEAD / NOT_A_WORK_DAY; `starts_at` OUTSIDE_WORK_DATE / OUTSIDE_WORK_HOURS; `ends_at` BEFORE_START / OUTSIDE_WORK_DATE / WHOLE_DAY (the hours leave nothing of the day: send `whole_day`, or ask for a leave); both times REQUIRED without `whole_day` and NOT_WITH_WHOLE_DAY with it. 409 `starts_at` OVERLAPS; `minutes` MONTHLY_LIMIT when the company stops above its limit. By the employee's excuse policy (T-0237): 400 `employee_id` NO_POLICY; `starts_at` KIND_NOT_ALLOWED; `reason_kind` REASON_NOT_ALLOWED; `work_date` TOO_FAR_BACK; 409 `minutes` OVER_DAILY_MINUTES / OVER_MONTHLY_MINUTES; `reason_kind` OVER_MONTHLY_REQUESTS (the message says what is left; personal and work requests are counted apart).", body = ShortAbsence),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn submit_short_absence(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<ShortAbsenceInput>,
) -> Result<(StatusCode, ApiJson<ShortAbsence>), ApiError> {
    let caller = caller(&state, principal);
    let created =
        attendance::short_absence::submit(&time_module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/time/short-absences/preview",
    tag = "time",
    operation_id = "previewShortAbsence",
    params(ShortAbsencePreviewQuery),
    responses(
        (status = 200, description = "The work periods of the day, the company's limit, and whether the request would be accepted. With hours: the kind they make, the employee's excuse policy with what is left of the reason kind, `policy_problem`, and `day_effect` (the minutes of the day before and after an approval, and the month so far). Nothing is stored. 400 `ends_at` REQUIRED when only one of the two times is given, NOT_WITH_WHOLE_DAY when one is given with `whole_day`.", body = ShortAbsencePreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_short_absence(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ShortAbsencePreviewQuery>,
) -> Result<ApiJson<ShortAbsencePreview>, ApiError> {
    let caller = caller(&state, principal);
    let hours = match (query.starts_at, query.ends_at) {
        (Some(from), Some(to)) if !query.whole_day => Some((from, to)),
        (None, None) => None,
        (from, _) if query.whole_day => {
            let field = if from.is_some() {
                "starts_at"
            } else {
                "ends_at"
            };
            return Err(AppError::validation(vec![kernel::FieldError {
                field: field.to_owned(),
                code: "NOT_WITH_WHOLE_DAY".to_owned(),
            }])
            .into());
        }
        (from, _) => {
            let field = if from.is_none() {
                "starts_at"
            } else {
                "ends_at"
            };
            return Err(AppError::validation(vec![kernel::FieldError {
                field: field.to_owned(),
                code: "REQUIRED".to_owned(),
            }])
            .into());
        }
    };
    let query = PreviewQuery {
        employee_id: query.employee_id,
        work_date: query.work_date,
        hours,
        whole_day: query.whole_day,
        reason_kind: query.reason_kind.unwrap_or_default(),
    };
    Ok(ApiJson(
        attendance::short_absence::preview(&time_module(&state), &caller, &query).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/time/short-absences/{short_absence_id}",
    tag = "time",
    operation_id = "getShortAbsence",
    params(ShortAbsencePath),
    responses(
        (status = 200, description = "The short absence. While it is PENDING, `effect` is counted now: what approving it changes on the day, and the month so far.", body = ShortAbsence),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_short_absence(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<ShortAbsencePath>,
) -> Result<ApiJson<ShortAbsence>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::short_absence::get(&time_module(&state), &caller, path.short_absence_id)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/short-absences/{short_absence_id}/withdrawal",
    tag = "time",
    operation_id = "withdrawShortAbsence",
    params(ShortAbsencePath),
    request_body = ShortAbsenceWithdrawInput,
    responses(
        (status = 200, description = "The short absence, WITHDRAWN: its hours count again; on a confirmed sheet that is a difference. Sent again: the same answer. 403 `short_absence_id` OWN_RECORD for your own once it has begun; 409 `status` NOT_APPROVED (cancel a waiting one in its approval request).", body = ShortAbsence),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn withdraw_short_absence(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ShortAbsencePath>,
    ApiJson(input): ApiJson<ShortAbsenceWithdrawInput>,
) -> Result<ApiJson<ShortAbsence>, ApiError> {
    let caller = caller(&state, principal);
    let id = path.short_absence_id;
    Ok(ApiJson(
        attendance::short_absence::withdraw(&time_module(&state), &caller, &meta, id, &input)
            .await?,
    ))
}

// --- T-0144: work patterns ------------------------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PatternPath {
    pub pattern_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct RosterChangePath {
    pub assignment_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct EmployeeRulePath {
    pub rule_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PatternQuery {
    /// Also list deactivated patterns (default false).
    pub include_inactive: Option<bool>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct RosterQuery {
    #[param(value_type = String, format = Date)]
    pub from: CivilDate,
    /// Inclusive; at most 62 days after `from`.
    #[param(value_type = String, format = Date)]
    pub to: CivilDate,
    pub legal_entity_id: Option<Uuid>,
    /// This unit and its sub-units.
    pub org_unit_id: Option<Uuid>,
    /// Employees with this pattern on at least one date of the range.
    pub shift_id: Option<Uuid>,
    /// Part of the employee code or name.
    pub q: Option<String>,
    /// The work location on the employee's record.
    pub work_location_id: Option<Uuid>,
    /// Only employees with no schedule at all on at least one employed date of the range.
    pub unassigned: Option<bool>,
    /// Rows ordered by group, then employee code; the response lists the groups.
    #[param(inline)]
    pub group_by: Option<attendance::roster_view::RosterGroupBy>,
    pub include_drafts: Option<bool>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct RosterExportQuery {
    #[param(value_type = String, format = Date)]
    pub from: CivilDate,
    /// Inclusive; at most 62 days after `from`.
    #[param(value_type = String, format = Date)]
    pub to: CivilDate,
    pub legal_entity_id: Option<Uuid>,
    pub org_unit_id: Option<Uuid>,
    pub shift_id: Option<Uuid>,
    pub q: Option<String>,
    /// The work location on the employee's record (same as the roster read).
    pub work_location_id: Option<Uuid>,
    /// Only employees with no schedule at all on at least one employed date of the range.
    pub unassigned: Option<bool>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct EmployeeRuleQuery {
    pub employee_id: Option<Uuid>,
    /// Only the rules that apply on this day (T-0284).
    pub effective_on: Option<CivilDate>,
    /// Only the rules that have this (T-0284).
    pub kind: Option<RuleKind>,
    /// 1-200.
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `next_cursor` of the page before.
    pub cursor: Option<String>,
}

/// The module with the payroll module's locked months (T-0144 D4).
pub(super) fn time_module(state: &AppState) -> Attendance {
    module(state).with_payroll_locks(Arc::new(payroll::time_locks::LockedMonths))
}

#[utoipa::path(
    get,
    path = "/v1/time/patterns",
    tag = "time",
    operation_id = "listWorkPatterns",
    params(PatternQuery),
    responses(
        (status = 200, description = "The patterns with today's people count and their labour-law warnings.", body = WorkPatternList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_work_patterns(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PatternQuery>,
) -> Result<ApiJson<WorkPatternList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::patterns::list(
            &time_module(&state),
            &caller,
            query.include_inactive.unwrap_or(false),
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/patterns",
    tag = "time",
    operation_id = "createWorkPattern",
    request_body = WorkPatternInput,
    responses(
        (status = 201, description = "The created pattern.", body = WorkPattern),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_work_pattern(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<WorkPatternInput>,
) -> Result<(StatusCode, ApiJson<WorkPattern>), ApiError> {
    let caller = caller(&state, principal);
    let created =
        attendance::patterns::create(&time_module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/time/patterns/{pattern_id}",
    tag = "time",
    operation_id = "getWorkPattern",
    params(PatternPath),
    responses(
        (status = 200, description = "The full pattern with today's people count.", body = WorkPattern),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_work_pattern(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PatternPath>,
) -> Result<ApiJson<WorkPattern>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::patterns::get(&time_module(&state), &caller, path.pattern_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/time/patterns/{pattern_id}",
    tag = "time",
    operation_id = "updateWorkPattern",
    params(PatternPath),
    request_body = WorkPatternInput,
    responses(
        (status = 200, description = "The pattern as it applies from `apply_from`.", body = WorkPattern),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_work_pattern(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PatternPath>,
    ApiJson(input): ApiJson<WorkPatternInput>,
) -> Result<ApiJson<WorkPattern>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::patterns::update(
            &time_module(&state),
            &caller,
            &meta,
            path.pattern_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/patterns/{pattern_id}/deactivate",
    tag = "time",
    operation_id = "deactivateWorkPattern",
    params(PatternPath),
    responses(
        (status = 200, description = "The deactivated pattern.", body = WorkPattern),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn deactivate_work_pattern(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PatternPath>,
) -> Result<ApiJson<WorkPattern>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::patterns::deactivate(&time_module(&state), &caller, &meta, path.pattern_id)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/patterns/{pattern_id}/activate",
    tag = "time",
    operation_id = "activateWorkPattern",
    params(PatternPath),
    responses(
        (status = 200, description = "The active pattern.", body = WorkPattern),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn activate_work_pattern(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PatternPath>,
) -> Result<ApiJson<WorkPattern>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::patterns::activate(&time_module(&state), &caller, &meta, path.pattern_id)
            .await?,
    ))
}

// --- T-0144: roster -------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/time/roster",
    tag = "time",
    operation_id = "getRoster",
    params(RosterQuery),
    responses(
        (status = 200, description = "One row per employee, one day per date.", body = Roster),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_roster(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<RosterQuery>,
) -> Result<ApiJson<Roster>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor.clone())?;
    let caller = caller(&state, principal);
    let filter = RosterFilter {
        legal_entity_id: query.legal_entity_id,
        org_unit_id: query.org_unit_id,
        shift_id: query.shift_id,
        q: query.q.clone(),
        employee_ids: None,
        work_location_id: query.work_location_id,
        unassigned: query.unassigned.unwrap_or(false),
        group_by: query.group_by,
    };
    Ok(ApiJson(
        attendance::roster::get(
            &time_module(&state),
            &caller,
            query.from,
            query.to,
            &filter,
            query.include_drafts.unwrap_or(false),
            &page,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/time/roster/export",
    tag = "time",
    operation_id = "exportRoster",
    params(RosterExportQuery),
    responses(
        (status = 200, description = "The CSV file.", body = RosterExport),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_roster(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<RosterExportQuery>,
) -> Result<ApiJson<RosterExport>, ApiError> {
    let caller = caller(&state, principal);
    let filter = RosterFilter {
        legal_entity_id: query.legal_entity_id,
        org_unit_id: query.org_unit_id,
        shift_id: query.shift_id,
        q: query.q.clone(),
        employee_ids: None,
        work_location_id: query.work_location_id,
        unassigned: query.unassigned.unwrap_or(false),
        ..RosterFilter::default()
    };
    Ok(ApiJson(
        attendance::roster::export(
            &time_module(&state),
            &caller,
            &meta,
            query.from,
            query.to,
            &filter,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/roster/changes",
    tag = "time",
    operation_id = "createRosterChanges",
    request_body = RosterChangeInput,
    responses(
        (status = 201, description = "The created draft assignments.", body = RosterChangeResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_roster_changes(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<RosterChangeInput>,
) -> Result<(StatusCode, ApiJson<RosterChangeResult>), ApiError> {
    let caller = caller(&state, principal);
    let created =
        attendance::roster::create_changes(&time_module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    delete,
    path = "/v1/time/roster/changes/{assignment_id}",
    tag = "time",
    operation_id = "deleteRosterChange",
    params(RosterChangePath),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_roster_change(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RosterChangePath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    attendance::roster::delete_change(&time_module(&state), &caller, &meta, path.assignment_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/v1/time/roster/discard",
    tag = "time",
    operation_id = "discardRosterDrafts",
    request_body = RosterScopeInput,
    responses(
        (status = 200, description = "How many drafts were deleted.", body = RosterDiscardResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn discard_roster_drafts(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<RosterScopeInput>,
) -> Result<ApiJson<RosterDiscardResult>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::roster::discard(&time_module(&state), &caller, &meta, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/roster/publish/preview",
    tag = "time",
    operation_id = "previewRosterPublish",
    request_body = RosterScopeInput,
    responses(
        (status = 200, description = "The changes and warnings.", body = RosterPublishPreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_roster_publish(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiJson(input): ApiJson<RosterScopeInput>,
) -> Result<ApiJson<RosterPublishPreview>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::roster::preview(&time_module(&state), &caller, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/roster/publish",
    tag = "time",
    operation_id = "publishRoster",
    request_body = RosterPublishInput,
    responses(
        (status = 200, description = "The batch.", body = RosterPublishResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn publish_roster(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<RosterPublishInput>,
) -> Result<ApiJson<RosterPublishResult>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::roster::publish(&time_module(&state), &caller, &meta, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/roster/unpublish",
    tag = "time",
    operation_id = "unpublishRoster",
    request_body = RosterUnpublishInput,
    responses(
        (status = 200, description = "How many were returned to draft.", body = RosterUnpublishResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn unpublish_roster(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<RosterUnpublishInput>,
) -> Result<ApiJson<RosterUnpublishResult>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::roster::unpublish(&time_module(&state), &caller, &meta, &input).await?,
    ))
}

// --- T-0144: special cases ------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/time/employee-rules",
    tag = "time",
    operation_id = "listEmployeeRules",
    params(EmployeeRuleQuery),
    responses(
        (status = 200, description = "The rules, newest start first.", body = EmployeeRuleList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_employee_rules(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<EmployeeRuleQuery>,
) -> Result<ApiJson<EmployeeRuleList>, ApiError> {
    let caller = caller(&state, principal);
    let paged = query.limit.is_some() || query.cursor.is_some();
    let page = paged
        .then(|| PageRequest::new(query.limit, query.cursor))
        .transpose()?;
    let filter = RuleFilter {
        employee_id: query.employee_id,
        effective_on: query.effective_on,
        kind: query.kind,
    };
    let module = time_module(&state);
    Ok(ApiJson(
        attendance::rules::list(&module, &caller, &filter, page.as_ref()).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/employee-rules/batch",
    tag = "time",
    operation_id = "createEmployeeRules",
    request_body = EmployeeRuleBatchInput,
    responses(
        (status = 200, description = "One answer per id, in the order of the call.", body = EmployeeRuleBatchResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_employee_rules(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<EmployeeRuleBatchInput>,
) -> Result<ApiJson<EmployeeRuleBatchResult>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::rules::create_many(&time_module(&state), &caller, &meta, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/employee-rules/end",
    tag = "time",
    operation_id = "endEmployeeRules",
    request_body = EmployeeRuleEndInput,
    responses(
        (status = 200, description = "One answer per id, in the order of the call.", body = EmployeeRuleBatchResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn end_employee_rules(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<EmployeeRuleEndInput>,
) -> Result<ApiJson<EmployeeRuleBatchResult>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::rules::end_many(&time_module(&state), &caller, &meta, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/employee-rules",
    tag = "time",
    operation_id = "createEmployeeRule",
    request_body = EmployeeRuleInput,
    responses(
        (status = 201, description = "The created rule.", body = EmployeeRule),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_employee_rule(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<EmployeeRuleInput>,
) -> Result<(StatusCode, ApiJson<EmployeeRule>), ApiError> {
    let caller = caller(&state, principal);
    let created = attendance::rules::create(&time_module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    put,
    path = "/v1/time/employee-rules/{rule_id}",
    tag = "time",
    operation_id = "updateEmployeeRule",
    params(EmployeeRulePath),
    request_body = EmployeeRuleDetails,
    responses(
        (status = 200, description = "The updated rule.", body = EmployeeRule),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_employee_rule(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeeRulePath>,
    ApiJson(input): ApiJson<EmployeeRuleDetails>,
) -> Result<ApiJson<EmployeeRule>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        attendance::rules::update(&time_module(&state), &caller, &meta, path.rule_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/time/employee-rules/{rule_id}",
    tag = "time",
    operation_id = "deleteEmployeeRule",
    params(EmployeeRulePath),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_employee_rule(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeeRulePath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    attendance::rules::delete(&time_module(&state), &caller, &meta, path.rule_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- the monthly sheet (T-0149) -------------------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct SheetPath {
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`, at most the current month.
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct SheetDecisionPath {
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`, at most the current month.
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: String,
    pub decision_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct SheetExclusionPath {
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`, at most the current month.
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: String,
    pub employee_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SheetGroupQuery {
    /// The sheet of this pay group of the legal entity: one that counts other days than the calendar month (T-0288). Left out = the
    /// sheet of the legal entity. 404 when the group has no sheet of its own in the month.
    pub pay_group_id: Option<Uuid>,
}

/// The sheet a route names: that of the legal entity, or of one pay group.
fn sheet_of(entity: Uuid, group: Option<Uuid>) -> SheetOf {
    SheetOf { entity, group }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SheetEmployeeQuery {
    /// The sheet of this pay group of the legal entity: one that counts other days than the calendar month (T-0288). Left out = the
    /// sheet of the legal entity. 404 when the group has no sheet of its own in the month.
    pub pay_group_id: Option<Uuid>,
    /// People of this org unit and the units below it.
    pub org_unit_id: Option<Uuid>,
    /// One state only.
    #[param(inline)]
    pub state: Option<SheetEmployeeState>,
    /// Employee code or name, 1–100 characters.
    pub q: Option<String>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SheetItemQuery {
    /// The sheet of this pay group of the legal entity: one that counts other days than the calendar month (T-0288). Left out = the
    /// sheet of the legal entity. 404 when the group has no sheet of its own in the month.
    pub pay_group_id: Option<Uuid>,
    /// DECIDE (default) or POLICY. Ignored when `type` is given.
    #[param(inline)]
    pub group: Option<SheetItemGroup>,
    /// One type only.
    #[serde(rename = "type")]
    #[param(inline)]
    pub item_type: Option<SheetItemType>,
    /// OPEN, DECIDED or SETTLED.
    #[param(inline)]
    pub state: Option<SheetItemState>,
    /// People of this org unit and the units below it.
    pub org_unit_id: Option<Uuid>,
    /// One person.
    pub employee_id: Option<Uuid>,
    /// Rows with this answer of the manager.
    #[param(inline)]
    pub opinion: Option<SheetOpinionCode>,
    /// Employee code or name, 1–100 characters.
    pub q: Option<String>,
    /// DATE (default) or EMPLOYEE.
    #[param(inline)]
    pub sort: Option<SheetItemSort>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/time/sheets/{legal_entity_id}/{month}",
    tag = "time",
    operation_id = "getTimeSheet",
    params(SheetPath, SheetGroupQuery),
    responses(
        (status = 200, description = "The sheet.", body = TimeSheet),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_time_sheet(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetGroupQuery>,
) -> Result<ApiJson<TimeSheet>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::sheet(
            &time_module(&state),
            &caller,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/employees",
    tag = "time",
    operation_id = "listTimeSheetEmployees",
    params(SheetPath, SheetEmployeeQuery),
    responses(
        (status = 200, description = "A page of the people on the sheet.", body = SheetEmployeePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_time_sheet_employees(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetEmployeeQuery>,
) -> Result<ApiJson<SheetEmployeePage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    let filter = PeopleFilter {
        org_unit_id: query.org_unit_id,
        state: query.state,
        q: query.q,
    };
    Ok(ApiJson(
        sheet::employees(
            &time_module(&state),
            &caller,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
            &filter,
            &page,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/items",
    tag = "time",
    operation_id = "listTimeSheetItems",
    params(SheetPath, SheetItemQuery),
    responses(
        (status = 200, description = "A page of rows and the number of rows that match.", body = SheetItemPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_time_sheet_items(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetItemQuery>,
) -> Result<ApiJson<SheetItemPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    let filter = ItemFilter {
        group: query.group,
        item_type: query.item_type,
        state: query.state,
        org_unit_id: query.org_unit_id,
        employee_id: query.employee_id,
        opinion: query.opinion,
        q: query.q,
        sort: query.sort.unwrap_or_default(),
    };
    Ok(ApiJson(
        sheet::items(
            &time_module(&state),
            &caller,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
            &filter,
            &page,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/decisions",
    tag = "time",
    operation_id = "decideTimeSheetItems",
    params(SheetPath, SheetGroupQuery),
    request_body = SheetDecisionsInput,
    responses(
        (status = 200, description = "The result of each decision, in the order sent.", body = SheetDecisionsResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn decide_time_sheet_items(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetGroupQuery>,
    ApiJson(input): ApiJson<SheetDecisionsInput>,
) -> Result<ApiJson<SheetDecisionsResult>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::decide(
            &time_module(&state),
            &caller,
            &meta,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/decisions/{decision_id}",
    tag = "time",
    operation_id = "undoTimeSheetDecision",
    params(SheetDecisionPath, SheetGroupQuery),
    responses(
        (status = 204, description = "Undone."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn undo_time_sheet_decision(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetDecisionPath>,
    ApiQuery(query): ApiQuery<SheetGroupQuery>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    sheet::undo(
        &time_module(&state),
        &caller,
        &meta,
        sheet_of(path.legal_entity_id, query.pay_group_id),
        &path.month,
        path.decision_id,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/exclusions/{employee_id}",
    tag = "time",
    operation_id = "excludeFromTimeSheet",
    params(SheetExclusionPath, SheetGroupQuery),
    request_body = SheetExclusionInput,
    responses(
        (status = 200, description = "The exclusion in force.", body = SheetExclusion),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn exclude_from_time_sheet(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetExclusionPath>,
    ApiQuery(query): ApiQuery<SheetGroupQuery>,
    ApiJson(input): ApiJson<SheetExclusionInput>,
) -> Result<ApiJson<SheetExclusion>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::exclude(
            &time_module(&state),
            &caller,
            &meta,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
            path.employee_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/exclusions/{employee_id}",
    tag = "time",
    operation_id = "includeInTimeSheet",
    params(SheetExclusionPath, SheetGroupQuery),
    responses(
        (status = 204, description = "Back on the sheet."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn include_in_time_sheet(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetExclusionPath>,
    ApiQuery(query): ApiQuery<SheetGroupQuery>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    sheet::include(
        &time_module(&state),
        &caller,
        &meta,
        sheet_of(path.legal_entity_id, query.pay_group_id),
        &path.month,
        path.employee_id,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/opinions",
    tag = "time",
    operation_id = "giveTimeSheetOpinion",
    params(SheetPath, SheetGroupQuery),
    request_body = SheetOpinionInput,
    responses(
        (status = 200, description = "The answer as stored.", body = SheetOpinion),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn give_time_sheet_opinion(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetGroupQuery>,
    ApiJson(input): ApiJson<SheetOpinionInput>,
) -> Result<ApiJson<SheetOpinion>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::opinion(
            &time_module(&state),
            &caller,
            &meta,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/team-review",
    tag = "time",
    operation_id = "reviewTimeSheetTeam",
    params(SheetPath, SheetGroupQuery),
    responses(
        (status = 200, description = "What was recorded.", body = SheetTeamReviewResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn review_time_sheet_team(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetGroupQuery>,
) -> Result<ApiJson<SheetTeamReviewResult>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::team_review(
            &time_module(&state),
            &caller,
            &meta,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
        )
        .await?,
    ))
}

// --- the daily issues board and the "ready for payroll" marks (T-0256 S1) ----------------------------

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SheetBoardQuery {
    /// The sheet of this pay group of the legal entity: one that counts other days than the calendar month (T-0288). Left out = the
    /// sheet of the legal entity. 404 when the group has no sheet of its own in the month.
    pub pay_group_id: Option<Uuid>,
    /// First day (`YYYY-MM-DD`) inside the month; default its first day.
    #[param(value_type = Option<String>, format = Date)]
    pub from: Option<CivilDate>,
    /// Last day, inclusive, inside the month; default its last day. Send `from` = `to` for one day.
    #[param(value_type = Option<String>, format = Date)]
    pub to: Option<CivilDate>,
    /// One kind only.
    #[param(inline)]
    pub kind: Option<SheetBoardKind>,
    /// One state only.
    #[param(inline)]
    pub state: Option<SheetBoardState>,
    /// People of this org unit and the units below it.
    pub org_unit_id: Option<Uuid>,
    /// People whose work location on their record (today) is this one; the counts follow it too.
    pub work_location_id: Option<Uuid>,
    /// One person.
    pub employee_id: Option<Uuid>,
    /// Employee code or name, 1–100 characters.
    pub q: Option<String>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SheetReadyQuery {
    /// The sheet of this pay group of the legal entity: one that counts other days than the calendar month (T-0288). Left out = the
    /// sheet of the legal entity. 404 when the group has no sheet of its own in the month.
    pub pay_group_id: Option<Uuid>,
    /// First day (`YYYY-MM-DD`) inside the month.
    #[param(value_type = String, format = Date)]
    pub from: CivilDate,
    /// Last day, inclusive, inside the month.
    #[param(value_type = String, format = Date)]
    pub to: CivilDate,
}

#[utoipa::path(
    get,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/board",
    tag = "time",
    operation_id = "listTimeSheetBoard",
    params(SheetPath, SheetBoardQuery),
    responses(
        (status = 200, description = "The issues of a day or a range of days, oldest day first, then by kind and person, with the counts per kind and state. Same access as getTimeSheet. 400 `from` / `to` OUT_OF_MONTH, `to` BEFORE_FROM.", body = SheetBoard),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_time_sheet_board(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetBoardQuery>,
) -> Result<ApiJson<SheetBoard>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    let filter = BoardFilter {
        from: query.from,
        to: query.to,
        kind: query.kind,
        state: query.state,
        org_unit_id: query.org_unit_id,
        work_location_id: query.work_location_id,
        employee_id: query.employee_id,
        q: query.q,
    };
    Ok(ApiJson(
        sheet::board(
            &time_module(&state),
            &caller,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
            &filter,
            &page,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/board/actions",
    tag = "time",
    operation_id = "actOnTimeSheetBoard",
    params(SheetPath, SheetGroupQuery),
    request_body = SheetBoardActionInput,
    responses(
        (status = 200, description = "The result of each issue, in the order sent; each done issue wrote or ended one decision of the month sheet (audited like it). Needs time.sheet.manage covering each person. 400 `rows` REQUIRED / TOO_MANY, `reason` REQUIRED / INVALID_LENGTH / NOT_ALLOWED, `rows[n].facts_key` REQUIRED; 409 `month` SHEET_CONFIRMED.", body = SheetBoardActionResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn act_on_time_sheet_board(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetGroupQuery>,
    ApiJson(input): ApiJson<SheetBoardActionInput>,
) -> Result<ApiJson<SheetBoardActionResult>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::act_on_board(
            &time_module(&state),
            &caller,
            &meta,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/ready-days",
    tag = "time",
    operation_id = "getTimeSheetReadyDays",
    params(SheetPath, SheetGroupQuery),
    responses(
        (status = 200, description = "The judged days of the sheet: which are ready for payroll and which still hold open rows (people in reach). Same access as getTimeSheet.", body = SheetReadyDays),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_time_sheet_ready_days(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetGroupQuery>,
) -> Result<ApiJson<SheetReadyDays>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::ready_days(
            &time_module(&state),
            &caller,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/ready-days",
    tag = "time",
    operation_id = "markTimeSheetReadyDays",
    params(SheetPath, SheetGroupQuery),
    request_body = SheetReadyInput,
    responses(
        (status = 200, description = "The days without open rows are marked ready; days with open rows are skipped, days already marked stay. Needs time.sheet.manage covering everybody on the sheet (403 `employees` OUT_OF_REACH). 400 `from` / `to` OUT_OF_MONTH, `to` BEFORE_FROM; 409 `to` NOT_JUDGED (a day not over yet), 409 `month` SHEET_CONFIRMED. Audited.", body = SheetReadyChange),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn mark_time_sheet_ready_days(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetGroupQuery>,
    ApiJson(input): ApiJson<SheetReadyInput>,
) -> Result<ApiJson<SheetReadyChange>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::mark_ready(
            &time_module(&state),
            &caller,
            &meta,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/ready-days",
    tag = "time",
    operation_id = "clearTimeSheetReadyDays",
    params(SheetPath, SheetReadyQuery),
    responses(
        (status = 200, description = "The marks of the days are ended. Same rights and refusals as markTimeSheetReadyDays, without NOT_JUDGED. Audited.", body = SheetReadyChange),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn clear_time_sheet_ready_days(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetReadyQuery>,
) -> Result<ApiJson<SheetReadyChange>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::clear_ready(
            &time_module(&state),
            &caller,
            &meta,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
            &SheetReadyInput {
                from: query.from,
                to: query.to,
            },
        )
        .await?,
    ))
}

// --- the monthly sheet: list, confirm, reopen, history, files, differences (T-0149 part 2b) ----------

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SheetMonthQuery {
    /// `YYYY-MM`, at most the current month.
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SheetFileQuery {
    /// The sheet of this pay group of the legal entity: one that counts other days than the calendar month (T-0288). Left out = the
    /// sheet of the legal entity. 404 when the group has no sheet of its own in the month.
    pub pay_group_id: Option<Uuid>,
    /// People of this org unit and the units below it.
    pub org_unit_id: Option<Uuid>,
    /// Employee code or name, 1–100 characters.
    pub q: Option<String>,
}

impl From<SheetFileQuery> for PeopleFilter {
    fn from(query: SheetFileQuery) -> Self {
        PeopleFilter {
            org_unit_id: query.org_unit_id,
            state: None,
            q: query.q,
        }
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SheetDifferenceQuery {
    pub legal_entity_id: Uuid,
    /// One status only (default PENDING).
    #[param(inline)]
    pub status: Option<SheetDifferenceStatus>,
    /// Days of this month only (`YYYY-MM`).
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: Option<String>,
    /// Only those added to the sheet of this month (`YYYY-MM`); use it with `status=ADDED`.
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub added_to_month: Option<String>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct SheetDifferencePath {
    pub difference_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/time/sheets",
    tag = "time",
    operation_id = "listTimeSheets",
    params(SheetMonthQuery),
    responses(
        (status = 200, description = "The sheets, by English name.", body = TimeSheetList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_time_sheets(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<SheetMonthQuery>,
) -> Result<ApiJson<TimeSheetList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::sheets(&time_module(&state), &caller, &query.month).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/confirm",
    tag = "time",
    operation_id = "confirmTimeSheet",
    params(SheetPath, SheetGroupQuery),
    request_body = SheetConfirmInput,
    responses(
        (status = 200, description = "The confirmed version.", body = SheetChange),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn confirm_time_sheet(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetGroupQuery>,
    ApiJson(input): ApiJson<SheetConfirmInput>,
) -> Result<ApiJson<SheetChange>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::confirm(
            &time_module(&state),
            &caller,
            &meta,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/reopen",
    tag = "time",
    operation_id = "reopenTimeSheet",
    params(SheetPath, SheetGroupQuery),
    request_body = SheetReopenInput,
    responses(
        (status = 200, description = "The sheet is open again.", body = SheetChange),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn reopen_time_sheet(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetGroupQuery>,
    ApiJson(input): ApiJson<SheetReopenInput>,
) -> Result<ApiJson<SheetChange>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::reopen(
            &time_module(&state),
            &caller,
            &meta,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/history",
    tag = "time",
    operation_id = "getTimeSheetHistory",
    params(SheetPath, SheetGroupQuery),
    responses(
        (status = 200, description = "The history; empty before the first event.", body = SheetHistory),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_time_sheet_history(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetGroupQuery>,
) -> Result<ApiJson<SheetHistory>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::history(
            &time_module(&state),
            &caller,
            sheet_of(path.legal_entity_id, query.pay_group_id),
            &path.month,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/pdf",
    tag = "time",
    operation_id = "downloadTimeSheetPdf",
    params(SheetPath, SheetFileQuery),
    responses(
        (status = 200, description = "The sheet as an A4 PDF, landscape, in Arabic (attachment, not cached).", content_type = "application/pdf", body = PdfDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_time_sheet_pdf(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetFileQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let file = reports::month_sheet::pdf(
        &time_module(&state),
        &caller,
        &meta,
        sheet_of(path.legal_entity_id, query.pay_group_id),
        &path.month,
        &query.into(),
    )
    .await?;
    attachment(file, "application/pdf")
}

#[utoipa::path(
    get,
    path = "/v1/time/sheets/{legal_entity_id}/{month}/xlsx",
    tag = "time",
    operation_id = "downloadTimeSheetXlsx",
    params(SheetPath, SheetFileQuery),
    responses(
        (status = 200, description = "The sheet as an Excel workbook, in Arabic (attachment, not cached).", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_time_sheet_xlsx(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetPath>,
    ApiQuery(query): ApiQuery<SheetFileQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let file = reports::month_sheet::xlsx(
        &time_module(&state),
        &caller,
        &meta,
        sheet_of(path.legal_entity_id, query.pay_group_id),
        &path.month,
        &query.into(),
    )
    .await?;
    attachment(file, reports::XLSX_CONTENT_TYPE)
}

#[utoipa::path(
    get,
    path = "/v1/time/sheet-differences",
    tag = "time",
    operation_id = "listTimeSheetDifferences",
    params(SheetDifferenceQuery),
    responses(
        (status = 200, description = "A page of differences.", body = SheetDifferencePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_time_sheet_differences(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<SheetDifferenceQuery>,
) -> Result<ApiJson<SheetDifferencePage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    let filter = DifferenceFilter {
        legal_entity_id: query.legal_entity_id,
        status: query.status.unwrap_or_default(),
        month: query.month,
        added_to_month: query.added_to_month,
    };
    Ok(ApiJson(
        sheet::differences(&time_module(&state), &caller, &filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/time/sheet-differences/{difference_id}",
    tag = "time",
    operation_id = "getTimeSheetDifference",
    params(SheetDifferencePath),
    responses(
        (status = 200, description = "The difference as it is now, settled or not.", body = SheetDifference),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_time_sheet_difference(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SheetDifferencePath>,
) -> Result<ApiJson<SheetDifference>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::difference(&time_module(&state), &caller, path.difference_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/sheet-differences/{difference_id}/decide",
    tag = "time",
    operation_id = "decideTimeSheetDifference",
    params(SheetDifferencePath),
    request_body = SheetDifferenceInput,
    responses(
        (status = 200, description = "The decided difference.", body = SheetDifference),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn decide_time_sheet_difference(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetDifferencePath>,
    ApiJson(input): ApiJson<SheetDifferenceInput>,
) -> Result<ApiJson<SheetDifference>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::decide_difference(
            &time_module(&state),
            &caller,
            &meta,
            path.difference_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/sheet-differences/{difference_id}/move",
    tag = "time",
    operation_id = "moveTimeSheetDifference",
    params(SheetDifferencePath),
    request_body = SheetDifferenceMoveInput,
    responses(
        (status = 200, description = "A difference added to a salary went to another salary (one of its open_months), or was settled outside payroll. The decision itself stays. Needs time.sheet.manage covering the person; nobody moves his own (the account owner may). 404 unknown or out of reach. 409 difference_id NOT_ADDED, ALREADY_PAID (a locked salary paid or took it), IN_RUN (a run that is not locked holds it: delete or calculate that run first); 409 expected_month STALE_VERSION (read it again); 409 salary_month MONTH_NOT_OPEN, RECOVERY_OFF, NOT_ON_SHEET; 409 PAYROLL_BUSY (try again).", body = SheetDifference),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn move_time_sheet_difference(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SheetDifferencePath>,
    ApiJson(input): ApiJson<SheetDifferenceMoveInput>,
) -> Result<ApiJson<SheetDifference>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        sheet::move_difference(
            &time_module(&state),
            &caller,
            &meta,
            path.difference_id,
            &input,
        )
        .await?,
    ))
}
