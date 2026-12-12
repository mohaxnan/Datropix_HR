//! `/v1/eos/*`: end-of-service settlements and rules (T-0122). Thin HTTP layer: every rule
//! (permission first, calculation, the approvals request in the same transaction, audit) lives in
//! the `eos` crate. End of service stays manual: the confirmation is the approval decision at
//! `/v1/approvals/requests/{approval_request_id}`. Every endpoint needs an authenticated caller.

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::StatusCode;
use eos::Eos;
use eos::settlements::{
    EosRulesInput, EosRulesList, EosRulesVersion, RecalculateInput, Settlement, SettlementDocument,
    SettlementFilter, SettlementInput, SettlementPage, SettlementStatus,
};
use kernel::{PageRequest, SystemClock};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

fn module(state: &AppState) -> Eos {
    Eos::new(state.database.clone(), Arc::new(SystemClock))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct SettlementPath {
    pub settlement_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SettlementQuery {
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<SettlementStatus>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/eos/rules",
    tag = "eos",
    operation_id = "listEosRules",
    responses(
        (status = 200, description = "Every rules version (Art. 84/85/111 as data), oldest first.", body = EosRulesList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_eos_rules(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<EosRulesList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::list_rules(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/rules",
    tag = "eos",
    operation_id = "createEosRulesVersion",
    request_body = EosRulesInput,
    responses(
        (status = 201, description = "The new rules version.", body = EosRulesVersion),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_eos_rules_version(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<EosRulesInput>,
) -> Result<(StatusCode, ApiJson<EosRulesVersion>), ApiError> {
    let caller = caller(&state, principal);
    let created =
        eos::settlements::create_rules_version(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/eos/settlements",
    tag = "eos",
    operation_id = "listEosSettlements",
    params(SettlementQuery),
    responses(
        (status = 200, description = "Settlements, newest first.", body = SettlementPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_eos_settlements(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<SettlementQuery>,
) -> Result<ApiJson<SettlementPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = SettlementFilter {
        employee_id: query.employee_id,
        status: query.status,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements",
    tag = "eos",
    operation_id = "createEosSettlement",
    request_body = SettlementInput,
    responses(
        (status = 201, description = "The calculated DRAFT settlement.", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_eos_settlement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<SettlementInput>,
) -> Result<(StatusCode, ApiJson<Settlement>), ApiError> {
    let caller = caller(&state, principal);
    let created = eos::settlements::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/eos/settlements/{settlement_id}",
    tag = "eos",
    operation_id = "getEosSettlement",
    params(SettlementPath),
    responses(
        (status = 200, description = "The settlement.", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_eos_settlement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SettlementPath>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::get(&module(&state), &caller, path.settlement_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/recalculate",
    tag = "eos",
    operation_id = "recalculateEosSettlement",
    params(SettlementPath),
    request_body = RecalculateInput,
    responses(
        (status = 200, description = "The DRAFT recalculated with today's data (and new terms when given).", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn recalculate_eos_settlement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
    ApiJson(input): ApiJson<RecalculateInput>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::recalculate(&module(&state), &caller, &meta, path.settlement_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/submit",
    tag = "eos",
    operation_id = "submitEosSettlement",
    params(SettlementPath),
    responses(
        (status = 200, description = "The settlement, recalculated and PENDING_APPROVAL (a person confirms it in the approvals inbox).", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn submit_eos_settlement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::submit(&module(&state), &caller, &meta, path.settlement_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/cancel",
    tag = "eos",
    operation_id = "cancelEosSettlement",
    params(SettlementPath),
    responses(
        (status = 200, description = "The settlement, CANCELLED (drafts only).", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn cancel_eos_settlement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::cancel(&module(&state), &caller, &meta, path.settlement_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/eos/settlements/{settlement_id}/document",
    tag = "eos",
    operation_id = "getEosSettlementDocument",
    params(SettlementPath),
    responses(
        (status = 200, description = "The data of the printable settlement (PDF rendered by the client).", body = SettlementDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_eos_settlement_document(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SettlementPath>,
) -> Result<ApiJson<SettlementDocument>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::document(&module(&state), &caller, path.settlement_id).await?,
    ))
}
