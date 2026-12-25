//! `/v1/people/chart*` — the people chart along the reporting line, opened level by level (card
//! T-0263 slice 2). The rules live in `people::chart`; these handlers only translate HTTP.

use axum::extract::State;
use kernel::PageRequest;
use people::chart::{ChartLevel, ChartPerson};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::Authenticated;
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::people::{caller, ctx};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ChartPath {
    pub employee_id: Uuid,
}

/// Paging of one level.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ChartLevelQuery {
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/people/chart",
    tag = "people",
    operation_id = "listChartTop",
    params(ChartLevelQuery),
    responses(
        (status = 200, description = "The reader's top level of the people chart, by employee code: the ACTIVE employees in his reach whose manager is not in his reach or is no longer active (for a company-wide reader: those without a working manager). Each node counts his direct reports in reach. Needs people.employee.read at any scope.", body = ChartLevel),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_chart_top(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ChartLevelQuery>,
) -> Result<ApiJson<ChartLevel>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::chart::top(&ctx(&state, &caller), &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/people/chart/{employee_id}",
    tag = "people",
    operation_id = "getChartPerson",
    params(ChartPath),
    responses(
        (status = 200, description = "One person of the chart with the path above him (names only, also beyond the reader's reach: q667-8). Needs people.employee.read at any scope; 404 when he is not an ACTIVE employee within the reader's reach.", body = ChartPerson),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_chart_person(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<ChartPath>,
) -> Result<ApiJson<ChartPerson>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::chart::person(&ctx(&state, &caller), path.employee_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/people/chart/{employee_id}/reports",
    tag = "people",
    operation_id = "listChartReports",
    params(ChartPath, ChartLevelQuery),
    responses(
        (status = 200, description = "The ACTIVE direct reports of one person within the reader's reach, by employee code, each with his own direct-report count. Needs people.employee.read at any scope; 404 when the person is not an ACTIVE employee within the reader's reach.", body = ChartLevel),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_chart_reports(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<ChartPath>,
    ApiQuery(query): ApiQuery<ChartLevelQuery>,
) -> Result<ApiJson<ChartLevel>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::chart::reports(&ctx(&state, &caller), path.employee_id, &page).await?,
    ))
}
