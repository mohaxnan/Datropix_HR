//! `/v1/today/*`: the Today board (T-0119). Thin HTTP layer: the permission check
//! (`today.board.read`), the caller's scope and every rule live in the `today` crate. Every
//! endpoint needs an authenticated caller.

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::StatusCode;
use kernel::{AppError, PageRequest, SystemClock};
use people::documents::DocumentType;
use serde::Deserialize;
use tasks::model::TaskState;
use today::Today;
use today::alerts::{AlertFilter, AlertPage};
use today::board::{
    Absences, ContractDateList, ExpiringDocumentList, Headcount, PeopleEvents, TodaySummary,
};
use today::person::{
    EmployeeOverview, OverviewTask, OverviewTaskState, PersonTasks, PersonTasksFuture,
};
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::Authenticated;
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::people::EmployeePath;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

fn module(state: &AppState) -> Today {
    Today::new(state.database.clone(), Arc::new(SystemClock))
}

/// The tasks module as the first page of a person sees it.
struct ApiPersonTasks {
    state: AppState,
}

impl PersonTasks for ApiPersonTasks {
    fn open_about<'a>(
        &'a self,
        caller: Caller<'a>,
        employee_id: Uuid,
        limit: u32,
    ) -> PersonTasksFuture<'a> {
        Box::pin(async move {
            let module = crate::routes::tasks::module(&self.state);
            let page = PageRequest::new(Some(limit), None)?;
            let found = tasks::tasks::open_about(&module, &caller, employee_id, &page).await?;
            let more = found.page.next_cursor().is_some();
            let items = found
                .items
                .into_iter()
                .map(|task| {
                    Ok(OverviewTask {
                        id: task.id,
                        number: task.number,
                        title: task.title,
                        title_key: task.title_key,
                        state: match task.state {
                            TaskState::Open => OverviewTaskState::Open,
                            TaskState::InProgress => OverviewTaskState::InProgress,
                            TaskState::Waiting => OverviewTaskState::Waiting,
                            // Only open tasks were asked for.
                            TaskState::Done | TaskState::Cancelled => {
                                return Err(AppError::internal());
                            }
                        },
                        due_on: task.due_on,
                        overdue_days: task.overdue_days,
                        assignee: task.assignee.and_then(|member| member.employee),
                    })
                })
                .collect::<Result<Vec<_>, AppError>>()?;
            Ok((items, more))
        })
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct AlertPath {
    pub alert_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct DocumentWindowQuery {
    /// Days ahead, 1–365 (default 90). Already expired documents are always included.
    #[param(minimum = 1, maximum = 365)]
    pub within_days: Option<u32>,
    #[param(inline)]
    pub document_type: Option<DocumentType>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ContractWindowQuery {
    /// Days ahead, 1–365 (default 90).
    #[param(minimum = 1, maximum = 365)]
    pub within_days: Option<u32>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AlertQuery {
    /// Only alerts you have not read yet (default false). Dismissed alerts are never listed.
    pub unread_only: Option<bool>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/overview",
    tag = "people",
    operation_id = "getEmployeeOverview",
    params(EmployeePath),
    responses(
        (status = 200, description = "The first page of the employee's file. A part you may not read is CLOSED and empty.", body = EmployeeOverview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_employee_overview(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<EmployeeOverview>, ApiError> {
    let caller = caller(&state, principal);
    let tasks = ApiPersonTasks {
        state: state.clone(),
    };
    Ok(ApiJson(
        today::person::overview(&module(&state), &caller, path.employee_id, &tasks).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/today/summary",
    tag = "today",
    operation_id = "getTodaySummary",
    responses(
        (status = 200, description = "The board's counters for the people in your scope.", body = TodaySummary),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_today_summary(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<TodaySummary>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        today::board::summary(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/today/documents",
    tag = "today",
    operation_id = "listTodayDocuments",
    params(DocumentWindowQuery),
    responses(
        (status = 200, description = "Identity documents expiring in the window or already expired, soonest first.", body = ExpiringDocumentList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_today_documents(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<DocumentWindowQuery>,
) -> Result<ApiJson<ExpiringDocumentList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        today::board::documents(
            &module(&state),
            &caller,
            query.within_days,
            query.document_type,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/today/contracts",
    tag = "today",
    operation_id = "listTodayContracts",
    params(ContractWindowQuery),
    responses(
        (status = 200, description = "Contract ends and probation ends in the window, soonest first.", body = ContractDateList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_today_contracts(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ContractWindowQuery>,
) -> Result<ApiJson<ContractDateList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        today::board::contracts(&module(&state), &caller, query.within_days).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/today/absences",
    tag = "today",
    operation_id = "listTodayAbsences",
    responses(
        (status = 200, description = "Approved leave covering today and this week.", body = Absences),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_today_absences(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<Absences>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        today::board::absences(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/today/people-events",
    tag = "today",
    operation_id = "listTodayPeopleEvents",
    responses(
        (status = 200, description = "New hires and (when the company enabled them) birthdays of this week.", body = PeopleEvents),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_today_people_events(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<PeopleEvents>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        today::board::people_events(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/today/headcount",
    tag = "today",
    operation_id = "getTodayHeadcount",
    responses(
        (status = 200, description = "Active employees in your scope per legal entity and org unit.", body = Headcount),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_today_headcount(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<Headcount>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        today::board::headcount(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/today/alerts",
    tag = "today",
    operation_id = "listTodayAlerts",
    params(AlertQuery),
    responses(
        (status = 200, description = "Alerts in your scope you have not dismissed, soonest due date first.", body = AlertPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_today_alerts(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<AlertQuery>,
) -> Result<ApiJson<AlertPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = AlertFilter {
        unread_only: query.unread_only.unwrap_or(false),
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        today::alerts::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/today/alerts/{alert_id}/read",
    tag = "today",
    operation_id = "markTodayAlertRead",
    params(AlertPath),
    responses(
        (status = 204, description = "Marked as read (for you only)."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn mark_today_alert_read(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<AlertPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    today::alerts::mark_read(&module(&state), &caller, path.alert_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/v1/today/alerts/{alert_id}/dismiss",
    tag = "today",
    operation_id = "dismissTodayAlert",
    params(AlertPath),
    responses(
        (status = 204, description = "Dismissed (for you only); it is no longer listed."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn dismiss_today_alert(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<AlertPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    today::alerts::dismiss(&module(&state), &caller, path.alert_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
