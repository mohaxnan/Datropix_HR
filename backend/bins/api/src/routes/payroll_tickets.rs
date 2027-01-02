//! Flight ticket requests (T-0297, migration 0175): `/v1/payroll/tickets`. Thin HTTP layer over `payroll::tickets`.

use axum::extract::State;
use axum::http::StatusCode;
use kernel::PageRequest;
use payroll::tickets::{self, Ticket, TicketFilter, TicketForm, TicketInput, TicketPage};
use payroll::trips::{TripStatus, TripWithdrawInput};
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
pub struct PayrollTicketPath {
    pub ticket_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ListPayrollTicketsQuery {
    /// One employee (scope-checked). Omit: the whole company with a company-wide `payroll.ticket.read`, otherwise your own.
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<TripStatus>,
    /// Part of the employee's name or number, at most 100 characters.
    #[param(max_length = 100)]
    pub q: Option<String>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayrollTicketFormQuery {
    /// Omit for yourself.
    pub employee_id: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/tickets",
    tag = "payroll",
    operation_id = "listPayrollTickets",
    params(ListPayrollTicketsQuery),
    responses(
        (status = 200, description = "A page of ticket requests, latest first. Needs payroll.ticket.read: on the employee when filtered, company-wide for the whole company, otherwise the caller's own.", body = TicketPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_payroll_tickets(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ListPayrollTicketsQuery>,
) -> Result<ApiJson<TicketPage>, ApiError> {
    let caller = caller(&state, principal);
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = TicketFilter {
        employee_id: query.employee_id,
        status: query.status,
        q: query.q,
    };
    Ok(ApiJson(
        tickets::list(&module(&state), &caller, &filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/tickets",
    tag = "payroll",
    operation_id = "submitPayrollTicket",
    request_body = TicketInput,
    responses(
        (status = 201, description = "The request, PENDING in its approval chain. For yourself: payroll.ticket.request; for another employee: payroll.ticket.request_on_behalf covering him. Audited.", body = Ticket),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn submit_payroll_ticket(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<TicketInput>,
) -> Result<(StatusCode, ApiJson<Ticket>), ApiError> {
    let caller = caller(&state, principal);
    let ticket = tickets::submit(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(ticket)))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/tickets/form",
    tag = "payroll",
    operation_id = "getPayrollTicketForm",
    params(PayrollTicketFormQuery),
    responses(
        (status = 200, description = "How many of his family he can ask for, what one ticket costs, and what stands in the way. The rights of submitPayrollTicket.", body = TicketForm),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_ticket_form(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PayrollTicketFormQuery>,
) -> Result<ApiJson<TicketForm>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tickets::form(&module(&state), &caller, query.employee_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/tickets/{ticket_id}",
    tag = "payroll",
    operation_id = "getPayrollTicket",
    params(PayrollTicketPath),
    responses(
        (status = 200, description = "The request. Needs payroll.ticket.read covering the employee, or the caller is a step of its approval chain.", body = Ticket),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_ticket(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollTicketPath>,
) -> Result<ApiJson<Ticket>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tickets::get(&module(&state), &caller, path.ticket_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/tickets/{ticket_id}/withdrawal",
    tag = "payroll",
    operation_id = "withdrawPayrollTicket",
    params(PayrollTicketPath),
    request_body = TripWithdrawInput,
    responses(
        (status = 200, description = "The request, WITHDRAWN. Your own: payroll.ticket.request. Anybody else's: payroll.ticket.manage covering him. Audited.", body = Ticket),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn withdraw_payroll_ticket(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollTicketPath>,
    ApiJson(input): ApiJson<TripWithdrawInput>,
) -> Result<ApiJson<Ticket>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        tickets::withdraw(&module(&state), &caller, &meta, path.ticket_id, &input).await?,
    ))
}
