//! The company's own types of loan (T-0279 S4, migration 0130): `/v1/loan-types`. Thin HTTP layer over `loans::types`.

use axum::extract::State;
use axum::http::StatusCode;
use loans::types::{
    self, LoanType, LoanTypeEntityInput, LoanTypeInput, LoanTypeList, LoanTypePatch, LoanTypeScope,
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::loans::module;

pub(crate) fn caller(state: &AppState, principal: access::Principal) -> access::Caller<'_> {
    access::Caller {
        principal,
        access: state.access.as_ref(),
    }
}

/// Whose types are asked for; at most one of the two.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct LoanTypeListQuery {
    /// For a request: as the legal entity of this employee has them.
    pub employee_id: Option<Uuid>,
    /// For the settings: as this legal entity has them. Left out: the company.
    pub legal_entity_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct LoanTypePath {
    pub loan_type_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct DeleteLoanTypeQuery {
    /// The `version` that was read.
    pub expected_version: i32,
}

#[utoipa::path(
    get,
    path = "/v1/loan-types",
    tag = "loans",
    operation_id = "listLoanTypes",
    params(LoanTypeListQuery),
    responses(
        (status = 200, description = "The types of loan of the company, the ones that are off too.", body = LoanTypeList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_loan_types(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<LoanTypeListQuery>,
) -> Result<ApiJson<LoanTypeList>, ApiError> {
    let caller = caller(&state, principal);
    let scope = LoanTypeScope {
        legal_entity_id: query.legal_entity_id,
        employee_id: query.employee_id,
    };
    Ok(ApiJson(types::list(&module(&state), &caller, scope).await?))
}

#[utoipa::path(
    post,
    path = "/v1/loan-types",
    tag = "loans",
    operation_id = "createLoanType",
    request_body = LoanTypeInput,
    responses(
        (status = 201, description = "The new type, in use.", body = LoanType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_loan_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<LoanTypeInput>,
) -> Result<(StatusCode, ApiJson<LoanType>), ApiError> {
    let caller = caller(&state, principal);
    let created = types::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    patch,
    path = "/v1/loan-types/{loan_type_id}",
    tag = "loans",
    operation_id = "updateLoanType",
    params(LoanTypePath),
    request_body = LoanTypePatch,
    responses(
        (status = 200, description = "The type after the change.", body = LoanType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_loan_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanTypePath>,
    ApiJson(input): ApiJson<LoanTypePatch>,
) -> Result<ApiJson<LoanType>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        types::update(&module, &caller, &meta, path.loan_type_id, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/loan-types/{loan_type_id}",
    tag = "loans",
    operation_id = "deleteLoanType",
    params(LoanTypePath, DeleteLoanTypeQuery),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_loan_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanTypePath>,
    ApiQuery(query): ApiQuery<DeleteLoanTypeQuery>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    types::delete(
        &module,
        &caller,
        &meta,
        path.loan_type_id,
        query.expected_version,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct LoanTypeEntityPath {
    pub loan_type_id: Uuid,
    pub legal_entity_id: Uuid,
}

#[utoipa::path(
    put,
    path = "/v1/loan-types/{loan_type_id}/legal-entities/{legal_entity_id}",
    tag = "loans",
    operation_id = "setLegalEntityLoanType",
    params(LoanTypeEntityPath),
    request_body = LoanTypeEntityInput,
    responses(
        (status = 200, description = "The type as the legal entity has it after the change.", body = LoanType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_legal_entity_loan_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanTypeEntityPath>,
    ApiJson(input): ApiJson<LoanTypeEntityInput>,
) -> Result<ApiJson<LoanType>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    let (id, entity) = (path.loan_type_id, path.legal_entity_id);
    Ok(ApiJson(
        types::set_of_entity(&module, &caller, &meta, id, entity, &input).await?,
    ))
}
