//! Resignation requests (card T-0257 slice 1): the employee's own (`/v1/me/resignation-requests`), HR's
//! list and read (`/v1/eos/resignation-requests`) and where the company stands with the kind
//! (`/v1/eos/resignation-settings`). Thin HTTP layer over `eos::resignations`: every rule (permission
//! first, the notice figures, the approval request in the same transaction, audit) lives there.
//!
//! The kind is switched on by the company itself: its approvals request type `resignation` starts
//! switched off and without a chain; no approver is named anywhere in the server.

use access::Caller;
use axum::extract::State;
use axum::http::StatusCode;
use eos::resignations::{
    self, MyResignationRequests, ResignationFilter, ResignationRequest, ResignationRequestInput,
    ResignationRequestPage, ResignationSettings, ResignationStatus,
};
use kernel::PageRequest;
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::eos::module;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ResignationRequestPath {
    pub request_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ResignationRequestQuery {
    #[param(inline)]
    pub status: Option<ResignationStatus>,
    pub employee_id: Option<Uuid>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/me/resignation-requests",
    tag = "me",
    operation_id = "listMyResignationRequests",
    responses(
        (status = 200, description = "The caller's own resignation requests, newest first (at most 20), with his note, and whether the company takes such requests (`available`: the kind is switched on and has a chain, and the caller has an employee file). Needs approvals.request.submit.", body = MyResignationRequests),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_my_resignation_requests(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<MyResignationRequests>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(resignations::mine(&module(&state), &caller).await?))
}

#[utoipa::path(
    post,
    path = "/v1/me/resignation-requests",
    tag = "me",
    operation_id = "createMyResignationRequest",
    request_body = ResignationRequestInput,
    responses(
        (status = 201, description = "The caller's own resignation request, PENDING: an approval request of type `resignation` that the company's chain decides. The notice required of him by his contract, the days he gives and the shortfall are stored and shown to the approver (information, never a refusal). Finally approved, one exit case is opened and tied to the request. Needs approvals.request.submit and an employee file (400 `employee_id` NOT_LINKED) of an active employee (400 `employee_id` INACTIVE). 400 `last_working_day` IN_THE_PAST / TOO_FAR_AHEAD, `reason_note` REQUIRED (with OTHER) / TOO_LONG; 409 `request_type_code` NOT_AVAILABLE (the kind is not switched on or has no chain), `status` REQUEST_OPEN, `employee_id` OPEN_CASE. Audited without the note.", body = ResignationRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_my_resignation_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<ResignationRequestInput>,
) -> Result<(StatusCode, ApiJson<ResignationRequest>), ApiError> {
    let caller = caller(&state, principal);
    let created = resignations::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    post,
    path = "/v1/me/resignation-requests/{request_id}/withdraw",
    tag = "me",
    operation_id = "withdrawMyResignationRequest",
    params(ResignationRequestPath),
    responses(
        (status = 200, description = "The request, WITHDRAWN: its approval request is cancelled in the same transaction and no exit case is opened. Possible until the final approval, whatever the type's own cancel setting. Only the caller's own (another's or unknown: 404); 409 `status` NOT_PENDING. Audited.", body = ResignationRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn withdraw_my_resignation_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ResignationRequestPath>,
) -> Result<ApiJson<ResignationRequest>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        resignations::withdraw(&module(&state), &caller, &meta, path.request_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/eos/resignation-settings",
    tag = "eos",
    operation_id = "getResignationSettings",
    responses(
        (status = 200, description = "Where the company stands with resignation requests: the approvals request type to switch on and give a chain (`/v1/approvals/request-types/{request_type_id}`), whether it is enabled, its active chains, and whether employees can send a request. The type starts switched off and without a chain. Needs eos.exit.read.", body = ResignationSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_resignation_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<ResignationSettings>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        resignations::settings(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/eos/resignation-requests",
    tag = "eos",
    operation_id = "listResignationRequests",
    params(ResignationRequestQuery),
    responses(
        (status = 200, description = "Resignation requests of the company in every status, newest first (no note). Needs eos.exit.read.", body = ResignationRequestPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_resignation_requests(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ResignationRequestQuery>,
) -> Result<ApiJson<ResignationRequestPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = ResignationFilter {
        status: query.status,
        employee_id: query.employee_id,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        resignations::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/eos/resignation-requests/{request_id}",
    tag = "eos",
    operation_id = "getResignationRequest",
    params(ResignationRequestPath),
    responses(
        (status = 200, description = "One resignation request with the employee's reason and note, the approval request that decides it and the exit case it opened. For holders of eos.exit.read and for whoever is a step of the request's own approval path (this is where an approver reads the reason: it is never an approval fact); anyone else: 403. Unknown or another company's: 404 for a holder of the right.", body = ResignationRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_resignation_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<ResignationRequestPath>,
) -> Result<ApiJson<ResignationRequest>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        resignations::get(&module(&state), &caller, path.request_id).await?,
    ))
}
