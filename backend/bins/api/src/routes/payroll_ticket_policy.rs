//! The annual ticket policy of the company (T-0282, migration 0133): `/v1/payroll/ticket-policy`. Thin HTTP layer over
//! `payroll::ticket_policy`.

use axum::extract::State;
use payroll::ticket_policy::{self, TicketCostInput, TicketPolicy, TicketPolicyInput};
use serde::Deserialize;
use utoipa::IntoParams;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath};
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
pub struct TicketCostPath {
    /// ISO 3166-1 alpha-3 code.
    pub nationality: String,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/ticket-policy",
    tag = "payroll",
    operation_id = "getTicketPolicy",
    responses(
        (status = 200, description = "The annual ticket policy of the company (T-0282): when a ticket is paid, family members, and the cost per nationality with the number of its active employees. An approved ticket request takes its amount from it (T-0297). Needs payroll.run.read.", body = TicketPolicy),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_ticket_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<TicketPolicy>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(ticket_policy::get(&module(&state), &caller).await?))
}

#[utoipa::path(
    put,
    path = "/v1/payroll/ticket-policy",
    tag = "payroll",
    operation_id = "setTicketPolicy",
    request_body = TicketPolicyInput,
    responses(
        (status = 200, description = "The policy after the change; the costs stay as they are. Without family 0 members are stored. 400 `max_family_members` OUT_OF_RANGE (1-10 with family); 409 `expected_version` STALE_VERSION. Needs payroll.component.manage. Audited with the old and the new values.", body = TicketPolicy),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_ticket_policy(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<TicketPolicyInput>,
) -> Result<ApiJson<TicketPolicy>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        ticket_policy::set(&module(&state), &caller, &meta, &input).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/payroll/ticket-policy/costs/{nationality}",
    tag = "payroll",
    operation_id = "setTicketCost",
    params(TicketCostPath),
    request_body = TicketCostInput,
    responses(
        (status = 200, description = "The policy after the change of one cost. With `amount` null the cost is emptied: none is written any more. 404 for a code that is no country; 400 `amount` OUT_OF_RANGE; 409 `expected_version` STALE_VERSION. Needs payroll.component.manage. Audited with the old and the new cost.", body = TicketPolicy),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_ticket_cost(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<TicketCostPath>,
    ApiJson(input): ApiJson<TicketCostInput>,
) -> Result<ApiJson<TicketPolicy>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        ticket_policy::set_cost(&module, &caller, &meta, &path.nationality, &input).await?,
    ))
}
