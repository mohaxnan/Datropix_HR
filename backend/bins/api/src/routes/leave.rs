//! `/v1/leave/*`: leave types, public holidays, balances, leave requests (T-0118). Thin HTTP layer:
//! every rule (permission first, labour-law checks, the approvals request in the same transaction,
//! audit) lives in the `leave` crate. Decisions, cancel and history of a request go through
//! `/v1/approvals/requests/{approval_request_id}`. Every endpoint needs an authenticated caller.

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::StatusCode;
use kernel::{CivilDate, PageRequest, SystemClock};
use leave::Leave;
use leave::balances::{BalanceAdjustmentInput, BalanceList, LeaveBalance};
use leave::cancel::{CancelLeaveInput, LeaveCancellationPreview};
use leave::entitlements::{
    EmployeeEntitlementInput, EmployeeEntitlementList, LeaveEntitlement, LeaveEntitlementInput,
    LeaveEntitlementList, LeaveEntitlementRecalculation, LeaveEntitlementRecalculationInput,
};
use leave::half_day::DayPart;
use leave::holidays::{Holiday, HolidayEdit, HolidayInput, HolidayList};
use leave::requests::{
    DayCountResult, LeaveRequest, LeaveRequestInput, LeaveRequestPage, LeaveStatus, MyLeave,
    RequestFilter,
};
use leave::team_calendar::LeaveCalendarPage;
use leave::types::{LeaveType, LeaveTypeCreateInput, LeaveTypeList, LeaveTypeVersionInput};
use leave::years::{EmployeeBalanceYear, EmployeeBalanceYearInput, LeaveYearEndCorrectionInput};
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

