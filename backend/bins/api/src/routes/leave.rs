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
use leave::changes::{
    ChangeFilter, LeaveChange, LeaveChangeInput, LeaveChangeKind, LeaveChangePage,
    LeaveChangePreview, LeaveChangeSheet,
};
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
use leave::returns::LeaveNotBackPage;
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
use crate::routes::tenancy::PageQuery;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

pub(crate) fn module(state: &AppState) -> Leave {
    Leave::new(state.database.clone(), Arc::new(SystemClock))
        .with_pay_runs(Arc::new(payroll::time_locks::LockedMonths))
        .with_settlements(Arc::new(eos::leavers::KnownLeavers))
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
        (status = 201, description = "The leave request, PENDING in its approval chain. 409 `settlement: SETTLED` (a final settlement that was sent or confirmed counted these days); the last approval is refused the same way on `request_id`.", body = LeaveRequest),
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
        (status = 200, description = "HR took the approved leave back: CANCELLED with `cancellation`, the days are back in the balance and attendance no longer counts them as leave, the open tasks a rule made for it are cancelled, and the employee is told (LEAVE_CANCELLED). Pressed again: the same answer, nothing happens twice. Needs `leave.type.manage` on the employee; 400 `leave_request_id: OWN_LEAVE`, `reason: LENGTH`; 409 `status: NOT_APPROVED`, `settlement: SETTLED` (a final settlement that was sent or confirmed counted this leave), `pay_run: PAYROLL_LOCKED` (a day is in a locked pay run: correct it with an entry in the next run), `month: PAYROLL_BUSY` (try again), `balance: DAYS_NOT_COUNTED` (imported leave that is not in the used days). Audited.", body = LeaveRequest),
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

// --- changes of an approved leave (T-0153) --------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct LeaveChangeQuery {
    /// One employee (scope-checked). Omit: everyone your `leave.request.read` covers (a manager: his team), and
    /// your own.
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<LeaveStatus>,
    #[param(inline)]
    pub kind: Option<LeaveChangeKind>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/leave/changes",
    tag = "leave",
    operation_id = "listLeaveChanges",
    params(LeaveChangeQuery),
    responses(
        (status = 200, description = "Requests to change an approved leave, newest first (T-0153). The approval request of one has the change as `entity_ref`, the employee as subject and the facts `leave_request_id`, `kind`, `leave_type_code`, `days` (dates the leave grows or shrinks by), `start_date`, `end_date_before`, `end_date_after` (not for CANCEL) and `return_date` (EARLY_RETURN, CONFIRM_RETURN).", body = LeaveChangePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_leave_changes(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<LeaveChangeQuery>,
) -> Result<ApiJson<LeaveChangePage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = ChangeFilter {
        employee_id: query.employee_id,
        status: query.status,
        kind: query.kind,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::changes::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/leave/not-back",
    tag = "leave",
    operation_id = "listLeaveNotBack",
    params(PageQuery),
    responses(
        (status = 200, description = "Who has not confirmed the return from an annual leave that ended, oldest end first (T-0153). Empty while `leave.return_confirmation_required` is false. Only leave that ended since it was switched on, and nobody who is on another approved leave today. A list, never an absence: attendance and pay do not read it. Everyone your `leave.request.read` covers (a manager: his team), and yourself.", body = LeaveNotBackPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_leave_not_back(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<LeaveNotBackPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::returns::not_back(&module(&state), &caller, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/leave/requests/{leave_request_id}/changes",
    tag = "leave",
    operation_id = "getLeaveChanges",
    params(LeaveRequestPath),
    responses(
        (status = 200, description = "The requests to change this leave, newest first, and which change the reader may send now (T-0153). Needs `leave.request.read` on the employee.", body = LeaveChangeSheet),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_leave_changes(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LeaveRequestPath>,
) -> Result<ApiJson<LeaveChangeSheet>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::changes::sheet(&module(&state), &caller, path.leave_request_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/leave/requests/{leave_request_id}/changes",
    tag = "leave",
    operation_id = "submitLeaveChange",
    params(LeaveRequestPath),
    request_body = LeaveChangeInput,
    responses(
        (status = 201, description = "The change waits in the approval chain of the type `leave_change`; the leave stays as it was approved until then. Withdraw it with `/v1/approvals/requests/{id}/cancel`. Your own leave needs `leave.request.submit`, another employee `leave.request.submit_on_behalf` with him in scope. Audited. Refusals: 404 unknown leave; 403 without the right on the employee; 409 `status: NOT_APPROVED`, `kind: CHANGE_OPEN` (one waits already), `kind: NOT_OPEN` (the reader may not send this change now: it is not in `follow_ups`), `settlement: SETTLED` (a final settlement that was sent or confirmed counted this leave), `pay_run: PAYROLL_LOCKED` (sick leave with a changed day in a locked pay run), `end_date: OVERLAPS`; 400 `return_date` REQUIRED | NOT_EXPECTED | OUT_OF_RANGE | IN_FUTURE, `end_date` REQUIRED | NOT_EXPECTED | OUT_OF_RANGE | SPAN_TOO_LONG | NO_LEAVE_DAYS | ABOVE_MAX_DAYS | ABOVE_YEARLY_LIMIT | INSUFFICIENT_BALANCE (the message tells the days left) | AFTER_EMPLOYMENT_END | PAPER_REQUIRED | MANDATORY_AFTER_BIRTH, `reason` REQUIRED | LENGTH.", body = LeaveChange),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn submit_leave_change(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LeaveRequestPath>,
    ApiJson(input): ApiJson<LeaveChangeInput>,
) -> Result<(StatusCode, ApiJson<LeaveChange>), ApiError> {
    let caller = caller(&state, principal);
    let sent = leave::changes::submit(
        &module(&state),
        &caller,
        &meta,
        path.leave_request_id,
        &input,
    )
    .await?;
    Ok((StatusCode::CREATED, ApiJson(sent)))
}

#[utoipa::path(
    post,
    path = "/v1/leave/requests/{leave_request_id}/changes/preview",
    tag = "leave",
    operation_id = "previewLeaveChange",
    params(LeaveRequestPath),
    request_body = LeaveChangeInput,
    responses(
        (status = 200, description = "What the change would do once approved: days, balance and the pay runs with a changed day. Nothing is written. The same rights and refusals as sending it, except that `reason` is not looked at.", body = LeaveChangePreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_leave_change(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LeaveRequestPath>,
    ApiJson(input): ApiJson<LeaveChangeInput>,
) -> Result<ApiJson<LeaveChangePreview>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        leave::changes::preview(&module(&state), &caller, path.leave_request_id, &input).await?,
    ))
}
