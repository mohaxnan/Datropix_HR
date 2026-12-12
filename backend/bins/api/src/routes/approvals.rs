//! `/v1/approvals/*`: request types, chains, requests, decisions, delegations, history (T-0113).
//! Thin HTTP layer: every rule (permission / authority first, state machine, history, audit and
//! outbox in the same transaction) lives in the `approvals` crate. Every endpoint needs an
//! authenticated caller (401 otherwise).

use std::sync::Arc;

use access::Caller;
use approvals::Approvals;
use approvals::config::{
    Chain, ChainInput, ChainPage, RequestType, RequestTypeInput, RequestTypePage, RequestTypeUpdate,
};
use approvals::delegations::{Delegation, DelegationInput, DelegationPage};
use approvals::requests::{
    ApprovalRequest, CancelInput, DecisionInput, HistoryPage, RequestDetail, RequestPage,
    ResubmitInput, SubmitInput,
};
use axum::extract::State;
use axum::http::StatusCode;
use kernel::{PageRequest, SystemClock};
use people::directory::PeopleDirectory;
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

/// The engine with the people directory (T-0118): a subject is an employee; a `subject_ref` that
/// is not an employee is still read as a membership (design delta D2). Carries every owning
/// module's cancel guard, so the generic cancel endpoint enforces their rules (T-0136: discipline),
/// and every decide guard (T-0142: no penalty approval inside the employee's statement window).
fn engine(state: &AppState) -> Approvals {
    let engine = cancel_guards().into_iter().fold(
        Approvals::new(
            state.database.clone(),
            Arc::new(PeopleDirectory),
            Arc::new(SystemClock),
        ),
        Approvals::with_cancel_guard,
    );
    decide_guards()
        .into_iter()
        .fold(engine, Approvals::with_decide_guard)
}

/// The modules' decide guards of the generic engine.
fn decide_guards() -> Vec<Arc<dyn approvals::DecideGuard>> {
    vec![discipline::decide_guard(Arc::new(SystemClock))]
}