pub(crate) fn module(state: &AppState) -> Leave {
    Leave::new(state.database.clone(), Arc::new(SystemClock))
        .with_pay_runs(Arc::new(payroll::time_locks::LockedMonths))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct LeaveTypePath {
    pub leave_type_code: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct HolidayPath {
    pub holiday_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct LeaveEmployeePath {
    pub employee_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct LeaveEntitlementPath {
    pub entitlement_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct LeaveRequestPath {
    pub leave_request_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct HolidayQuery {
    /// Gregorian year, 2000–2100.
    #[param(minimum = 2000, maximum = 2100)]
    pub year: i32,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct BalanceQuery {
    /// The day the balance is computed for (`YYYY-MM-DD`); default today (Saudi time).
    #[param(value_type = Option<String>, format = Date)]
    pub as_of: Option<CivilDate>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct LeaveRequestQuery {
    /// One employee (scope-checked). Omit: the whole company with a company-wide `leave.request.read`,
    /// otherwise your own requests.
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<LeaveStatus>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct LeaveCalendarQuery {
    /// First day of the range (`YYYY-MM-DD`).
    #[param(value_type = String, format = Date)]
    pub from: CivilDate,
    /// Last day of the range, inclusive; at most 62 days from `from` to `to`.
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
pub struct DayCountQuery {
    pub leave_type_code: String,
    #[param(value_type = String, format = Date)]
    pub start_date: CivilDate,
    #[param(value_type = String, format = Date)]
    pub end_date: CivilDate,
    /// The date of the event the leave belongs to (T-0178): when sent, the event rules of the type are checked too.
    #[param(value_type = Option<String>, format = Date)]
    pub event_date: Option<CivilDate>,
    /// Whose balance to give with an ACCRUAL type (`leave.read` on him); omit for your own (T-0252).
    pub employee_id: Option<Uuid>,
    /// Ask as a half-day request of the one day `start_date` = `end_date` (T-0253): `days_x100` 50 and `half_day`
    /// with the clock times from the employee's shift, or the 400 on `day_part` a submit would give.
    #[param(inline)]
    pub day_part: Option<DayPart>,
}

// --- types ----------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/leave/types",
    tag = "leave",
    operation_id = "listLeaveTypes",
    responses(
        (status = 200, description = "Every leave type, in the version in force today.", body = LeaveTypeList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_leave_types(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<LeaveTypeList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(leave::types::list(&module(&state), &caller).await?))
}

#[utoipa::path(
    post,
    path = "/v1/leave/types",
    tag = "leave",
    operation_id = "createLeaveType",
    request_body = LeaveTypeCreateInput,
    responses(
        (status = 201, description = "The company's own leave type, version 1 (T-0248).", body = LeaveType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_leave_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<LeaveTypeCreateInput>,
) -> Result<(StatusCode, ApiJson<LeaveType>), ApiError> {
    let caller = caller(&state, principal);
    let created = leave::types::create_type(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    post,
    path = "/v1/leave/types/{leave_type_code}/versions",
    tag = "leave",
    operation_id = "createLeaveTypeVersion",
    params(LeaveTypePath),
    request_body = LeaveTypeVersionInput,
    responses(
        (status = 201, description = "The new version (a law or policy change from its effective date).", body = LeaveType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_leave_type_version(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LeaveTypePath>,
    ApiJson(input): ApiJson<LeaveTypeVersionInput>,
) -> Result<(StatusCode, ApiJson<LeaveType>), ApiError> {
    let caller = caller(&state, principal);
    let created = leave::types::create_version(
        &module(&state),
        &caller,
        &meta,
        &path.leave_type_code,
        &input,
    )
    .await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

// --- holidays -------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/leave/holidays",
    tag = "leave",
    operation_id = "listHolidays",
    params(HolidayQuery),
    responses(
        (status = 200, description = "The public holidays that touch one year (proposed ones included), by first day.", body = HolidayList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_holidays(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<HolidayQuery>,
) -> Result<ApiJson<HolidayList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::holidays::list(&module(&state), &caller, query.year).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/leave/holidays",
    tag = "leave",
    operation_id = "createHoliday",
    request_body = HolidayInput,
    responses(
        (status = 201, description = "The created holiday.", body = Holiday),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_holiday(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<HolidayInput>,
) -> Result<(StatusCode, ApiJson<Holiday>), ApiError> {
    let caller = caller(&state, principal);
    let created = leave::holidays::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    put,
    path = "/v1/leave/holidays/{holiday_id}",
    tag = "leave",
    operation_id = "updateHoliday",
    params(HolidayPath),
    request_body = HolidayInput,
    responses(
        (status = 200, description = "The edited holiday, the PENDING requests counted again and the APPROVED ones it touches.", body = HolidayEdit),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_holiday(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<HolidayPath>,
    ApiJson(input): ApiJson<HolidayInput>,
) -> Result<ApiJson<HolidayEdit>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::holidays::update(&module(&state), &caller, &meta, path.holiday_id, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/leave/holidays/{holiday_id}",
    tag = "leave",
    operation_id = "deleteHoliday",
    params(HolidayPath),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_holiday(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<HolidayPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    leave::holidays::delete(&module(&state), &caller, &meta, path.holiday_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- balances -------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/leave/employees/{employee_id}/balances",
    tag = "leave",
    operation_id = "listLeaveBalances",
    params(LeaveEmployeePath, BalanceQuery),
    responses(
        (status = 200, description = "The employee's balances (annual and sick), hundredths of a day.", body = BalanceList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_leave_balances(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LeaveEmployeePath>,
    ApiQuery(query): ApiQuery<BalanceQuery>,
) -> Result<ApiJson<BalanceList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::balances::get(&module(&state), &caller, path.employee_id, query.as_of).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/leave/employees/{employee_id}/balance-adjustments",
    tag = "leave",
    operation_id = "adjustLeaveBalance",
    params(LeaveEmployeePath),
    request_body = BalanceAdjustmentInput,
    responses(
        (status = 200, description = "The balance after the adjustment.", body = LeaveBalance),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn adjust_leave_balance(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LeaveEmployeePath>,
    ApiJson(input): ApiJson<BalanceAdjustmentInput>,
) -> Result<ApiJson<LeaveBalance>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::balances::adjust(&module(&state), &caller, &meta, path.employee_id, &input).await?,
    ))
}

// --- entitlements (T-0252 S1) ---------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/leave/entitlements",
    tag = "leave",
    operation_id = "listLeaveEntitlements",
    responses(
        (status = 200, description = "The company's annual leave entitlements.", body = LeaveEntitlementList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_leave_entitlements(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<LeaveEntitlementList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::entitlements::list(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/leave/entitlements",
    tag = "leave",
    operation_id = "createLeaveEntitlement",
    request_body = LeaveEntitlementInput,
    responses(
        (status = 201, description = "The new entitlement.", body = LeaveEntitlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_leave_entitlement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<LeaveEntitlementInput>,
) -> Result<(StatusCode, ApiJson<LeaveEntitlement>), ApiError> {
    let caller = caller(&state, principal);
    let created = leave::entitlements::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    put,
    path = "/v1/leave/entitlements/{entitlement_id}",
    tag = "leave",
    operation_id = "updateLeaveEntitlement",
    params(LeaveEntitlementPath),
    request_body = LeaveEntitlementInput,
    responses(
        (status = 200, description = "The entitlement as changed (no employee changes until assigned or recalculated).", body = LeaveEntitlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_leave_entitlement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LeaveEntitlementPath>,
    ApiJson(input): ApiJson<LeaveEntitlementInput>,
) -> Result<ApiJson<LeaveEntitlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::entitlements::update(&module(&state), &caller, &meta, path.entitlement_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/leave/employees/{employee_id}/entitlements",
    tag = "leave",
    operation_id = "listEmployeeLeaveEntitlements",
    params(LeaveEmployeePath),
    responses(
        (status = 200, description = "The employee's annual entitlement: today's and its dated history.", body = EmployeeEntitlementList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_employee_leave_entitlements(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LeaveEmployeePath>,
) -> Result<ApiJson<EmployeeEntitlementList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::entitlements::of_employee(&module(&state), &caller, path.employee_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/leave/employees/{employee_id}/entitlements",
    tag = "leave",
    operation_id = "assignEmployeeLeaveEntitlement",
    params(LeaveEmployeePath),
    request_body = EmployeeEntitlementInput,
    responses(
        (status = 200, description = "The employee's annual entitlement after the change.", body = EmployeeEntitlementList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn assign_employee_leave_entitlement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LeaveEmployeePath>,
    ApiJson(input): ApiJson<EmployeeEntitlementInput>,
) -> Result<ApiJson<EmployeeEntitlementList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::entitlements::assign(&module(&state), &caller, &meta, path.employee_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/leave/entitlement-recalculations/preview",
    tag = "leave",
    operation_id = "previewLeaveEntitlementRecalculation",
    request_body = LeaveEntitlementRecalculationInput,
    responses(
        (status = 200, description = "What a recalculation would change; nothing stored.", body = LeaveEntitlementRecalculation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_leave_entitlement_recalculation(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiJson(input): ApiJson<LeaveEntitlementRecalculationInput>,
) -> Result<ApiJson<LeaveEntitlementRecalculation>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::entitlements::preview(&module(&state), &caller, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/leave/entitlement-recalculations",
    tag = "leave",
    operation_id = "recalculateLeaveEntitlements",
    request_body = LeaveEntitlementRecalculationInput,
    responses(
        (status = 200, description = "The changes written, one audit line each.", body = LeaveEntitlementRecalculation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn recalculate_leave_entitlements(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<LeaveEntitlementRecalculationInput>,
) -> Result<ApiJson<LeaveEntitlementRecalculation>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::entitlements::recalculate(&module(&state), &caller, &meta, &input).await?,
    ))
}

// --- leave years (T-0252 S3) ---------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/leave/employees/{employee_id}/balance-year",
    tag = "leave",
    operation_id = "getEmployeeLeaveBalanceYear",
    params(LeaveEmployeePath),
    responses(
        (status = 200, description = "The employee's leave year (the company's or his own) and his written year ends.", body = EmployeeBalanceYear),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_employee_leave_balance_year(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LeaveEmployeePath>,
) -> Result<ApiJson<EmployeeBalanceYear>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::years::of_employee(&module(&state), &caller, path.employee_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/leave/employees/{employee_id}/balance-year",
    tag = "leave",
    operation_id = "setEmployeeLeaveBalanceYear",
    params(LeaveEmployeePath),
    request_body = EmployeeBalanceYearInput,
    responses(
        (status = 200, description = "The employee's leave year after the change; written year ends stay.", body = EmployeeBalanceYear),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_employee_leave_balance_year(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LeaveEmployeePath>,
    ApiJson(input): ApiJson<EmployeeBalanceYearInput>,
) -> Result<ApiJson<EmployeeBalanceYear>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::years::set_own(&module(&state), &caller, &meta, path.employee_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/leave/employees/{employee_id}/year-end-corrections",
    tag = "leave",
    operation_id = "correctEmployeeLeaveYearEnd",
    params(LeaveEmployeePath),
    request_body = LeaveYearEndCorrectionInput,
    responses(
        (status = 200, description = "The employee's leave year after the correction; the line and every correction stay.", body = EmployeeBalanceYear),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn correct_employee_leave_year_end(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LeaveEmployeePath>,
    ApiJson(input): ApiJson<LeaveYearEndCorrectionInput>,
) -> Result<ApiJson<EmployeeBalanceYear>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::years::correct(&module(&state), &caller, &meta, path.employee_id, &input).await?,
    ))
}

// --- requests -------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/leave/me",
    tag = "leave",
    operation_id = "getMyLeave",
    responses(
        (status = 200, description = "Your own employee record, if your user is linked to one.", body = MyLeave),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_my_leave(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<MyLeave>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::requests::me(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/leave/day-count",
    tag = "leave",
    operation_id = "countLeaveDays",
    params(DayCountQuery),
    responses(
        (status = 200, description = "How many days a leave of the type counts between the dates.", body = DayCountResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn count_leave_days(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<DayCountQuery>,
) -> Result<ApiJson<DayCountResult>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::requests::day_count_of(
            &module(&state),
            &caller,
            &query.leave_type_code,
            query.start_date,
            query.end_date,
            query.event_date,
            query.employee_id,
            query.day_part,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/leave/calendar",
    tag = "leave",
    operation_id = "listLeaveCalendar",
    params(LeaveCalendarQuery),
    responses(
        (status = 200, description = "A page of the pending and approved leave that touches the range, earliest start first.", body = LeaveCalendarPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_leave_calendar(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<LeaveCalendarQuery>,
) -> Result<ApiJson<LeaveCalendarPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::team_calendar::list(&module(&state), &caller, query.from, query.to, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/leave/requests",
    tag = "leave",
    operation_id = "listLeaveRequests",
    params(LeaveRequestQuery),
    responses(
        (status = 200, description = "A page of leave requests, newest start date first.", body = LeaveRequestPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_leave_requests(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<LeaveRequestQuery>,
) -> Result<ApiJson<LeaveRequestPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = RequestFilter {
        employee_id: query.employee_id,
        status: query.status,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::requests::list(&module(&state), &caller, &filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/leave/requests",
    tag = "leave",
    operation_id = "submitLeaveRequest",
    request_body = LeaveRequestInput,
    responses(
        (status = 201, description = "The leave request, PENDING in its approval chain.", body = LeaveRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn submit_leave_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<LeaveRequestInput>,
) -> Result<(StatusCode, ApiJson<LeaveRequest>), ApiError> {
    let caller = caller(&state, principal);
    let created = leave::requests::submit(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/leave/requests/{leave_request_id}",
    tag = "leave",
    operation_id = "getLeaveRequest",
    params(LeaveRequestPath),
    responses(
        (status = 200, description = "The leave request.", body = LeaveRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_leave_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LeaveRequestPath>,
) -> Result<ApiJson<LeaveRequest>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::requests::get(&module(&state), &caller, path.leave_request_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/leave/requests/{leave_request_id}/cancellation",
    tag = "leave",
    operation_id = "previewLeaveCancellation",
    params(LeaveRequestPath),
    responses(
        (status = 200, description = "What taking this approved leave back would do: the days, the balance before and after, and the pay runs it touches. Nothing is changed. Needs `leave.type.manage` on the employee; 400 `leave_request_id: OWN_LEAVE` for one's own leave; 409 `status: NOT_APPROVED` unless it is approved. A locked pay run is no error here but `refusal`.", body = LeaveCancellationPreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_leave_cancellation(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LeaveRequestPath>,
) -> Result<ApiJson<LeaveCancellationPreview>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::cancel::preview(&module(&state), &caller, path.leave_request_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/leave/requests/{leave_request_id}/cancellation",
    tag = "leave",
    operation_id = "cancelApprovedLeave",
    params(LeaveRequestPath),
    request_body = CancelLeaveInput,
    responses(
        (status = 200, description = "HR took the approved leave back: CANCELLED with `cancellation`, the days are back in the balance and attendance no longer counts them as leave, the open tasks a rule made for it are cancelled, and the employee is told (LEAVE_CANCELLED). Pressed again: the same answer, nothing happens twice. Needs `leave.type.manage` on the employee; 400 `leave_request_id: OWN_LEAVE`, `reason: LENGTH`; 409 `status: NOT_APPROVED`, `pay_run: PAYROLL_LOCKED` (a day is in a locked pay run: correct it with an entry in the next run), `month: PAYROLL_BUSY` (try again), `balance: DAYS_NOT_COUNTED` (imported leave that is not in the used days). Audited.", body = LeaveRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn cancel_approved_leave(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LeaveRequestPath>,
    ApiJson(input): ApiJson<CancelLeaveInput>,
) -> Result<ApiJson<LeaveRequest>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::cancel::cancel(
            &module(&state),
            &caller,
            &meta,
            path.leave_request_id,
            &input,
        )
        .await?,
    ))
}
