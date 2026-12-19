//! What still waits over all payroll months (T-0231): `/v1/payroll/open-differences` and
//! `/v1/payroll/open-payments`. Read only. Thin HTTP layer over `payroll::open_differences` and
//! `payroll::open_payments`.

use axum::extract::State;
use kernel::PageRequest;
use payroll::open_differences::{
    self, OpenAttendanceDifferencePage, OpenDifferenceFilter, OpenDifferenceState,
};
use payroll::open_payments::{self, OpenSalaryFilter, OpenSalaryPage, OpenSalaryStatus};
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
pub struct OpenDifferenceQuery {
    pub legal_entity_id: Option<Uuid>,
    /// The month of the changed day (`YYYY-MM`).
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: Option<String>,
    /// The month whose salary HR added it to (`YYYY-MM`).
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub salary_month: Option<String>,
    /// What it waits for.
    #[param(inline)]
    pub state: Option<OpenDifferenceState>,
    pub employee_id: Option<Uuid>,
    /// Part of the name or the employee code (at most 100 characters).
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
pub struct OpenSalaryQuery {
    pub legal_entity_id: Option<Uuid>,
    /// The salary month (`YYYY-MM`).
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: Option<String>,
    #[param(inline)]
    pub status: Option<OpenSalaryStatus>,
    /// Only those that wait at least this many days.
    #[param(minimum = 0)]
    pub min_days: Option<u32>,
    /// Part of the name or the employee code (at most 100 characters).
    pub q: Option<String>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/open-differences",
    tag = "payroll",
    operation_id = "listOpenAttendanceDifferences",
    params(OpenDifferenceQuery),
    responses(
        (status = 200, description = "Every attendance difference of the company that no locked salary has paid or taken, over all months and with the reason it waits, the oldest day first, also of people who left. Needs payroll.run.read.", body = OpenAttendanceDifferencePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_open_attendance_differences(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<OpenDifferenceQuery>,
) -> Result<ApiJson<OpenAttendanceDifferencePage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = OpenDifferenceFilter {
        legal_entity_id: query.legal_entity_id,
        month: query.month,
        salary_month: query.salary_month,
        state: query.state,
        employee_id: query.employee_id,
        q: query.q,
    };
    let caller = access::Caller {
        principal,
        access: state.access.as_ref(),
    };
    Ok(ApiJson(
        open_differences::list(&module(&state), &caller, &filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/open-payments",
    tag = "payroll",
    operation_id = "listOpenSalaries",
    params(OpenSalaryQuery),
    responses(
        (status = 200, description = "Who is still due over all locked months, by name, the oldest month first: not paid yet, or the employee says that nothing arrived. A salary that goes with a later one is a row of its own (CARRIED, with_month) and is not in the sum due. Needs payroll.run.read. Months locked before payments were recorded are not in it.", body = OpenSalaryPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_open_salaries(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<OpenSalaryQuery>,
) -> Result<ApiJson<OpenSalaryPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = OpenSalaryFilter {
        legal_entity_id: query.legal_entity_id,
        month: query.month,
        status: query.status,
        min_days: query.min_days,
        q: query.q,
    };
    let caller = access::Caller {
        principal,
        access: state.access.as_ref(),
    };
    Ok(ApiJson(
        open_payments::list(&module(&state), &caller, &filter, &page).await?,
    ))
}