/// The modules' cancel guards of the generic engine.
fn cancel_guards() -> Vec<Arc<dyn approvals::CancelGuard>> {
    vec![discipline::cancel_guard()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The generic cancel endpoint's engine refuses the subject's own penalty cancel and nothing
    /// else (leave stays cancellable by its employee).
    #[test]
    fn the_generic_engine_carries_the_discipline_cancel_guard() {
        let guards = cancel_guards();
        let me = Uuid::now_v7();
        let attempt = |code: &'static str| approvals::CancelAttempt {
            request_type_code: code,
            subject_ref: Uuid::now_v7(),
            subject_membership: Some(me),
            caller_membership: me,
        };
        let refused = |code| guards.iter().any(|g| g.check(&attempt(code)).is_err());
        assert!(refused(discipline::APPROVAL_TYPE_CODE));
        assert!(!refused("leave"));
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct RequestTypePath {
    pub request_type_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ChainPath {
    pub chain_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct RequestPath {
    pub request_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct DelegationPath {
    pub delegation_id: Uuid,
}

/// The history list: one actor (default: you), `limit` / `cursor` as every list.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct HistoryQuery {
    /// Whose decisions; omit for your own. Anyone else needs `approvals.request.read`.
    pub actor_membership_id: Option<Uuid>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

// --- request types --------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/approvals/request-types",
    tag = "approvals",
    operation_id = "listRequestTypes",
    responses(
        (status = 200, description = "Every request type of the company.", body = RequestTypePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_request_types(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<RequestTypePage>, ApiError> {
    let page = approvals::config::list_types(&engine(&state), &caller(&state, principal)).await?;
    Ok(ApiJson(page))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/request-types",
    tag = "approvals",
    operation_id = "createRequestType",
    request_body = RequestTypeInput,
    responses(
        (status = 201, description = "The created request type.", body = RequestType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_request_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<RequestTypeInput>,
) -> Result<(StatusCode, ApiJson<RequestType>), ApiError> {
    let created =
        approvals::config::create_type(&engine(&state), &caller(&state, principal), &meta, &input)
            .await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    put,
    path = "/v1/approvals/request-types/{request_type_id}",
    tag = "approvals",
    operation_id = "updateRequestType",
    params(RequestTypePath),
    request_body = RequestTypeUpdate,
    responses(
        (status = 200, description = "The updated request type.", body = RequestType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_request_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RequestTypePath>,
    ApiJson(input): ApiJson<RequestTypeUpdate>,
) -> Result<ApiJson<RequestType>, ApiError> {
    let updated = approvals::config::update_type(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.request_type_id,
        &input,
    )
    .await?;
    Ok(ApiJson(updated))
}

// --- chains ---------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/approvals/request-types/{request_type_id}/chains",
    tag = "approvals",
    operation_id = "listApprovalChains",
    params(RequestTypePath),
    responses(
        (status = 200, description = "The chains of the request type, highest priority first.", body = ChainPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_chains(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<RequestTypePath>,
) -> Result<ApiJson<ChainPage>, ApiError> {
    let page = approvals::config::list_chains(
        &engine(&state),
        &caller(&state, principal),
        path.request_type_id,
    )
    .await?;
    Ok(ApiJson(page))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/request-types/{request_type_id}/chains",
    tag = "approvals",
    operation_id = "createApprovalChain",
    params(RequestTypePath),
    request_body = ChainInput,
    responses(
        (status = 201, description = "The created chain.", body = Chain),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_chain(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RequestTypePath>,
    ApiJson(input): ApiJson<ChainInput>,
) -> Result<(StatusCode, ApiJson<Chain>), ApiError> {
    let chain = approvals::config::create_chain(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.request_type_id,
        &input,
    )
    .await?;
    Ok((StatusCode::CREATED, ApiJson(chain)))
}

#[utoipa::path(
    put,
    path = "/v1/approvals/chains/{chain_id}",
    tag = "approvals",
    operation_id = "updateApprovalChain",
    params(ChainPath),
    request_body = ChainInput,
    responses(
        (status = 200, description = "The updated chain (version + 1).", body = Chain),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_chain(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ChainPath>,
    ApiJson(input): ApiJson<ChainInput>,
) -> Result<ApiJson<Chain>, ApiError> {
    let chain = approvals::config::update_chain(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.chain_id,
        &input,
    )
    .await?;
    Ok(ApiJson(chain))
}

// --- requests -------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/approvals/requests",
    tag = "approvals",
    operation_id = "listMyRequests",
    params(PageQuery),
    responses(
        (status = 200, description = "Your own requests, newest first.", body = RequestPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_my_requests(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<RequestPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let requests =
        approvals::requests::list_mine(&engine(&state), &caller(&state, principal), &page).await?;
    Ok(ApiJson(requests))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/requests",
    tag = "approvals",
    operation_id = "submitRequest",
    request_body = SubmitInput,
    responses(
        (status = 201, description = "The submitted request, waiting at step 1.", body = ApprovalRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn submit_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<SubmitInput>,
) -> Result<(StatusCode, ApiJson<ApprovalRequest>), ApiError> {
    let request =
        approvals::requests::submit(&engine(&state), &caller(&state, principal), &meta, &input)
            .await?;
    Ok((StatusCode::CREATED, ApiJson(request)))
}

#[utoipa::path(
    get,
    path = "/v1/approvals/requests/{request_id}",
    tag = "approvals",
    operation_id = "getRequest",
    params(RequestPath),
    responses(
        (status = 200, description = "The request with its steps and full history.", body = RequestDetail),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<RequestPath>,
) -> Result<ApiJson<RequestDetail>, ApiError> {
    let detail =
        approvals::requests::get(&engine(&state), &caller(&state, principal), path.request_id)
            .await?;
    Ok(ApiJson(detail))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/requests/{request_id}/decision",
    tag = "approvals",
    operation_id = "decideRequest",
    params(RequestPath),
    request_body = DecisionInput,
    responses(
        (status = 200, description = "The request after the decision.", body = ApprovalRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn decide_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RequestPath>,
    ApiJson(input): ApiJson<DecisionInput>,
) -> Result<ApiJson<ApprovalRequest>, ApiError> {
    let request = approvals::requests::decide(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.request_id,
        &input,
    )
    .await?;
    Ok(ApiJson(request))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/requests/{request_id}/cancel",
    tag = "approvals",
    operation_id = "cancelRequest",
    params(RequestPath),
    request_body = CancelInput,
    responses(
        (status = 200, description = "The cancelled request.", body = ApprovalRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn cancel_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RequestPath>,
    ApiJson(input): ApiJson<CancelInput>,
) -> Result<ApiJson<ApprovalRequest>, ApiError> {
    let request = approvals::requests::cancel(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.request_id,
        &input,
    )
    .await?;
    Ok(ApiJson(request))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/requests/{request_id}/resubmit",
    tag = "approvals",
    operation_id = "resubmitRequest",
    params(RequestPath),
    request_body = ResubmitInput,
    responses(
        (status = 200, description = "The request in its new round, waiting at step 1.", body = ApprovalRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn resubmit_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RequestPath>,
    ApiJson(input): ApiJson<ResubmitInput>,
) -> Result<ApiJson<ApprovalRequest>, ApiError> {
    let request = approvals::requests::resubmit(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.request_id,
        &input,
    )
    .await?;
    Ok(ApiJson(request))
}

#[utoipa::path(
    get,
    path = "/v1/approvals/inbox",
    tag = "approvals",
    operation_id = "listApprovalInbox",
    params(PageQuery),
    responses(
        (status = 200, description = "Requests waiting for your decision, oldest first.", body = RequestPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_inbox(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<RequestPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let requests =
        approvals::requests::inbox(&engine(&state), &caller(&state, principal), &page).await?;
    Ok(ApiJson(requests))
}

#[utoipa::path(
    get,
    path = "/v1/approvals/history",
    tag = "approvals",
    operation_id = "listApprovalHistory",
    params(HistoryQuery),
    responses(
        (status = 200, description = "History rows written by one actor, newest first.", body = HistoryPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_history(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<HistoryQuery>,
) -> Result<ApiJson<HistoryPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let history = approvals::requests::history_by_actor(
        &engine(&state),
        &caller(&state, principal),
        query.actor_membership_id,
        &page,
    )
    .await?;
    Ok(ApiJson(history))
}

// --- delegations ----------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/approvals/delegations",
    tag = "approvals",
    operation_id = "listDelegations",
    params(PageQuery),
    responses(
        (status = 200, description = "Delegations from or to you, newest first.", body = DelegationPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_delegations(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<DelegationPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let delegations =
        approvals::delegations::list_mine(&engine(&state), &caller(&state, principal), &page)
            .await?;
    Ok(ApiJson(delegations))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/delegations",
    tag = "approvals",
    operation_id = "createDelegation",
    request_body = DelegationInput,
    responses(
        (status = 201, description = "The created delegation.", body = Delegation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_delegation(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<DelegationInput>,
) -> Result<(StatusCode, ApiJson<Delegation>), ApiError> {
    let delegation =
        approvals::delegations::create(&engine(&state), &caller(&state, principal), &meta, &input)
            .await?;
    Ok((StatusCode::CREATED, ApiJson(delegation)))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/delegations/{delegation_id}/revoke",
    tag = "approvals",
    operation_id = "revokeDelegation",
    params(DelegationPath),
    responses(
        (status = 200, description = "The revoked delegation.", body = Delegation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn revoke_delegation(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DelegationPath>,
) -> Result<ApiJson<Delegation>, ApiError> {
    let delegation = approvals::delegations::revoke(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.delegation_id,
    )
    .await?;
    Ok(ApiJson(delegation))
}
