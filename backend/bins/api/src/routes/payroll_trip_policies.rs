//! The business trip policies of the company (T-0283, migration 0136): `/v1/payroll/trip-policies` and `/v1/payroll/trip-cities`.
//! Thin HTTP layer over `payroll::trip_policies`.

use axum::extract::State;
use axum::http::StatusCode;
use kernel::PageRequest;
use payroll::trip_policies::{
    self, TripCandidateFilter, TripCandidatePage, TripCity, TripCityInput, TripCityList,
    TripPolicy, TripPolicyInput, TripPolicyList, TripPolicyUpdate,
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
pub struct TripPolicyPath {
    pub policy_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct DeleteTripPolicyQuery {
    /// The `version` that was read.
    pub expected_version: i32,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct TripCandidatesQuery {
    /// The policy that is being changed: its own employees can be chosen, also those who left. Left out: a new policy.
    pub policy_id: Option<Uuid>,
    /// Part of the name or the employee number, at most 100 characters.
    pub q: Option<String>,
    /// Needs people.employee.read.
    pub work_location_id: Option<Uuid>,
    /// Exactly this unit, without the units below it.
    pub org_unit_id: Option<Uuid>,
    /// Needs people.employee.read.
    pub grade_id: Option<Uuid>,
    pub position_id: Option<Uuid>,
    pub legal_entity_id: Option<Uuid>,
    /// Items per page (1-200, default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/trip-policies",
    tag = "payroll",
    operation_id = "listTripPolicies",
    responses(
        (status = 200, description = "The business trip policies of the company with their destinations and the number of their employees; getTripPolicy has their names (T-0283). An approved business trip takes its amounts from them (T-0270). Needs payroll.run.read.", body = TripPolicyList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_trip_policies(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<TripPolicyList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        trip_policies::list(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/trip-policies",
    tag = "payroll",
    operation_id = "createTripPolicy",
    request_body = TripPolicyInput,
    responses(
        (status = 201, description = "The new policy. An employee has one trip policy at most. 400 `name` REQUIRED, TOO_LONG, INVALID_VALUE; `destinations`, `employee_ids` TOO_MANY; `destinations[n].city_id` DUPLICATE, NOT_FOUND; `destinations[n].travel_days`, `.accommodation`, `.transport`, `.food` OUT_OF_RANGE; `employee_ids[n]` DUPLICATE, NOT_FOUND (no active employee of the company). 409 `name` NAME_TAKEN; `employee_ids[n]` IN_OTHER_POLICY (the candidates say which). Needs payroll.component.manage. Audited.", body = TripPolicy),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_trip_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<TripPolicyInput>,
) -> Result<(StatusCode, ApiJson<TripPolicy>), ApiError> {
    let caller = caller(&state, principal);
    let policy = trip_policies::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(policy)))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/trip-policies/{policy_id}",
    tag = "payroll",
    operation_id = "getTripPolicy",
    params(TripPolicyPath),
    responses(
        (status = 200, description = "One trip policy. 404 unknown policy. Needs payroll.run.read.", body = TripPolicy),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_trip_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<TripPolicyPath>,
) -> Result<ApiJson<TripPolicy>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        trip_policies::get(&module(&state), &caller, path.policy_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/payroll/trip-policies/{policy_id}",
    tag = "payroll",
    operation_id = "replaceTripPolicy",
    params(TripPolicyPath),
    request_body = TripPolicyUpdate,
    responses(
        (status = 200, description = "The policy after the change; the whole policy is replaced, its destinations and employees included. Somebody who left the company and has the policy may stay in it. 404 unknown policy; 409 `expected_version` STALE_VERSION; else as createTripPolicy. Needs payroll.component.manage. Audited.", body = TripPolicy),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn replace_trip_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<TripPolicyPath>,
    ApiJson(input): ApiJson<TripPolicyUpdate>,
) -> Result<ApiJson<TripPolicy>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        trip_policies::replace(&module, &caller, &meta, path.policy_id, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/payroll/trip-policies/{policy_id}",
    tag = "payroll",
    operation_id = "deleteTripPolicy",
    params(TripPolicyPath, DeleteTripPolicyQuery),
    responses(
        (status = 204, description = "Deleted. Its employees are free for another policy; the cities stay. 404 unknown policy; 409 `expected_version` STALE_VERSION. Needs payroll.component.manage. Audited."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_trip_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<TripPolicyPath>,
    ApiQuery(query): ApiQuery<DeleteTripPolicyQuery>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    let (id, version) = (path.policy_id, query.expected_version);
    trip_policies::delete(&module(&state), &caller, &meta, id, version).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/payroll/trip-policies/candidates",
    tag = "payroll",
    operation_id = "listTripPolicyCandidates",
    params(TripCandidatesQuery),
    responses(
        (status = 200, description = "Who can be chosen for a trip policy: the active employees by name, number and job title, and what the list can be filtered by. Whoever has another trip policy is listed with its name and cannot be chosen. 404 unknown `policy_id`; 400 `q` TOO_LONG, `cursor` INVALID_VALUE (the list changed: begin again). Needs payroll.component.manage; `work_location_id` and `grade_id` also need people.employee.read, and their options are null without it.", body = TripCandidatePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_trip_policy_candidates(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<TripCandidatesQuery>,
) -> Result<ApiJson<TripCandidatePage>, ApiError> {
    let caller = caller(&state, principal);
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = TripCandidateFilter {
        policy_id: query.policy_id,
        q: query.q,
        work_location_id: query.work_location_id,
        org_unit_id: query.org_unit_id,
        grade_id: query.grade_id,
        position_id: query.position_id,
        legal_entity_id: query.legal_entity_id,
    };
    Ok(ApiJson(
        trip_policies::candidates(&module(&state), &caller, &filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/trip-cities",
    tag = "payroll",
    operation_id = "listTripCities",
    responses(
        (status = 200, description = "The cities a trip policy can name, by name. Needs payroll.run.read.", body = TripCityList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_trip_cities(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<TripCityList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        trip_policies::cities(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/trip-cities",
    tag = "payroll",
    operation_id = "createTripCity",
    request_body = TripCityInput,
    responses(
        (status = 201, description = "The new city; it stays for every policy of the company. 400 `name` REQUIRED, TOO_LONG, INVALID_VALUE; 409 `name` NAME_TAKEN, in any spelling. Needs payroll.component.manage. Audited.", body = TripCity),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_trip_city(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<TripCityInput>,
) -> Result<(StatusCode, ApiJson<TripCity>), ApiError> {
    let caller = caller(&state, principal);
    let city = trip_policies::add_city(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(city)))
}
