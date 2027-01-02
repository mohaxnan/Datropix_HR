//! `/v1/discipline/*`: the violation table and recorded violations (T-0124). Thin HTTP layer: every
//! rule (permission first, scope on the employee, the approvals request in the same transaction,
//! audit) lives in the `discipline` crate. The decision goes through
//! `/v1/approvals/requests/{approval_request_id}`; approved money penalties are deducted by payroll
//! runs. Every endpoint needs an authenticated caller.

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::StatusCode;
use discipline::Discipline;
use discipline::case::ViolationTimeline;
use discipline::categories::{
    ViolationCategory, ViolationCategoryInput, ViolationCategoryList, ViolationCategoryUpdate,
};
use discipline::exemptions::{ViolationExemption, ViolationExemptionInput};
use discipline::log::{
    ViolationLogDetail, ViolationLogFilter, ViolationLogOrder, ViolationLogPage, ViolationLogSort,
    ViolationLogState,
};
use discipline::objections::{
    Objection, ObjectionDecisionInput, ObjectionFilter, ObjectionPage, ObjectionStatus,
};
use discipline::reports::{
    ViolationReport, ViolationReportFilter, ViolationReportInput, ViolationReportPage,
    ViolationReportStatus, ViolationReportUpdate,
};
use discipline::severities::{
    ViolationSeverity, ViolationSeverityLevel, ViolationSeverityLevelInput,
    ViolationSeverityLevelList, ViolationSeverityLevelUpdate,
};
use discipline::types::{
    ViolationType, ViolationTypeActiveInput, ViolationTypeInput, ViolationTypeList,
    ViolationTypeResetInput, ViolationTypeUpdate,
};
use discipline::violations::{
    PenaltyPreviewInput, PenaltyProposal, Violation, ViolationFilter, ViolationInput,
    ViolationPage, ViolationStatus,
};
use kernel::{CivilDate, PageRequest, SystemClock};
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

