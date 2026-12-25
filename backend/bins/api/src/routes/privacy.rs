//! `/v1/privacy/legal-holds` (card T-0242 slice 4): legal holds on an employee's kept personal data (PDPL L 18(2)(b)).
//! Thin HTTP layer over `privacy::holds`; every operation needs `privacy.hold.manage` for the whole company. A hold
//! from a discipline record is the same call with `source` DISCIPLINE_VIOLATION / DISCIPLINE_OBJECTION and the case id.

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::StatusCode;
use kernel::SystemClock;
use privacy::holds::{self, LegalHold, LegalHoldInput, LegalHoldLiftInput, LegalHoldList, Privacy};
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

fn module(state: &AppState) -> Privacy {
    Privacy::new(state.database.clone(), Arc::new(SystemClock))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct LegalHoldPath {
    pub hold_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct LegalHoldQuery {
    /// One employee's holds; omit for the whole company.
    pub employee_id: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/v1/privacy/legal-holds",
    tag = "privacy",
    operation_id = "listLegalHolds",
    params(LegalHoldQuery),
    responses(
        (status = 200, description = "The legal holds of the company or of one employee, lifted ones too, newest first (at most 500). Needs privacy.hold.manage (whole company).", body = LegalHoldList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_legal_holds(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<LegalHoldQuery>,
) -> Result<ApiJson<LegalHoldList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        holds::list(&module(&state), &caller, query.employee_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/privacy/legal-holds",
    tag = "privacy",
    operation_id = "placeLegalHold",
    request_body = LegalHoldInput,
    responses(
        (status = 201, description = "The placed hold. While it is active the retention job deletes none of the employee's kept punch positions. Needs privacy.hold.manage (whole company). 400 `reason` INVALID_LENGTH, `source_id` REQUIRED / NOT_ALLOWED / UNKNOWN_ID (not a case of this employee), `employee_id` UNKNOWN_ID, `until` IN_PAST. Audited (ids only, never the reason).", body = LegalHold),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn place_legal_hold(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<LegalHoldInput>,
) -> Result<(StatusCode, ApiJson<LegalHold>), ApiError> {
    let caller = caller(&state, principal);
    let hold = holds::place(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(hold)))
}

#[utoipa::path(
    get,
    path = "/v1/privacy/legal-holds/{hold_id}",
    tag = "privacy",
    operation_id = "getLegalHold",
    params(LegalHoldPath),
    responses(
        (status = 200, description = "One legal hold. Needs privacy.hold.manage (whole company). 404 unknown.", body = LegalHold),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_legal_hold(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LegalHoldPath>,
) -> Result<ApiJson<LegalHold>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        holds::get(&module(&state), &caller, path.hold_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/privacy/legal-holds/{hold_id}/lift",
    tag = "privacy",
    operation_id = "liftLegalHold",
    params(LegalHoldPath),
    request_body = LegalHoldLiftInput,
    responses(
        (status = 200, description = "The lifted hold (it stays in the list; never deleted). The next retention run may delete what it kept. Needs privacy.hold.manage (whole company). 404 unknown; 409 `id` ALREADY_LIFTED; 400 `reason` INVALID_LENGTH. Audited (ids only, never the reason).", body = LegalHold),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn lift_legal_hold(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LegalHoldPath>,
    ApiJson(input): ApiJson<LegalHoldLiftInput>,
) -> Result<ApiJson<LegalHold>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        holds::lift(&module(&state), &caller, &meta, path.hold_id, &input).await?,
    ))
}
