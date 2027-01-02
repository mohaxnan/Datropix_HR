//! `/v1/approvals/*`: request types, chains, requests, decisions, delegations, history (T-0113).
//! Thin HTTP layer: every rule (permission / authority first, state machine, history, audit and
//! outbox in the same transaction) lives in the `approvals` crate. Every endpoint needs an
//! authenticated caller (401 otherwise).

use std::sync::Arc;

use access::Caller;
use approvals::Approvals;
use approvals::audience::Audience;
use approvals::bulk::{BulkDecisionInput, BulkDecisionResult};
use approvals::config::AfterApproval;
use approvals::config::{
    Chain, ChainCopyInput, ChainInput, ChainPage, RequestType, RequestTypeInput, RequestTypePage,
    RequestTypeUpdate,
};
use approvals::counts::RequestStatusCounts;
use approvals::delegations::{Delegation, DelegationInput, DelegationPage};
use approvals::designer::{
    AudiencePreview, AvailableTypePage, DryRun, DryRunInput, PublishCheck, PublishInput,
    RequestForm, RequestFormInput,
};
use approvals::fact_catalog::{ConditionFactCatalogue, FactOption};
use approvals::my_approvals::{MyApprovalCounts, MyApprovalPage, MyApprovalsFilter};
use approvals::overview::{OverviewFilter, RequestOverviewPage};
use approvals::remind::RequestReminder;
use approvals::requests::{
    ApprovalRequest, CancelInput, DecisionInput, HistoryPage, MyRequestsFilter, RequestDetail,
    RequestPage, RequestState, RequestStatus, ResubmitInput, SubmitRequest,
};
use approvals::stand_in::{DecideForInput, HandOverInput};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use kernel::{CivilDate, PageRequest, SystemClock};
use people::directory::PeopleDirectory;
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::letters::PdfDocument;
use crate::routes::me::PdfQuery;
use crate::routes::reports::{XlsxWorkbook, attachment, xlsx_attachment};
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
/// and every decide guard (T-0142: no penalty approval inside the employee's statement window;
/// T-0228: no loan approval without the consent it needs).
pub(crate) fn engine(state: &AppState) -> Approvals {
    let engine = cancel_guards().into_iter().fold(
        Approvals::new(
            state.database.clone(),
            Arc::new(PeopleDirectory),
            Arc::new(SystemClock),
        ),
        Approvals::with_cancel_guard,
    );
    decide_guards(state)
        .into_iter()
        .fold(engine, Approvals::with_decide_guard)
        .with_stand_in_guard(Arc::new(payroll::stand_in::PreparersGuard))
        .with_stand_in_guard(Arc::new(eos::settlement_makers::MakersGuard))
        .with_taken_back(Arc::new(::leave::cancel::TakenBackLeaves))
        .with_taken_back(Arc::new(::attendance::short_absence::TakenBackAbsences))
        .with_taken_back(Arc::new(::attendance::overtime_request::TakenBackOvertime))
        .with_taken_back(Arc::new(payroll::trips::TakenBackTrips))
        .with_taken_back(Arc::new(payroll::tickets::TakenBackTickets))
        .with_chain_part(Arc::new(tasks::chain_tasks::PathTasks))
}

/// The modules' decide guards of the generic engine.
fn decide_guards(state: &AppState) -> Vec<Arc<dyn approvals::DecideGuard>> {
    vec![
        discipline::decide_guard(Arc::new(SystemClock)),
        loans::decide_guard(Arc::new(SystemClock)),
        Arc::new(payroll::trips::AmountGuard),
        Arc::new(payroll::tickets::AmountGuard),
        Arc::new(eos::settlement_makers::MakersGuard),
        Arc::new(eos::earlier_months::EarlierMonthsGuard),
        ::leave::approval_check::decide_guard(),
        ::leave::approval_check::settlement_guard(crate::routes::leave::module(state)),
        ::leave::change_decision::decide_guard(crate::routes::leave::module(state)),
        ::eos::resignations::decide_guard(Arc::new(SystemClock)),
    ]
}

