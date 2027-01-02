//! Business trips (T-0270, migration 0173): `/v1/payroll/trips`. Thin HTTP layer over `payroll::trips`.

use axum::extract::State;
use axum::http::StatusCode;
use kernel::PageRequest;
use payroll::trips::{
    self, Trip, TripAmountInput, TripFilter, TripForm, TripInput, TripPage, TripStatus,
    TripWithdrawInput,
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::payroll::module;

fn caller(state: &AppState, principal: access::Principal) -> access::Caller<'_> {
    access::Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PayrollTripPath {
    pub trip_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ListPayrollTripsQuery {
    /// One employee (scope-checked). Omit: the whole company with a company-wide `payroll.trip.read`, otherwise your own.
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<TripStatus>,
    /// Part of the employee's name or number, at most 100 characters.
    #[param(max_length = 100)]
    pub q: Option<String>,
    /// true: only approved trips without an amount that were not paid outside payroll.
    pub needs_amount: Option<bool>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayrollTripFormQuery {
    /// Omit for yourself.
    pub employee_id: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/trips",
    tag = "payroll",
    operation_id = "listPayrollTrips",
    params(ListPayrollTripsQuery),
    responses(
        (status = 200, description = "A page of business trips, latest first day first. Needs payroll.trip.read: on the employee when filtered, company-wide for the whole company, otherwise the caller's own.", body = TripPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_payroll_trips(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ListPayrollTripsQuery>,
) -> Result<ApiJson<TripPage>, ApiError> {
    let caller = caller(&state, principal);
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = TripFilter {
        employee_id: query.employee_id,
        status: query.status,
        q: query.q,
        needs_amount: query.needs_amount.unwrap_or_default(),
    };
    Ok(ApiJson(
        trips::list(&module(&state), &caller, &filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/trips",
    tag = "payroll",
    operation_id = "submitPayrollTrip",
    request_body = TripInput,
    responses(
        (status = 201, description = "The trip, PENDING in its approval chain. For yourself: payroll.trip.request; for another employee: payroll.trip.request_on_behalf covering him. Audited.", body = Trip),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn submit_payroll_trip(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<TripInput>,
) -> Result<(StatusCode, ApiJson<Trip>), ApiError> {
    let caller = caller(&state, principal);
    let trip = trips::submit(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(trip)))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/trips/form",
    tag = "payroll",
    operation_id = "getPayrollTripForm",
    params(PayrollTripFormQuery),
    responses(
        (status = 200, description = "His trip policy, or null when none has him, and the cities a trip can go to. The rights of submitPayrollTrip.", body = TripForm),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_trip_form(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PayrollTripFormQuery>,
) -> Result<ApiJson<TripForm>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        trips::form(&module(&state), &caller, query.employee_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/trips/{trip_id}",
    tag = "payroll",
    operation_id = "getPayrollTrip",
    params(PayrollTripPath),
    responses(
        (status = 200, description = "The trip. Needs payroll.trip.read covering the employee, or the caller is a step of its approval chain.", body = Trip),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_trip(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollTripPath>,
) -> Result<ApiJson<Trip>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        trips::get(&module(&state), &caller, path.trip_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/payroll/trips/{trip_id}/amount",
    tag = "payroll",
    operation_id = "setPayrollTripAmount",
    params(PayrollTripPath),
    request_body = TripAmountInput,
    responses(
        (status = 200, description = "The trip. Needs payroll.trip.manage and payroll.run.read covering the employee. Audited.", body = Trip),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_payroll_trip_amount(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollTripPath>,
    ApiJson(input): ApiJson<TripAmountInput>,
) -> Result<ApiJson<Trip>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        trips::set_amount(&module(&state), &caller, &meta, path.trip_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/trips/{trip_id}/withdrawal",
    tag = "payroll",
    operation_id = "withdrawPayrollTrip",
    params(PayrollTripPath),
    request_body = TripWithdrawInput,
    responses(
        (status = 200, description = "The trip, WITHDRAWN. Your own, before its first day: payroll.trip.request. Anybody else's, at any time: payroll.trip.manage covering him. Audited.", body = Trip),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn withdraw_payroll_trip(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollTripPath>,
    ApiJson(input): ApiJson<TripWithdrawInput>,
) -> Result<ApiJson<Trip>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        trips::withdraw(&module(&state), &caller, &meta, path.trip_id, &input).await?,
    ))
}
