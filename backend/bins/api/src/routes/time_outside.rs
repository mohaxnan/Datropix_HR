//! T-0255 slice 1: the punches outside every punch window (`attendance::outside`). HTTP only; every rule and
//! right is in the module.

use attendance::outside::{
    self, OutsidePunch, OutsidePunchAcceptInput, OutsidePunchFilter, OutsidePunchPage,
    OutsidePunchState,
};
use axum::extract::State;
use axum::http::StatusCode;
use kernel::{CivilDate, PageRequest};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::time::{caller, module, time_module};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct OutsidePunchPath {
    pub punch_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct OutsidePunchQuery {
    /// One employee (scope-checked). Omit: everybody your `time.attendance.read` covers.
    pub employee_id: Option<Uuid>,
    /// First day the punches are shown on (`YYYY-MM-DD`).
    #[param(value_type = String, format = Date)]
    pub from: CivilDate,
    /// Last day, inclusive; at most 30 days after `from`.
    #[param(value_type = String, format = Date)]
    pub to: CivilDate,
    /// Omit: both.
    #[param(inline)]
    pub state: Option<OutsidePunchState>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/time/outside-punches",
    tag = "time",
    operation_id = "listOutsidePunches",
    params(OutsidePunchQuery),
    responses(
        (status = 200, description = "A page of the punches outside every punch window, oldest first. 400 `to` BEFORE_FROM / RANGE_TOO_LONG; `cursor` INVALID_VALUE.", body = OutsidePunchPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_outside_punches(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<OutsidePunchQuery>,
) -> Result<ApiJson<OutsidePunchPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = OutsidePunchFilter {
        employee_id: query.employee_id,
        from: query.from,
        to: query.to,
        state: query.state,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        outside::list(&module(&state), &caller, &filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/outside-punches/{punch_id}/acceptance",
    tag = "time",
    operation_id = "acceptOutsidePunch",
    params(OutsidePunchPath),
    request_body = OutsidePunchAcceptInput,
    responses(
        (status = 201, description = "The punch, ACCEPTED for its work day: that day is computed with it from now on; in a confirmed month that is a difference. 409 `punch_id` ALREADY_ACCEPTED / INSIDE_WINDOW; 400 `work_date` NOT_A_DAY_OF_THE_PUNCH.", body = OutsidePunch),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn accept_outside_punch(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<OutsidePunchPath>,
    ApiJson(input): ApiJson<OutsidePunchAcceptInput>,
) -> Result<(StatusCode, ApiJson<OutsidePunch>), ApiError> {
    let caller = caller(&state, principal);
    let accepted =
        outside::accept(&time_module(&state), &caller, &meta, path.punch_id, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(accepted)))
}

#[utoipa::path(
    delete,
    path = "/v1/time/outside-punches/{punch_id}/acceptance",
    tag = "time",
    operation_id = "unacceptOutsidePunch",
    params(OutsidePunchPath),
    responses(
        (status = 204, description = "Taken back: the punch waits again and its day is computed without it. 404 for an unknown punch or one that is not accepted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn unaccept_outside_punch(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<OutsidePunchPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    outside::unaccept(&time_module(&state), &caller, &meta, path.punch_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
