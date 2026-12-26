//! `/v1/people/structure*` — the structure overview: numbers, gaps and assigning in place (card
//! T-0263 slice 1). The rules live in `people::structure`; these handlers only translate HTTP.

use axum::extract::State;
use kernel::PageRequest;
use people::structure::{
    StructureAssignInput, StructureAssignResult, StructureGap, StructureGapPage, StructureOverview,
};
use serde::Deserialize;
use utoipa::IntoParams;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::AppState;
use crate::routes::people::{caller, ctx, sheet_dates};

/// Which gap, and paging.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct StructureGapQuery {
    /// The gap to list.
    #[param(inline)]
    pub gap: StructureGap,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/people/structure",
    tag = "people",
    operation_id = "getStructureOverview",
    responses(
        (status = 200, description = "The structure in numbers and its gaps. Needs people.employee.read at any scope: the employee numbers count ACTIVE employees within the reader's reach (`limited`); units, work locations, positions and units without a head only for a company-wide reader (null otherwise).", body = StructureOverview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_structure_overview(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<StructureOverview>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::structure::overview(&ctx(&state, &caller)).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/people/structure/gaps",
    tag = "people",
    operation_id = "listStructureGap",
    params(StructureGapQuery),
    responses(
        (status = 200, description = "The ACTIVE employees of one gap within the reader's reach, by employee code. Needs people.employee.read at any scope.", body = StructureGapPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_structure_gap(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<StructureGapQuery>,
) -> Result<ApiJson<StructureGapPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::structure::gap(&ctx(&state, &caller), query.gap, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/structure/assign",
    tag = "people",
    operation_id = "assignStructure",
    request_body = StructureAssignInput,
    responses(
        (status = 200, description = "Each employee's own dated change, as on the employee file (applied up to today, else waiting; audited), or why it was refused. Needs people.employee.write for the whole company. 400 for the whole request: `employee_ids` REQUIRED / TOO_MANY / DUPLICATE, `reason`, `effective_date` TOO_FAR_AHEAD, `value` INVALID_REFERENCE.", body = StructureAssignResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn assign_structure(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<StructureAssignInput>,
) -> Result<ApiJson<StructureAssignResult>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::structure::assign(&ctx(&state, &caller), &meta, &input, &sheet_dates()).await?,
    ))
}