/// The modules' cancel guards of the generic engine.
fn cancel_guards() -> Vec<Arc<dyn approvals::CancelGuard>> {
    vec![discipline::cancel_guard()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The amounts of a request are shown by the rights of the owning modules (T-0206), whose codes the
    /// approvals crate can only spell out.
    #[test]
    fn the_rights_of_pay_facts_exist() {
        let rights = approvals::kinds::codes().filter_map(|code| approvals::money::pay_facts(code));
        let mut checked = 0;
        for pay in rights {
            let code = pay.permission.code();
            assert!(
                crate::routes::PERMISSION_REGISTRY.get(code).is_some(),
                "{code}"
            );
            assert_eq!(access::catalog::meta(code).scoped, !pay.company_wide);
            checked += 1;
        }
        assert_eq!(checked, 8);
        // The rights that open a request besides its path (s876-1).
        for kind in approvals::kinds::REQUEST_KINDS {
            if let Some(right) = kind.reader_right {
                assert!(
                    crate::routes::PERMISSION_REGISTRY
                        .get(right.code())
                        .is_some(),
                    "{}",
                    kind.code
                );
            }
        }
    }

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
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ChainVersionQuery {
    /// The `version` of the chain the person saw (q569-1). Another one now: 409 `expected_version`
    /// STALE_VERSION and nothing changes. Omitted = not checked; a path reorder always sends it.
    pub expected_version: Option<i32>,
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

/// The caller's own requests.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct MyRequestsQuery {
    /// Part of the name of the request type, the number of the request (its last 8 characters, or the first 4 or more of them), or part of the name or employee code of the person it is about or of the one who sent it (at most 100 characters; longer: 400 `q` TOO_LONG).
    pub q: Option<String>,
    /// Only requests in this state.
    #[param(inline)]
    pub status: Option<RequestStatus>,
    /// OPEN: waiting for a decision or sent back to you. CLOSED: approved, rejected or cancelled. With `status`, both must hold.
    #[param(inline)]
    pub state: Option<RequestState>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

/// [`MyRequestsQuery`] and [`MyApprovalsQuery`] without pages and state.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct MySearchQuery {
    /// Part of the name of the request type, the number of the request (its last 8 characters, or the first 4 or more of them), or part of the name or employee code of the person it is about or of the one who sent it (at most 100 characters; longer: 400 `q` TOO_LONG).
    pub q: Option<String>,
}

/// The caller's approvals.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct MyApprovalsQuery {
    /// Part of the name of the request type, the number of the request (its last 8 characters, or the first 4 or more of them), or part of the name or employee code of the person it is about or of the one who sent it (at most 100 characters; longer: 400 `q` TOO_LONG).
    pub q: Option<String>,
    /// Only requests in this state.
    #[param(inline)]
    pub status: Option<RequestStatus>,
    /// true: only what waits for your decision now. false: only what does not. With `status`, both must hold.
    pub waiting: Option<bool>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

/// The list of every request in the reader's reach.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AllRequestsQuery {
    /// Part of the name or the employee code of the person the request is about (at most 100 characters).
    pub q: Option<String>,
    pub request_type_code: Option<String>,
    #[param(inline)]
    pub status: Option<RequestStatus>,
    /// Only requests whose approver is past the time limit.
    pub overdue: Option<bool>,
    /// Sent on or after this day (`YYYY-MM-DD`, Saudi time).
    #[param(value_type = Option<String>, format = Date)]
    pub from: Option<CivilDate>,
    /// Sent on or before this day (`YYYY-MM-DD`, Saudi time).
    #[param(value_type = Option<String>, format = Date)]
    pub to: Option<CivilDate>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

/// [`AllRequestsQuery`] without pages and state.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AllRequestsCountQuery {
    /// Part of the name or the employee code of the person the request is about (at most 100 characters).
    pub q: Option<String>,
    pub request_type_code: Option<String>,
    /// Only requests whose approver is past the time limit.
    pub overdue: Option<bool>,
    /// Sent on or after this day (`YYYY-MM-DD`, Saudi time).
    #[param(value_type = Option<String>, format = Date)]
    pub from: Option<CivilDate>,
    /// Sent on or before this day (`YYYY-MM-DD`, Saudi time).
    #[param(value_type = Option<String>, format = Date)]
    pub to: Option<CivilDate>,
}

/// [`AllRequestsQuery`] without pages.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AllRequestsFileQuery {
    /// Part of the name or the employee code of the person the request is about (at most 100 characters).
    pub q: Option<String>,
    pub request_type_code: Option<String>,
    #[param(inline)]
    pub status: Option<RequestStatus>,
    /// Only requests whose approver is past the time limit.
    pub overdue: Option<bool>,
    /// Sent on or after this day (`YYYY-MM-DD`, Saudi time).
    #[param(value_type = Option<String>, format = Date)]
    pub from: Option<CivilDate>,
    /// Sent on or before this day (`YYYY-MM-DD`, Saudi time).
    #[param(value_type = Option<String>, format = Date)]
    pub to: Option<CivilDate>,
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

#[utoipa::path(
    get,
    path = "/v1/approvals/request-types/{request_type_id}",
    tag = "approvals",
    operation_id = "getRequestType",
    params(RequestTypePath),
    responses(
        (status = 200, description = "One request type with its designer state.", body = RequestType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_request_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<RequestTypePath>,
) -> Result<ApiJson<RequestType>, ApiError> {
    let found = approvals::designer::get_type(
        &engine(&state),
        &caller(&state, principal),
        path.request_type_id,
    )
    .await?;
    Ok(ApiJson(found))
}

#[utoipa::path(
    delete,
    path = "/v1/approvals/request-types/{request_type_id}",
    tag = "approvals",
    operation_id = "deleteRequestType",
    params(RequestTypePath),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_request_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RequestTypePath>,
) -> Result<StatusCode, ApiError> {
    approvals::config::delete_type(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.request_type_id,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- request designer (T-0147) --------------------------------------------------------------------

/// Which form version to read.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct FormQuery {
    /// `draft` (default: the draft, else the published version), `published`, or a version number.
    pub version: Option<String>,
}

/// The picker: for yourself or on behalf of one employee.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AvailableQuery {
    /// On behalf of this employee (needs `approvals.request.submit_on_behalf` covering him); omit
    /// for yourself.
    pub subject_employee_id: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/v1/approvals/request-types/available",
    tag = "approvals",
    operation_id = "listAvailableRequestTypes",
    params(AvailableQuery),
    responses(
        (status = 200, description = "The published, enabled types the caller (or the subject) may submit now, with their published form.", body = AvailableTypePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_available_request_types(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<AvailableQuery>,
) -> Result<ApiJson<AvailableTypePage>, ApiError> {
    let page = approvals::designer::available(
        &engine(&state),
        &caller(&state, principal),
        query.subject_employee_id,
    )
    .await?;
    Ok(ApiJson(page))
}

#[utoipa::path(
    get,
    path = "/v1/approvals/request-types/{request_type_id}/form",
    tag = "approvals",
    operation_id = "getRequestForm",
    params(RequestTypePath, FormQuery),
    responses(
        (status = 200, description = "The form fields of that version. Of a built-in type: fields stored on it earlier, which are kept but not in use.", body = RequestForm),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_request_form(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<RequestTypePath>,
    ApiQuery(query): ApiQuery<FormQuery>,
) -> Result<ApiJson<RequestForm>, ApiError> {
    let form = approvals::designer::get_form(
        &engine(&state),
        &caller(&state, principal),
        path.request_type_id,
        query.version.as_deref(),
    )
    .await?;
    Ok(ApiJson(form))
}

#[utoipa::path(
    put,
    path = "/v1/approvals/request-types/{request_type_id}/form",
    tag = "approvals",
    operation_id = "updateRequestForm",
    params(RequestTypePath),
    request_body = RequestFormInput,
    responses(
        (status = 200, description = "The saved draft (errors name `fields[i].…`; removing a field a chain condition uses → 409). 400 `fields` NOT_ALLOWED for a built-in type: its module asks what it needs.", body = RequestForm),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_request_form(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<RequestTypePath>,
    ApiJson(input): ApiJson<RequestFormInput>,
) -> Result<ApiJson<RequestForm>, ApiError> {
    let form = approvals::designer::put_form(
        &engine(&state),
        &caller(&state, principal),
        path.request_type_id,
        &input,
    )
    .await?;
    Ok(ApiJson(form))
}

#[utoipa::path(
    delete,
    path = "/v1/approvals/request-types/{request_type_id}/form",
    tag = "approvals",
    operation_id = "discardRequestFormDraft",
    params(RequestTypePath),
    responses(
        (status = 204, description = "The unpublished draft is discarded; the published version stays. 400 `fields` NOT_ALLOWED for a built-in type: what is stored there is kept."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn discard_request_form_draft(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<RequestTypePath>,
) -> Result<StatusCode, ApiError> {
    approvals::designer::discard_draft(
        &engine(&state),
        &caller(&state, principal),
        path.request_type_id,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/v1/approvals/request-types/{request_type_id}/audience",
    tag = "approvals",
    operation_id = "updateRequestAudience",
    params(RequestTypePath),
    request_body = Audience,
    responses(
        (status = 200, description = "The request type with its new audience (applies at once).", body = RequestType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_request_audience(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RequestTypePath>,
    ApiJson(input): ApiJson<Audience>,
) -> Result<ApiJson<RequestType>, ApiError> {
    let updated = approvals::config::set_audience(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.request_type_id,
        &input,
    )
    .await?;
    Ok(ApiJson(updated))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/request-types/{request_type_id}/audience/preview",
    tag = "approvals",
    operation_id = "previewRequestAudience",
    params(RequestTypePath),
    request_body = Audience,
    responses(
        (status = 200, description = "How many employees the audience matches now, and up to 20 of their ids.", body = AudiencePreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_request_audience(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<RequestTypePath>,
    ApiJson(input): ApiJson<Audience>,
) -> Result<ApiJson<AudiencePreview>, ApiError> {
    let preview = approvals::designer::preview_audience(
        &engine(&state),
        &caller(&state, principal),
        path.request_type_id,
        &input,
    )
    .await?;
    Ok(ApiJson(preview))
}

#[utoipa::path(
    put,
    path = "/v1/approvals/request-types/{request_type_id}/after-approval",
    tag = "approvals",
    operation_id = "updateRequestAfterApproval",
    params(RequestTypePath),
    request_body = AfterApproval,
    responses(
        (status = 200, description = "The request type with its new notify targets.", body = RequestType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_request_after_approval(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RequestTypePath>,
    ApiJson(input): ApiJson<AfterApproval>,
) -> Result<ApiJson<RequestType>, ApiError> {
    let updated = approvals::config::set_after_approval(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.request_type_id,
        &input,
    )
    .await?;
    Ok(ApiJson(updated))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/request-types/{request_type_id}/publish/check",
    tag = "approvals",
    operation_id = "checkRequestTypePublish",
    params(RequestTypePath),
    responses(
        (status = 200, description = "Blocking errors, warnings and the changes since the published version. Writes nothing.", body = PublishCheck),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn check_request_type_publish(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<RequestTypePath>,
) -> Result<ApiJson<PublishCheck>, ApiError> {
    let check = approvals::designer::publish_check(
        &engine(&state),
        &caller(&state, principal),
        path.request_type_id,
    )
    .await?;
    Ok(ApiJson(check))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/request-types/{request_type_id}/publish",
    tag = "approvals",
    operation_id = "publishRequestType",
    params(RequestTypePath),
    request_body = PublishInput,
    responses(
        (status = 200, description = "The published type (new form version). Audited `approvals.type.publish`.", body = RequestType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn publish_request_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RequestTypePath>,
    ApiJson(input): ApiJson<PublishInput>,
) -> Result<ApiJson<RequestType>, ApiError> {
    let published = approvals::designer::publish(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.request_type_id,
        &input,
    )
    .await?;
    Ok(ApiJson(published))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/requests/dry-run",
    tag = "approvals",
    operation_id = "dryRunRequest",
    request_body = DryRunInput,
    responses(
        (status = 200, description = "Eligibility, limit and the path the request would take now. Writes nothing.", body = DryRun),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn dry_run_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiJson(input): ApiJson<DryRunInput>,
) -> Result<ApiJson<DryRun>, ApiError> {
    let result =
        approvals::designer::dry_run(&engine(&state), &caller(&state, principal), &input).await?;
    Ok(ApiJson(result))
}

// --- chains ---------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/approvals/request-types/{request_type_id}/condition-facts",
    tag = "approvals",
    operation_id = "listConditionFacts",
    params(RequestTypePath),
    responses(
        (status = 200, description = "The facts a path condition of this request type may read, each with its value type, its operators and its choices: the module's facts of a built-in type, the form fields a condition can read (draft, else published), `request.on_behalf` and the employee facts. A changed or new condition is held against this list when a path is saved. Needs approvals.type.manage.", body = ConditionFactCatalogue),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_condition_facts(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<RequestTypePath>,
) -> Result<ApiJson<ConditionFactCatalogue>, ApiError> {
    let caller = caller(&state, principal);
    let mut catalogue =
        approvals::designer::condition_facts(&engine(&state), &caller, path.request_type_id)
            .await?;
    // How serious a violation is, is a list of the company (T-0327): its own, in its own words.
    for fact in &mut catalogue.facts {
        if fact.field == "request.severity" && fact.field_type.is_none() {
            let discipline = crate::routes::discipline::module(&state);
            fact.options = discipline::severities::choices(&discipline, &caller)
                .await?
                .into_iter()
                .filter(|level| level.active)
                .map(|level| FactOption {
                    code: level.code.as_str().to_owned(),
                    label_ar: Some(level.name_ar),
                    label_en: Some(level.name_en),
                })
                .collect();
        }
    }
    Ok(ApiJson(catalogue))
}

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
    params(ChainPath, ChainVersionQuery),
    request_body = ChainInput,
    responses(
        (status = 200, description = "The updated chain (version + 1). 409 `expected_version` STALE_VERSION when the chain changed since the version named (q569-1).", body = Chain),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_chain(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ChainPath>,
    ApiQuery(query): ApiQuery<ChainVersionQuery>,
    ApiJson(input): ApiJson<ChainInput>,
) -> Result<ApiJson<Chain>, ApiError> {
    let chain = approvals::config::update_chain(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.chain_id,
        query.expected_version,
        &input,
    )
    .await?;
    Ok(ApiJson(chain))
}

#[utoipa::path(
    delete,
    path = "/v1/approvals/chains/{chain_id}",
    tag = "approvals",
    operation_id = "deleteApprovalChain",
    params(ChainPath, ChainVersionQuery),
    responses(
        (status = 204, description = "Taken off the list of its type for good. Requests that wait on it go on and keep the tasks and the actions it had. 409 `chain` LAST_FALLBACK for the last active chain without conditions; `expected_version` STALE_VERSION when the chain changed since the version named."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_chain(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ChainPath>,
    ApiQuery(query): ApiQuery<ChainVersionQuery>,
) -> Result<StatusCode, ApiError> {
    approvals::config::remove_chain(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.chain_id,
        query.expected_version,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/v1/approvals/chains/{chain_id}/copy",
    tag = "approvals",
    operation_id = "copyApprovalChain",
    params(ChainPath),
    request_body = ChainCopyInput,
    responses(
        (status = 201, description = "The new chain: the same conditions, steps, priority and tasks, switched off. Checked like a new chain: 400 names a stored step that is refused today.", body = Chain),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn copy_chain(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ChainPath>,
    ApiJson(input): ApiJson<ChainCopyInput>,
) -> Result<(StatusCode, ApiJson<Chain>), ApiError> {
    let chain = approvals::config::copy_chain(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.chain_id,
        &input,
    )
    .await?;
    Ok((StatusCode::CREATED, ApiJson(chain)))
}

// --- requests -------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/approvals/requests",
    tag = "approvals",
    operation_id = "listMyRequests",
    params(MyRequestsQuery),
    responses(
        (status = 200, description = "Your own requests that fit the filter, newest first. The filter works over all of them, so a page is empty only when none fits.", body = RequestPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_my_requests(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<MyRequestsQuery>,
) -> Result<ApiJson<RequestPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = MyRequestsFilter {
        q: query.q,
        status: query.status,
        state: query.state,
    };
    let requests = approvals::requests::list_mine_of(
        &engine(&state),
        &caller(&state, principal),
        &filter,
        &page,
    )
    .await?;
    Ok(ApiJson(requests))
}

#[utoipa::path(
    get,
    path = "/v1/approvals/requests/counts",
    tag = "approvals",
    operation_id = "countMyRequests",
    params(MySearchQuery),
    responses(
        (status = 200, description = "How many of your own requests that fit `q` are in each state (`listMyRequests`).", body = RequestStatusCounts),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn count_my_requests(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<MySearchQuery>,
) -> Result<ApiJson<RequestStatusCounts>, ApiError> {
    let counts = approvals::requests::count_mine(
        &engine(&state),
        &caller(&state, principal),
        query.q.as_deref(),
    )
    .await?;
    Ok(ApiJson(counts))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/requests/decisions",
    tag = "approvals",
    operation_id = "decideRequests",
    request_body = BulkDecisionInput,
    responses(
        (status = 200, description = "What happened to each request, in the order asked. Each one is decided by itself with every check of `decideRequest`, so one that is refused holds up no other, and those decided stay decided. Requests that carry money are left for their own page (CARRIES_MONEY). 400 `requests` REQUIRED, TOO_MANY (more than 50), DUPLICATE; `comment` TOO_LONG: nothing was decided.", body = BulkDecisionResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn decide_requests(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<BulkDecisionInput>,
) -> Result<ApiJson<BulkDecisionResult>, ApiError> {
    let result =
        approvals::bulk::decide(&engine(&state), &caller(&state, principal), &meta, &input).await?;
    Ok(ApiJson(result))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/requests",
    tag = "approvals",
    operation_id = "submitRequest",
    request_body = SubmitRequest,
    responses(
        (status = 201, description = "The submitted request, waiting at step 1. Company-defined types only: 400 `request_type_code` STARTS_IN_MODULE for a built-in type (one with a `module`), which starts from its own module.", body = ApprovalRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn submit_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<SubmitRequest>,
) -> Result<(StatusCode, ApiJson<ApprovalRequest>), ApiError> {
    let request =
        approvals::requests::submit(&engine(&state), &caller(&state, principal), &meta, input)
            .await?;
    Ok((StatusCode::CREATED, ApiJson(request)))
}

#[utoipa::path(
    get,
    path = "/v1/approvals/all-requests",
    tag = "approvals",
    operation_id = "listAllRequests",
    params(AllRequestsQuery),
    responses(
        (status = 200, description = "Every request about a person in your reach, newest first, with whom it waits for and since when. Needs `approvals.request.read`; `total` counts only what you may see. 400 `q` TOO_LONG, `from` AFTER_TO.", body = RequestOverviewPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_all_requests(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<AllRequestsQuery>,
) -> Result<ApiJson<RequestOverviewPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = OverviewFilter {
        q: query.q,
        request_type_code: query.request_type_code,
        status: query.status,
        overdue: query.overdue.unwrap_or(false),
        from: query.from,
        to: query.to,
    };
    let requests =
        approvals::overview::list(&engine(&state), &caller(&state, principal), &filter, &page)
            .await?;
    Ok(ApiJson(requests))
}

#[utoipa::path(
    get,
    path = "/v1/approvals/all-requests/counts",
    tag = "approvals",
    operation_id = "countAllRequests",
    params(AllRequestsCountQuery),
    responses(
        (status = 200, description = "How many requests of `listAllRequests` are in each state under the same filter. Needs `approvals.request.read`; only those you may see are counted. 400 `q` TOO_LONG, `from` AFTER_TO.", body = RequestStatusCounts),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn count_all_requests(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<AllRequestsCountQuery>,
) -> Result<ApiJson<RequestStatusCounts>, ApiError> {
    let filter = OverviewFilter {
        q: query.q,
        request_type_code: query.request_type_code,
        status: None,
        overdue: query.overdue.unwrap_or(false),
        from: query.from,
        to: query.to,
    };
    let counts =
        approvals::overview::counts(&engine(&state), &caller(&state, principal), &filter).await?;
    Ok(ApiJson(counts))
}

#[utoipa::path(
    get,
    path = "/v1/approvals/all-requests/xlsx",
    tag = "approvals",
    operation_id = "exportAllRequests",
    params(AllRequestsFileQuery),
    responses(
        (status = 200, description = "The same requests as an Excel workbook (attachment, not cached): no amounts, answers or comments. 400 `from` TOO_MANY_ROWS above 5000 requests. Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_all_requests(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<AllRequestsFileQuery>,
) -> Result<Response, ApiError> {
    let filter = OverviewFilter {
        q: query.q,
        request_type_code: query.request_type_code,
        status: query.status,
        overdue: query.overdue.unwrap_or(false),
        from: query.from,
        to: query.to,
    };
    let file =
        reports::all_requests::export(&engine(&state), &caller(&state, principal), &meta, &filter)
            .await?;
    xlsx_attachment(&file.file_name, file.bytes)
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
    path = "/v1/approvals/requests/{request_id}/remind",
    tag = "approvals",
    operation_id = "remindRequestApprover",
    params(RequestPath),
    responses(
        (status = 200, description = "Whoever the request waits for was told again (APPROVAL_REMINDER). For a request you sent yourself no permission is needed; any other needs `approvals.request.read`; 404 for an unknown request and for one out of your reach. At most once a day (Saudi time) for a request, whoever presses, the automatic reminder included: 409 `reminder` ALREADY_SENT_TODAY. 409 `status` NOT_WAITING; `assignee` NOBODY_TO_REMIND (nobody, or only you). Audited.", body = RequestReminder),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn remind_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RequestPath>,
) -> Result<ApiJson<RequestReminder>, ApiError> {
    let sent = approvals::remind::remind(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.request_id,
    )
    .await?;
    Ok(ApiJson(sent))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/requests/{request_id}/hand-over",
    tag = "approvals",
    operation_id = "handOverRequestStep",
    params(RequestPath),
    request_body = HandOverInput,
    responses(
        (status = 200, description = "The step now waits for the person you named, with a new time limit; he is told. Needs `approvals.request.act_for`; 404 for an unknown request and for one out of your reach; 403 `member` OWN_REQUEST for a request you sent or that is about you. 400 `reason` LENGTH (10 to 500 characters; everybody who may open the request reads it); `to_membership_id` YOURSELF, SAME_PERSON, NOT_FOUND, CANNOT_DECIDE (he holds no role). 409 `member` OWN_REQUEST (he sent it or it is about him). 409 `member` DECIDES_TWICE (approved another step of this round or gave it away), LATER_STEP (a later step waits for that person alone), PREPARED_THE_RUN (prepared or calculated the payroll run), PREPARED_THE_SETTLEMENT (set an amount of the settlement or changed its additions and deductions; the account owner may); `assignee` SEVERAL_APPROVERS (the step waits for a role and more than one person in it can approve it; not when a rule of the request lets none of them approve it), WAITS_FOR_YOU; without a field: no longer waiting, or changed since you opened it. The absent approver is told (APPROVAL_STEP_TAKEN). Giving a step away counts like deciding it: the same three codes under the field `caller` are about you. Audited with both people and the reason.", body = ApprovalRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn hand_over_request_step(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RequestPath>,
    ApiJson(input): ApiJson<HandOverInput>,
) -> Result<ApiJson<ApprovalRequest>, ApiError> {
    let request = approvals::stand_in::hand_over(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.request_id,
        &input,
    )
    .await?;
    Ok(ApiJson(request))
}

/// The decision on the waiting step.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[schema(as = DecisionInput)]
#[serde(deny_unknown_fields)]
pub struct DecisionBody {
    pub decision: approvals::requests::Decision,
    /// The request's `activation` the decider saw; a different current value → 409.
    pub activation: i32,
    /// Up to 2000 characters.
    pub comment: Option<String>,
    /// The `amount` the decider saw on a business trip or a flight ticket request; omitted or null: he saw none. Read only when this approval
    /// approves such a request: 409 `seen_amount` AMOUNT_CHANGED when it is another one by now.
    #[serde(default)]
    pub seen_amount: Option<kernel::Money>,
}

/// Decide the waiting step in the approver's place.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[schema(as = DecideForInput)]
#[serde(deny_unknown_fields)]
pub struct DecideForBody {
    pub decision: approvals::requests::Decision,
    /// The request's `activation` you saw; a different current value → 409.
    pub activation: i32,
    /// 10 to 500 characters. Everybody who may open the request reads it.
    pub reason: String,
    /// As in DecisionInput.
    #[serde(default)]
    pub seen_amount: Option<kernel::Money>,
}

/// The engine for one decision: it knows the amount the decider saw.
fn deciding(state: &AppState, seen: Option<kernel::Money>) -> Approvals {
    engine(state).with_last_approval(Arc::new(payroll::agreed::SeenAmount(seen)))
}

#[utoipa::path(
    post,
    path = "/v1/approvals/requests/{request_id}/decide-for",
    tag = "approvals",
    operation_id = "decideRequestFor",
    params(RequestPath),
    request_body = DecideForBody,
    responses(
        (status = 200, description = "The request after your decision in the approver's place; both names stand in its history. Needs `approvals.request.act_for`; 404 for an unknown request and for one out of your reach; 403 `member` OWN_REQUEST for a request you sent or that is about you. 400 `reason` LENGTH (10 to 500 characters; everybody who may open the request reads it). 409 `member` DECIDES_TWICE (you approved another step of this round or gave it away), LATER_STEP (a later step waits for that person alone), PREPARED_THE_RUN (prepared or calculated the payroll run), PREPARED_THE_SETTLEMENT (set an amount of the settlement or changed its additions and deductions; the account owner may); `assignee` SEVERAL_APPROVERS (the step waits for a role and more than one person in it can approve it; not when a rule of the request lets none of them approve it), WAITS_FOR_YOU; without a field: no longer waiting, or changed since you opened it. The absent approver is told (APPROVAL_STEP_TAKEN). Audited with both people and the reason.", body = ApprovalRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn decide_request_for(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RequestPath>,
    ApiJson(body): ApiJson<DecideForBody>,
) -> Result<ApiJson<ApprovalRequest>, ApiError> {
    let input = DecideForInput {
        decision: body.decision,
        activation: body.activation,
        reason: body.reason,
    };
    let request = approvals::stand_in::decide_for(
        &deciding(&state, body.seen_amount),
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
    path = "/v1/approvals/requests/{request_id}/pdf",
    tag = "approvals",
    operation_id = "downloadRequestPdf",
    params(RequestPath, PdfQuery),
    responses(
        (status = 200, description = "One request with its details and decisions as an A4 PDF (Arabic or English; attachment, not cached), for whoever may open it and with what he sees there. 400 `request_id` TOO_LONG when the file would be too large. Audited.", content_type = "application/pdf", body = PdfDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_request_pdf(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RequestPath>,
    ApiQuery(query): ApiQuery<PdfQuery>,
) -> Result<Response, ApiError> {
    let file = reports::request_print::pdf(
        &engine(&state),
        &caller(&state, principal),
        &meta,
        path.request_id,
        query.language.unwrap_or_default(),
    )
    .await?;
    attachment(file, "application/pdf")
}

#[utoipa::path(
    post,
    path = "/v1/approvals/requests/{request_id}/decision",
    tag = "approvals",
    operation_id = "decideRequest",
    params(RequestPath),
    request_body = DecisionBody,
    responses(
        (status = 200, description = "The request after the decision. After a step of the request was given away or decided in somebody's place: 409 `member` DECIDES_TWICE (you approved another step of this round or gave it away) or PREPARED_THE_RUN (you prepared or calculated the payroll run). On an end-of-service settlement, always: PREPARED_THE_SETTLEMENT (you set an amount of it or changed its additions and deductions; the account owner may). The last approval of a leave request whose days the balance no longer covers (a holiday edit counted it again): 409 `request_id` INSUFFICIENT_BALANCE. The approval that approves a business trip or a flight ticket request: 409 `seen_amount` AMOUNT_CHANGED (the amount is not the `seen_amount` you sent), 409 `member` CHANGED_THE_AMOUNT (you changed the amount of the trip; the account owner may).", body = ApprovalRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn decide_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<RequestPath>,
    ApiJson(body): ApiJson<DecisionBody>,
) -> Result<ApiJson<ApprovalRequest>, ApiError> {
    let input = DecisionInput {
        decision: body.decision,
        activation: body.activation,
        comment: body.comment,
    };
    let request = approvals::requests::decide(
        &deciding(&state, body.seen_amount),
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
        (status = 200, description = "The request in its new round, waiting at step 1. 409 `request_type_code` SENT_FROM_RECORD for a `payroll_run`: correct the run and send it for approval again (a new request).", body = ApprovalRequest),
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
    path = "/v1/approvals/my-approvals",
    tag = "approvals",
    operation_id = "listMyApprovals",
    params(MyApprovalsQuery),
    responses(
        (status = 200, description = "Requests that wait for your decision (`listApprovalInbox`) and those on which a step was decided by you or in your name, newest first.", body = MyApprovalPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_my_approvals(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<MyApprovalsQuery>,
) -> Result<ApiJson<MyApprovalPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = MyApprovalsFilter {
        q: query.q,
        status: query.status,
        waiting: query.waiting,
    };
    let found =
        approvals::my_approvals::list(&engine(&state), &caller(&state, principal), &filter, &page)
            .await?;
    Ok(ApiJson(found))
}

#[utoipa::path(
    get,
    path = "/v1/approvals/my-approvals/counts",
    tag = "approvals",
    operation_id = "countMyApprovals",
    params(MySearchQuery),
    responses(
        (status = 200, description = "How many requests of `listMyApprovals` that fit `q` wait for you, and how many are in each state.", body = MyApprovalCounts),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn count_my_approvals(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<MySearchQuery>,
) -> Result<ApiJson<MyApprovalCounts>, ApiError> {
    let counts = approvals::my_approvals::counts(
        &engine(&state),
        &caller(&state, principal),
        query.q.as_deref(),
    )
    .await?;
    Ok(ApiJson(counts))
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
