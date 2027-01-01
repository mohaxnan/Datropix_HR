//! The loan policy per legal entity (T-0280 S4c, migration 0137): `/v1/loan-policy`. Thin HTTP layer over `loans::entity_policy`.

use axum::extract::State;
use loans::entity_policy::{self, LoanEntityPolicyInput, LoanPolicyEntityList, LoanScopePolicy};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::loan_types::caller;
use crate::routes::loans::module;

/// Which settings are asked for.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct LoanScopeQuery {
    /// The legal entity. Left out: the company.
    pub legal_entity_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct LoanPolicyPath {
    pub legal_entity_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/loan-policy",
    tag = "loans",
    operation_id = "getLoanPolicy",
    params(LoanScopeQuery),
    responses(
        (status = 200, description = "The policy of the legal entity, or of the company.", body = LoanScopePolicy),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_loan_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<LoanScopeQuery>,
) -> Result<ApiJson<LoanScopePolicy>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        entity_policy::get(&module(&state), &caller, query.legal_entity_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/loan-policy/legal-entities",
    tag = "loans",
    operation_id = "listLoanPolicyEntities",
    responses(
        (status = 200, description = "The legal entities whose loan settings the caller may read.", body = LoanPolicyEntityList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_loan_policy_entities(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<LoanPolicyEntityList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        entity_policy::entities(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/loan-policy/legal-entities/{legal_entity_id}",
    tag = "loans",
    operation_id = "setLegalEntityLoanPolicy",
    params(LoanPolicyPath),
    request_body = LoanEntityPolicyInput,
    responses(
        (status = 200, description = "The policy of the legal entity after the change.", body = LoanScopePolicy),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_legal_entity_loan_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPolicyPath>,
    ApiJson(input): ApiJson<LoanEntityPolicyInput>,
) -> Result<ApiJson<LoanScopePolicy>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        entity_policy::set(&module, &caller, &meta, path.legal_entity_id, &input).await?,
    ))
}