pub(crate) fn module(state: &AppState) -> Discipline {
    Discipline::new(state.database.clone(), Arc::new(SystemClock))
        .with_penalty_wage(Arc::new(payroll::full_month::PenaltyWages))
        .with_penalty_runs(Arc::new(payroll::penalty_runs::HoldingRuns))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ViolationTypePath {
    pub violation_code: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ViolationCategoryPath {
    pub category_code: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ViolationSeverityPath {
    pub severity_code: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ViolationPath {
    pub violation_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ViolationQuery {
    /// One employee's violations (needs read on him); omit for the whole company (scope ALL).
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<ViolationStatus>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ViolationTypeQuery {
    /// Only the active rules that apply to this employee, for recording or reporting one.
    pub employee_id: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/v1/discipline/categories",
    tag = "discipline",
    operation_id = "listViolationCategories",
    responses(
        (status = 200, description = "The categories of the violation table, the oldest first.", body = ViolationCategoryList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_violation_categories(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<ViolationCategoryList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::categories::list(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/discipline/categories",
    tag = "discipline",
    operation_id = "createViolationCategory",
    request_body = ViolationCategoryInput,
    responses(
        (status = 201, description = "The new category.", body = ViolationCategory),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_violation_category(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<ViolationCategoryInput>,
) -> Result<(StatusCode, ApiJson<ViolationCategory>), ApiError> {
    let caller = caller(&state, principal);
    let created = discipline::categories::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    put,
    path = "/v1/discipline/categories/{category_code}",
    tag = "discipline",
    operation_id = "updateViolationCategory",
    params(ViolationCategoryPath),
    request_body = ViolationCategoryUpdate,
    responses(
        (status = 200, description = "The category with its new names.", body = ViolationCategory),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_violation_category(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ViolationCategoryPath>,
    ApiJson(input): ApiJson<ViolationCategoryUpdate>,
) -> Result<ApiJson<ViolationCategory>, ApiError> {
    let (caller, module) = (caller(&state, principal), module(&state));
    let code = &path.category_code;
    Ok(ApiJson(
        discipline::categories::update(&module, &caller, &meta, code, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/discipline/categories/{category_code}",
    tag = "discipline",
    operation_id = "deleteViolationCategory",
    params(ViolationCategoryPath),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_violation_category(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ViolationCategoryPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    discipline::categories::delete(&module(&state), &caller, &meta, &path.category_code).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/discipline/severities",
    tag = "discipline",
    operation_id = "listViolationSeverities",
    responses(
        (status = 200, description = "The severities of the company, the least serious first, switched off ones too.", body = ViolationSeverityLevelList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_violation_severities(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<ViolationSeverityLevelList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::severities::list(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/discipline/severities",
    tag = "discipline",
    operation_id = "createViolationSeverity",
    request_body = ViolationSeverityLevelInput,
    responses(
        (status = 201, description = "The new severity.", body = ViolationSeverityLevel),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_violation_severity(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<ViolationSeverityLevelInput>,
) -> Result<(StatusCode, ApiJson<ViolationSeverityLevel>), ApiError> {
    let caller = caller(&state, principal);
    let created = discipline::severities::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    put,
    path = "/v1/discipline/severities/{severity_code}",
    tag = "discipline",
    operation_id = "updateViolationSeverity",
    params(ViolationSeverityPath),
    request_body = ViolationSeverityLevelUpdate,
    responses(
        (status = 200, description = "The severity as it is now.", body = ViolationSeverityLevel),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_violation_severity(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ViolationSeverityPath>,
    ApiJson(input): ApiJson<ViolationSeverityLevelUpdate>,
) -> Result<ApiJson<ViolationSeverityLevel>, ApiError> {
    let (caller, module) = (caller(&state, principal), module(&state));
    let code = &path.severity_code;
    Ok(ApiJson(
        discipline::severities::update(&module, &caller, &meta, code, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/discipline/violation-types",
    tag = "discipline",
    operation_id = "listViolationTypes",
    params(ViolationTypeQuery),
    responses(
        (status = 200, description = "The violation table (penalty per occurrence), seeded from the model work regulation on first use.", body = ViolationTypeList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_violation_types(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ViolationTypeQuery>,
) -> Result<ApiJson<ViolationTypeList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::types::list(&module(&state), &caller, query.employee_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/discipline/violation-types",
    tag = "discipline",
    operation_id = "createViolationType",
    request_body = ViolationTypeInput,
    responses(
        (status = 201, description = "The new violation type.", body = ViolationType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_violation_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<ViolationTypeInput>,
) -> Result<(StatusCode, ApiJson<ViolationType>), ApiError> {
    let caller = caller(&state, principal);
    let created = discipline::types::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    delete,
    path = "/v1/discipline/violation-types/{violation_code}",
    tag = "discipline",
    operation_id = "deleteViolationType",
    params(ViolationTypePath),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_violation_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ViolationTypePath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    discipline::types::delete(&module(&state), &caller, &meta, &path.violation_code).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/v1/discipline/violation-types/{violation_code}/active",
    tag = "discipline",
    operation_id = "switchViolationType",
    params(ViolationTypePath),
    request_body = ViolationTypeActiveInput,
    responses(
        (status = 200, description = "The rule, switched on or off; the rest of it as it is stored.", body = ViolationType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn switch_violation_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ViolationTypePath>,
    ApiJson(input): ApiJson<ViolationTypeActiveInput>,
) -> Result<ApiJson<ViolationType>, ApiError> {
    let (caller, module) = (caller(&state, principal), module(&state));
    let code = &path.violation_code;
    Ok(ApiJson(
        discipline::types::switch(&module, &caller, &meta, code, input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/discipline/violation-types/{violation_code}/reset",
    tag = "discipline",
    operation_id = "resetViolationType",
    params(ViolationTypePath),
    request_body = ViolationTypeResetInput,
    responses(
        (status = 200, description = "The rule with the law's penalties again.", body = ViolationType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn reset_violation_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ViolationTypePath>,
    ApiJson(input): ApiJson<ViolationTypeResetInput>,
) -> Result<ApiJson<ViolationType>, ApiError> {
    let caller = caller(&state, principal);
    let (module, code) = (module(&state), path.violation_code);
    Ok(ApiJson(
        discipline::types::reset(&module, &caller, &meta, &code, input).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/discipline/violation-types/{violation_code}",
    tag = "discipline",
    operation_id = "updateViolationType",
    params(ViolationTypePath),
    request_body = ViolationTypeUpdate,
    responses(
        (status = 200, description = "The updated violation type (recorded violations keep their penalty).", body = ViolationType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_violation_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ViolationTypePath>,
    ApiJson(input): ApiJson<ViolationTypeUpdate>,
) -> Result<ApiJson<ViolationType>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::types::update(
            &module(&state),
            &caller,
            &meta,
            &path.violation_code,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/discipline/violations/preview",
    tag = "discipline",
    operation_id = "previewPenalty",
    request_body = PenaltyPreviewInput,
    responses(
        (status = 200, description = "The penalty the table proposes (occurrence in the 180-day look-back, money); nothing is recorded.", body = PenaltyProposal),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_penalty(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiJson(input): ApiJson<PenaltyPreviewInput>,
) -> Result<ApiJson<PenaltyProposal>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::violations::preview(&module(&state), &caller, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/discipline/violations",
    tag = "discipline",
    operation_id = "listViolations",
    params(ViolationQuery),
    responses(
        (status = 200, description = "Recorded violations, newest first.", body = ViolationPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_violations(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ViolationQuery>,
) -> Result<ApiJson<ViolationPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = ViolationFilter {
        employee_id: query.employee_id,
        status: query.status,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::violations::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/discipline/violations",
    tag = "discipline",
    operation_id = "recordViolation",
    request_body = ViolationInput,
    responses(
        (status = 201, description = "The violation with its frozen penalty, PENDING_APPROVAL; the approvals request is created in the same transaction.", body = Violation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn record_violation(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<ViolationInput>,
) -> Result<(StatusCode, ApiJson<Violation>), ApiError> {
    let caller = caller(&state, principal);
    let created = discipline::violations::record(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/discipline/violations/{violation_id}",
    tag = "discipline",
    operation_id = "getViolation",
    params(ViolationPath),
    responses(
        (status = 200, description = "The violation with its penalty and deduction status.", body = Violation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_violation(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<ViolationPath>,
) -> Result<ApiJson<Violation>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::violations::get(&module(&state), &caller, path.violation_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/discipline/violations/{violation_id}/timeline",
    tag = "discipline",
    operation_id = "getViolationTimeline",
    params(ViolationPath),
    responses(
        (status = 200, description = "The ordered events of the case (recorded, charge notified, statement, decided, decision notified, acknowledged, objection, answer) with the computed deadlines. Never the investigation notes (T-0142).", body = ViolationTimeline),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_violation_timeline(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<ViolationPath>,
) -> Result<ApiJson<ViolationTimeline>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::case::timeline(&module(&state), &caller, path.violation_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/discipline/violations/{violation_id}/told",
    tag = "discipline",
    operation_id = "tellViolation",
    params(ViolationPath),
    responses(
        (status = 200, description = "The violation with the employee's last day to answer.", body = Violation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn tell_violation(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ViolationPath>,
) -> Result<ApiJson<Violation>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::case::tell(&module(&state), &caller, &meta, path.violation_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/discipline/violations/{violation_id}/exemption",
    tag = "discipline",
    operation_id = "exemptViolation",
    params(ViolationPath),
    request_body = ViolationExemptionInput,
    responses(
        (status = 201, description = "The exemption and what it did to the money.", body = ViolationExemption),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn exempt_violation(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ViolationPath>,
    ApiJson(input): ApiJson<ViolationExemptionInput>,
) -> Result<(StatusCode, ApiJson<ViolationExemption>), ApiError> {
    let caller = caller(&state, principal);
    let exemption =
        discipline::exemptions::exempt(&module(&state), &caller, &meta, path.violation_id, &input)
            .await?;
    Ok((StatusCode::CREATED, ApiJson(exemption)))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ViolationLogQuery {
    /// Part of the name or the employee number, or the number of the violation (at most 100 characters, TOO_LONG).
    pub q: Option<String>,
    /// Default: all.
    #[param(inline)]
    pub state: Option<ViolationLogState>,
    /// The category of the rule, e.g. WORK_HOURS.
    pub category: Option<String>,
    /// Only this severity.
    #[param(inline)]
    pub severity: Option<ViolationSeverity>,
    /// One employee's violations.
    pub employee_id: Option<Uuid>,
    /// Occurred on or after this day (`YYYY-MM-DD`).
    #[param(value_type = Option<String>, format = Date)]
    pub from: Option<CivilDate>,
    /// Occurred on or before this day (`YYYY-MM-DD`); 400 BEFORE_FROM.
    #[param(value_type = Option<String>, format = Date)]
    pub to: Option<CivilDate>,
    /// Default NUMBER (the newest violation has the highest). NAME_AR, NAME_EN: the full name. SEVERITY: violations without one last
    /// either way.
    #[param(inline)]
    pub sort: Option<ViolationLogSort>,
    /// Default DESC.
    #[param(inline)]
    pub order: Option<ViolationLogOrder>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page, with the same filters, sort and order; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ViolationLogPlace {
    /// Part of the name or the employee number, or the number of the violation (at most 100 characters, TOO_LONG).
    pub q: Option<String>,
    /// Default: all.
    #[param(inline)]
    pub state: Option<ViolationLogState>,
    /// The category of the rule, e.g. WORK_HOURS.
    pub category: Option<String>,
    /// Only this severity.
    #[param(inline)]
    pub severity: Option<ViolationSeverity>,
    /// One employee's violations.
    pub employee_id: Option<Uuid>,
    /// Occurred on or after this day (`YYYY-MM-DD`).
    #[param(value_type = Option<String>, format = Date)]
    pub from: Option<CivilDate>,
    /// Occurred on or before this day (`YYYY-MM-DD`); 400 BEFORE_FROM.
    #[param(value_type = Option<String>, format = Date)]
    pub to: Option<CivilDate>,
    /// Default NUMBER (the newest violation has the highest). NAME_AR, NAME_EN: the full name. SEVERITY: violations without one last
    /// either way.
    #[param(inline)]
    pub sort: Option<ViolationLogSort>,
    /// Default DESC.
    #[param(inline)]
    pub order: Option<ViolationLogOrder>,
}

#[utoipa::path(
    get,
    path = "/v1/discipline/log",
    tag = "discipline",
    operation_id = "listViolationLog",
    params(ViolationLogQuery),
    responses(
        (status = 200, description = "The violations of the people the caller may read, one page.", body = ViolationLogPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_violation_log(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ViolationLogQuery>,
) -> Result<ApiJson<ViolationLogPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = ViolationLogFilter {
        q: query.q,
        state: query.state,
        category: query.category,
        severity: query.severity,
        employee_id: query.employee_id,
        from: query.from,
        to: query.to,
        sort: query.sort.unwrap_or_default(),
        order: query.order.unwrap_or_default(),
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::log::list(&module(&state), &caller, &filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/discipline/log/{violation_id}",
    tag = "discipline",
    operation_id = "getViolationLogEntry",
    params(ViolationPath, ViolationLogPlace),
    responses(
        (status = 200, description = "One violation of the log, its place in the list with these filters, and its exemption.", body = ViolationLogDetail),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_violation_log_entry(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<ViolationPath>,
    ApiQuery(query): ApiQuery<ViolationLogPlace>,
) -> Result<ApiJson<ViolationLogDetail>, ApiError> {
    let filter = ViolationLogFilter {
        q: query.q,
        state: query.state,
        category: query.category,
        severity: query.severity,
        employee_id: query.employee_id,
        from: query.from,
        to: query.to,
        sort: query.sort.unwrap_or_default(),
        order: query.order.unwrap_or_default(),
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::log::get(&module(&state), &caller, path.violation_id, &filter).await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ObjectionPath {
    pub objection_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ObjectionQuery {
    /// One employee's objections (needs read on him); omit for the whole company (scope ALL).
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<ObjectionStatus>,
    /// `true`: only open objections whose answer deadline has passed.
    pub overdue: Option<bool>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/discipline/objections",
    tag = "discipline",
    operation_id = "listObjections",
    params(ObjectionQuery),
    responses(
        (status = 200, description = "Objections (grievances, Labour Law Art. 72), newest first.", body = ObjectionPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_objections(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ObjectionQuery>,
) -> Result<ApiJson<ObjectionPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = ObjectionFilter {
        employee_id: query.employee_id,
        status: query.status,
        overdue: query.overdue.unwrap_or(false),
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::objections::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/discipline/objections/{objection_id}",
    tag = "discipline",
    operation_id = "getObjection",
    params(ObjectionPath),
    responses(
        (status = 200, description = "The objection with its deadlines, decision and refund.", body = Objection),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_objection(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<ObjectionPath>,
) -> Result<ApiJson<Objection>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::objections::get(&module(&state), &caller, path.objection_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/discipline/objections/{objection_id}/decision",
    tag = "discipline",
    operation_id = "decideObjection",
    params(ObjectionPath),
    request_body = ObjectionDecisionInput,
    responses(
        (status = 200, description = "The decided objection. ACCEPTED voids the penalty, AMENDED reduces it (never increases it), REJECTED keeps it; money already deducted above the new amount is refunded by the next payroll run.", body = Objection),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn decide_objection(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ObjectionPath>,
    ApiJson(input): ApiJson<ObjectionDecisionInput>,
) -> Result<ApiJson<Objection>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::objections::decide(&module(&state), &caller, &meta, path.objection_id, &input)
            .await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ViolationReportPath {
    pub report_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ViolationReportQuery {
    /// Default: all.
    #[param(inline)]
    pub status: Option<ViolationReportStatus>,
    /// Reports about this employee.
    pub employee_id: Option<Uuid>,
    /// `true`: only those the caller sent.
    pub mine: Option<bool>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page, with the same filters; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/discipline/reports",
    tag = "discipline",
    operation_id = "listViolationReports",
    params(ViolationReportQuery),
    responses(
        (status = 200, description = "Reports the caller sent and those of the people he may record violations of, newest first.", body = ViolationReportPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_violation_reports(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ViolationReportQuery>,
) -> Result<ApiJson<ViolationReportPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = ViolationReportFilter {
        status: query.status,
        employee_id: query.employee_id,
        mine: query.mine.unwrap_or(false),
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::reports::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/discipline/reports",
    tag = "discipline",
    operation_id = "createViolationReport",
    request_body = ViolationReportInput,
    responses(
        (status = 201, description = "The report, waiting for approval.", body = ViolationReport),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_violation_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<ViolationReportInput>,
) -> Result<(StatusCode, ApiJson<ViolationReport>), ApiError> {
    let caller = caller(&state, principal);
    let report = discipline::reports::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(report)))
}

#[utoipa::path(
    get,
    path = "/v1/discipline/reports/{report_id}",
    tag = "discipline",
    operation_id = "getViolationReport",
    params(ViolationReportPath),
    responses(
        (status = 200, description = "One report.", body = ViolationReport),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_violation_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<ViolationReportPath>,
) -> Result<ApiJson<ViolationReport>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::reports::get(&module(&state), &caller, path.report_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/discipline/reports/{report_id}",
    tag = "discipline",
    operation_id = "updateViolationReport",
    params(ViolationReportPath),
    request_body = ViolationReportUpdate,
    responses(
        (status = 200, description = "The changed report.", body = ViolationReport),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_violation_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ViolationReportPath>,
    ApiJson(input): ApiJson<ViolationReportUpdate>,
) -> Result<ApiJson<ViolationReport>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        discipline::reports::update(&module(&state), &caller, &meta, path.report_id, &input)
            .await?,
    ))
}
