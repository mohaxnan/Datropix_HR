//! `/v1/custody/*`: the asset catalog, custody assignments and the clearance (T-0124), and the whole
//! life of an item (T-0154: types and the undertaking, requests, objection, correction, transfer,
//! expected return, maintenance, printed receipts). Thin HTTP layer: every rule (permission first,
//! scope on the employee, audit) lives in the `custody` crate. An employee's request for an item is
//! decided through `/v1/approvals/requests/{id}`. Every endpoint needs an authenticated caller.

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use custody::Custody;
use custody::assets::{
    Asset, AssetCategory, AssetFilter, AssetInput, AssetPage, AssetState, AssetStatus, AssetUpdate,
};
use custody::assignments::{
    AcknowledgeInput, Assignment, AssignmentFilter, AssignmentInput, AssignmentPage,
    AssignmentStatus, CustodyCorrectionInput, CustodyDisputeInput, CustodyExpectedReturnInput,
    CustodyStage, CustodySummary, CustodyTransfer, CustodyTransferInput, ReturnInput,
};
use custody::clearance::Clearance;
use custody::damage::{
    CustodyDamageCase, CustodyDamageDecisionInput, CustodyDamageFilter, CustodyDamageInput,
    CustodyDamagePage, CustodyDamageStatus, CustodyDamageUpdate, CustodyPaymentInput,
    CustodyToldInput, CustodyWaiveInput,
};
use custody::objections::{CustodyObjectionAnswerInput, CustodyObjectionInput};
use custody::receipts::{CustodyPdf, CustodyPrintLanguage, CustodyReceiptKind};
use custody::requests::{
    CustodyRequest, CustodyRequestCloseInput, CustodyRequestFilter, CustodyRequestInput,
    CustodyRequestKind, CustodyRequestPage, CustodyRequestStatus,
};
use custody::types::{
    CustodyType, CustodyTypeInput, CustodyTypeList, CustodyTypeUpdate, CustodyUndertaking,
    CustodyUndertakingInput, CustodyUndertakingList,
};
use kernel::{CivilDate, PageRequest, SystemClock};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery, OptionalApiJson};
use crate::routes::AppState;
use crate::routes::letters::PdfDocument;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

pub(crate) fn module(state: &AppState) -> Custody {
    Custody::new(state.database.clone(), Arc::new(SystemClock))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct AssetPath {
    pub asset_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct AssignmentPath {
    pub assignment_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct EmployeePath {
    pub employee_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct CustodyTypePath {
    pub type_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct CustodyRequestPath {
    pub request_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct DamageCasePath {
    pub case_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct DamageCaseQuery {
    /// One employee's cases: one's own, or with `custody.damage.manage` on him; omit for the whole
    /// company.
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<CustodyDamageStatus>,
    /// Only charges whose objection waits for an answer.
    pub objection_open: Option<bool>,
    /// Only charges the employee was not told of yet: his time to object has not started.
    pub not_told: Option<bool>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct UndertakingPath {
    pub undertaking_id: Uuid,
}

/// Where an asset goes: to maintenance, or back into stock.
#[derive(Debug, Clone, Copy, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CustodyMaintenanceInput {
    /// `true` = an item in stock goes to maintenance; `false` = back in stock (repaired, or a lost item
    /// that was found).
    pub in_maintenance: bool,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ReceiptQuery {
    /// Which receipt (default `HANDOVER`).
    #[param(inline)]
    pub kind: Option<CustodyReceiptKind>,
    /// The PDF language (default `AR`).
    #[param(inline)]
    pub language: Option<CustodyPrintLanguage>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ClearanceQuery {
    /// The PDF language (default `AR`).
    #[param(inline)]
    pub language: Option<CustodyPrintLanguage>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct CustodyRequestQuery {
    /// One employee's requests (needs read on him); omit for the whole company (scope ALL).
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub kind: Option<CustodyRequestKind>,
    #[param(inline)]
    pub status: Option<CustodyRequestStatus>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AssetQuery {
    #[param(inline)]
    pub status: Option<AssetStatus>,
    /// Finer than `status`: tells maintenance, lost and written off apart.
    #[param(inline)]
    pub state: Option<AssetState>,
    #[param(inline)]
    pub category: Option<AssetCategory>,
    pub type_id: Option<Uuid>,
    /// Part of the asset code, the number or the name (at most 100 characters).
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
pub struct AssignmentQuery {
    /// One employee's custody (needs read on him); omit for the whole company (scope ALL).
    pub employee_id: Option<Uuid>,
    /// The history of one asset.
    pub asset_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<AssignmentStatus>,
    #[param(inline)]
    pub stage: Option<CustodyStage>,
    pub type_id: Option<Uuid>,
    /// Employees of one legal entity.
    pub legal_entity_id: Option<Uuid>,
    /// OPEN and expected back on or before this day (`YYYY-MM-DD`).
    #[param(value_type = Option<String>, format = Date)]
    pub expected_before: Option<CivilDate>,
    /// Only items returned damaged, lost or incomplete for which nobody opened a damage case yet.
    pub without_case: Option<bool>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/custody/assets",
    tag = "custody",
    operation_id = "listCustodyAssets",
    params(AssetQuery),
    responses(
        (status = 200, description = "The asset catalog by asset code, with the current holder.", body = AssetPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_custody_assets(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<AssetQuery>,
) -> Result<ApiJson<AssetPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = AssetFilter {
        status: query.status,
        state: query.state,
        category: query.category,
        type_id: query.type_id,
        search: query.q,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assets::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/assets",
    tag = "custody",
    operation_id = "createCustodyAsset",
    request_body = AssetInput,
    responses(
        (status = 201, description = "The new AVAILABLE asset.", body = Asset),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_custody_asset(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<AssetInput>,
) -> Result<(StatusCode, ApiJson<Asset>), ApiError> {
    let caller = caller(&state, principal);
    let created = custody::assets::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/custody/assets/{asset_id}",
    tag = "custody",
    operation_id = "getCustodyAsset",
    params(AssetPath),
    responses(
        (status = 200, description = "The asset with its current holder.", body = Asset),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_custody_asset(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<AssetPath>,
) -> Result<ApiJson<Asset>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assets::get(&module(&state), &caller, path.asset_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/custody/assets/{asset_id}",
    tag = "custody",
    operation_id = "updateCustodyAsset",
    params(AssetPath),
    request_body = AssetUpdate,
    responses(
        (status = 200, description = "The updated asset (not RETIRED).", body = Asset),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_custody_asset(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<AssetPath>,
    ApiJson(input): ApiJson<AssetUpdate>,
) -> Result<ApiJson<Asset>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assets::update(&module(&state), &caller, &meta, path.asset_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/assets/{asset_id}/retire",
    tag = "custody",
    operation_id = "retireCustodyAsset",
    params(AssetPath),
    responses(
        (status = 200, description = "The RETIRED asset (it must not be with an employee).", body = Asset),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn retire_custody_asset(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<AssetPath>,
) -> Result<ApiJson<Asset>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assets::retire(&module(&state), &caller, &meta, path.asset_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/assets/{asset_id}/maintenance",
    tag = "custody",
    operation_id = "setCustodyAssetMaintenance",
    params(AssetPath),
    request_body = CustodyMaintenanceInput,
    responses(
        (status = 200, description = "The asset in maintenance, or back in stock (repaired, or a lost one that was found). Needs `custody.asset.manage`; 409 `state` NOT_AVAILABLE / NOT_IN_MAINTENANCE. Audited.", body = Asset),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_custody_asset_maintenance(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<AssetPath>,
    ApiJson(input): ApiJson<CustodyMaintenanceInput>,
) -> Result<ApiJson<Asset>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assets::set_maintenance(
            &module(&state),
            &caller,
            &meta,
            path.asset_id,
            input.in_maintenance,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/custody/assignments",
    tag = "custody",
    operation_id = "listCustodyAssignments",
    params(AssignmentQuery),
    responses(
        (status = 200, description = "Custody assignments, newest first.", body = AssignmentPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_custody_assignments(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<AssignmentQuery>,
) -> Result<ApiJson<AssignmentPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = AssignmentFilter {
        employee_id: query.employee_id,
        asset_id: query.asset_id,
        status: query.status,
        stage: query.stage,
        type_id: query.type_id,
        legal_entity_id: query.legal_entity_id,
        expected_before: query.expected_before,
        without_case: query.without_case.unwrap_or(false),
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assignments::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/assignments",
    tag = "custody",
    operation_id = "assignCustody",
    request_body = AssignmentInput,
    responses(
        (status = 201, description = "The OPEN assignment; the asset is now ASSIGNED. Never to oneself (400 OWN_CUSTODY).", body = Assignment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn assign_custody(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<AssignmentInput>,
) -> Result<(StatusCode, ApiJson<Assignment>), ApiError> {
    let caller = caller(&state, principal);
    let created = custody::assignments::assign(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/custody/assignments/{assignment_id}",
    tag = "custody",
    operation_id = "getCustodyAssignment",
    params(AssignmentPath),
    responses(
        (status = 200, description = "The assignment.", body = Assignment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_custody_assignment(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<AssignmentPath>,
) -> Result<ApiJson<Assignment>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assignments::get(&module(&state), &caller, path.assignment_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/assignments/{assignment_id}/acknowledge",
    tag = "custody",
    operation_id = "acknowledgeCustody",
    params(AssignmentPath),
    request_body = Option<AcknowledgeInput>,
    responses(
        (status = 200, description = "Receipt acknowledged: by the employee himself (EMPLOYEE) or, by HR, the signed paper form (SIGNED_FORM). The body names the undertaking he accepted; it must be the one in force (409 `undertaking_id` STALE) and may be left out unless `undertaking_required` (400 REQUIRED). 409 `status` DISPUTED.", body = Assignment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn acknowledge_custody(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<AssignmentPath>,
    OptionalApiJson(input): OptionalApiJson<AcknowledgeInput>,
) -> Result<ApiJson<Assignment>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assignments::acknowledge(
            &module(&state),
            &caller,
            &meta,
            path.assignment_id,
            &input.unwrap_or_default(),
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/assignments/{assignment_id}/return",
    tag = "custody",
    operation_id = "returnCustody",
    params(AssignmentPath),
    request_body = ReturnInput,
    responses(
        (status = 200, description = "The RETURNED assignment; the asset is AVAILABLE again, in maintenance when it came back DAMAGED, and lost when LOST. Never one's own item (400 OWN_CUSTODY).", body = Assignment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn return_custody(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<AssignmentPath>,
    ApiJson(input): ApiJson<ReturnInput>,
) -> Result<ApiJson<Assignment>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assignments::return_asset(
            &module(&state),
            &caller,
            &meta,
            path.assignment_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/assignments/{assignment_id}/dispute",
    tag = "custody",
    operation_id = "disputeCustody",
    params(AssignmentPath),
    request_body = CustodyDisputeInput,
    responses(
        (status = 200, description = "The employee himself reports a problem with a hand-over instead of confirming it; the custody officers are told (CUSTODY_DISPUTED). 409 `acknowledged` ALREADY_ACKNOWLEDGED, `status` DISPUTED / NOT_OPEN. Audited without the note.", body = Assignment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn dispute_custody(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<AssignmentPath>,
    ApiJson(input): ApiJson<CustodyDisputeInput>,
) -> Result<ApiJson<Assignment>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assignments::dispute(&module(&state), &caller, &meta, path.assignment_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/assignments/{assignment_id}/correct",
    tag = "custody",
    operation_id = "correctCustodyHandover",
    params(AssignmentPath),
    request_body = CustodyCorrectionInput,
    responses(
        (status = 200, description = "HR corrects the condition and the accessories of a disputed hand-over; the employee is asked to confirm again. 409 `status` NOT_DISPUTED. Never one's own item (400 OWN_CUSTODY). Audited.", body = Assignment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn correct_custody_handover(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<AssignmentPath>,
    ApiJson(input): ApiJson<CustodyCorrectionInput>,
) -> Result<ApiJson<Assignment>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assignments::correct(&module(&state), &caller, &meta, path.assignment_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/assignments/{assignment_id}/cancel",
    tag = "custody",
    operation_id = "cancelCustodyHandover",
    params(AssignmentPath),
    responses(
        (status = 200, description = "HR cancels a disputed hand-over that did not take place: the asset is AVAILABLE again and the request it answered waits again. 409 `status` NOT_DISPUTED. Never one's own item (400 OWN_CUSTODY). Audited.", body = Assignment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn cancel_custody_handover(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<AssignmentPath>,
) -> Result<ApiJson<Assignment>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assignments::cancel(&module(&state), &caller, &meta, path.assignment_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/assignments/{assignment_id}/expected-return",
    tag = "custody",
    operation_id = "setCustodyExpectedReturn",
    params(AssignmentPath),
    request_body = CustodyExpectedReturnInput,
    responses(
        (status = 200, description = "HR moves or removes the expected return of an OPEN assignment; the employee is told about a new day (CUSTODY_RETURN_DUE). Never one's own item (400 OWN_CUSTODY). Audited with the day before.", body = Assignment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_custody_expected_return(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<AssignmentPath>,
    ApiJson(input): ApiJson<CustodyExpectedReturnInput>,
) -> Result<ApiJson<Assignment>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assignments::set_expected_return(
            &module(&state),
            &caller,
            &meta,
            path.assignment_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/assignments/{assignment_id}/transfer",
    tag = "custody",
    operation_id = "transferCustody",
    params(AssignmentPath),
    request_body = CustodyTransferInput,
    responses(
        (status = 200, description = "Moves an item to another employee in one step: the first assignment is RETURNED and a new one waits for the new employee's confirmation. Needs `custody.assignment.manage` on both. 400 `condition` RETURN_INSTEAD for DAMAGED / LOST. Never one's own item, and never to oneself (400 OWN_CUSTODY). Both audited.", body = CustodyTransfer),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn transfer_custody(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<AssignmentPath>,
    ApiJson(input): ApiJson<CustodyTransferInput>,
) -> Result<ApiJson<CustodyTransfer>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assignments::transfer(&module(&state), &caller, &meta, path.assignment_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/custody/assignments/{assignment_id}/receipt/pdf",
    tag = "custody",
    operation_id = "downloadCustodyReceiptPdf",
    params(AssignmentPath, ReceiptQuery),
    responses(
        (status = 200, description = "The hand-over or return receipt as a PDF, rendered on demand, never stored; notes are not printed. 409 `status` DISPUTED / CANCELLED (hand-over), NOT_RETURNED / LOST (return). Audited.", content_type = "application/pdf", body = PdfDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_custody_receipt_pdf(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<AssignmentPath>,
    ApiQuery(query): ApiQuery<ReceiptQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    pdf_response(
        custody::receipts::receipt(
            &module(&state),
            &caller,
            &meta,
            path.assignment_id,
            query.kind.unwrap_or_default(),
            query.language.unwrap_or_default(),
        )
        .await?,
    )
}

#[utoipa::path(
    get,
    path = "/v1/custody/employees/{employee_id}/clearance",
    tag = "custody",
    operation_id = "getCustodyClearance",
    params(EmployeePath),
    responses(
        (status = 200, description = "The employee's outstanding (not returned) custody; cleared = nothing outstanding.", body = Clearance),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_custody_clearance(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<Clearance>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::clearance::clearance(&module(&state), &caller, path.employee_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/custody/employees/{employee_id}/clearance/pdf",
    tag = "custody",
    operation_id = "downloadCustodyClearancePdf",
    params(EmployeePath, ClearanceQuery),
    responses(
        (status = 200, description = "The printed clearance of an employee who holds nothing any more, with the items charged or waived on his confirmed settlement. 409 `outstanding` CUSTODY_OUTSTANDING while an item is still with him, DAMAGE_CASE_OPEN while a damage case is not closed. Audited.", content_type = "application/pdf", body = PdfDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_custody_clearance_pdf(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiQuery(query): ApiQuery<ClearanceQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    pdf_response(
        custody::receipts::clearance(
            &module(&state),
            &caller,
            &meta,
            path.employee_id,
            query.language.unwrap_or_default(),
        )
        .await?,
    )
}

#[utoipa::path(
    get,
    path = "/v1/custody/summary",
    tag = "custody",
    operation_id = "getCustodySummary",
    responses(
        (status = 200, description = "What waits in the company's custody today. Needs `custody.assignment.read` company-wide.", body = CustodySummary),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_custody_summary(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<CustodySummary>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assignments::summary(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/custody/types",
    tag = "custody",
    operation_id = "listCustodyTypes",
    responses(
        (status = 200, description = "Every type of custody item, archived ones last; the 9 built-in ones are written on first use.", body = CustodyTypeList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_custody_types(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<CustodyTypeList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::types::list(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/types",
    tag = "custody",
    operation_id = "createCustodyType",
    request_body = CustodyTypeInput,
    responses(
        (status = 201, description = "The new type. Needs `custody.asset.manage`; 409 `name_ar` DUPLICATE. Audited.", body = CustodyType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_custody_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<CustodyTypeInput>,
) -> Result<(StatusCode, ApiJson<CustodyType>), ApiError> {
    let caller = caller(&state, principal);
    let created = custody::types::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    put,
    path = "/v1/custody/types/{type_id}",
    tag = "custody",
    operation_id = "updateCustodyType",
    params(CustodyTypePath),
    request_body = CustodyTypeUpdate,
    responses(
        (status = 200, description = "The updated type (`active: false` archives it; its items keep it). Needs `custody.asset.manage`; 409 `name_ar` DUPLICATE. Audited.", body = CustodyType),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_custody_type(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<CustodyTypePath>,
    ApiJson(input): ApiJson<CustodyTypeUpdate>,
) -> Result<ApiJson<CustodyType>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::types::update(&module(&state), &caller, &meta, path.type_id, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/custody/undertaking",
    tag = "custody",
    operation_id = "getCustodyUndertaking",
    responses(
        (status = 200, description = "The custody undertaking in force: what the employee reads before he confirms a receipt.", body = CustodyUndertaking),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_custody_undertaking(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<CustodyUndertaking>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::types::undertaking(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/custody/undertaking",
    tag = "custody",
    operation_id = "updateCustodyUndertaking",
    request_body = CustodyUndertakingInput,
    responses(
        (status = 200, description = "A new version of the undertaking; earlier confirmations keep the wording they accepted. Needs `custody.asset.manage`. Audited.", body = CustodyUndertaking),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_custody_undertaking(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<CustodyUndertakingInput>,
) -> Result<ApiJson<CustodyUndertaking>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::types::update_undertaking(&module(&state), &caller, &meta, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/custody/requests",
    tag = "custody",
    operation_id = "listCustodyRequests",
    params(CustodyRequestQuery),
    responses(
        (status = 200, description = "Custody requests in every status, newest first.", body = CustodyRequestPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_custody_requests(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<CustodyRequestQuery>,
) -> Result<ApiJson<CustodyRequestPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = CustodyRequestFilter {
        employee_id: query.employee_id,
        kind: query.kind,
        status: query.status,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::requests::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/requests",
    tag = "custody",
    operation_id = "createCustodyRequest",
    request_body = CustodyRequestInput,
    responses(
        (status = 201, description = "The caller's own request. ISSUE: an item of a type, PENDING in the approvals engine (type `custody_request`). RETURN: to give back an item he holds, waits for the collection at once. Needs `custody.request.submit`. 409 `assignment_id` ALREADY_REQUESTED. Audited without the reason.", body = CustodyRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_custody_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<CustodyRequestInput>,
) -> Result<(StatusCode, ApiJson<CustodyRequest>), ApiError> {
    let caller = caller(&state, principal);
    let created = custody::requests::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/custody/requests/{request_id}",
    tag = "custody",
    operation_id = "getCustodyRequest",
    params(CustodyRequestPath),
    responses(
        (status = 200, description = "The custody request.", body = CustodyRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_custody_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<CustodyRequestPath>,
) -> Result<ApiJson<CustodyRequest>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::requests::get(&module(&state), &caller, path.request_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/requests/{request_id}/cancel",
    tag = "custody",
    operation_id = "cancelCustodyRequest",
    params(CustodyRequestPath),
    request_body = Option<CustodyRequestCloseInput>,
    responses(
        (status = 200, description = "Withdraws a request that waits for the hand-over or the collection: by the employee himself or with `custody.assignment.manage` on him; then the employee is told (CUSTODY_REQUEST_CLOSED) and reads the reason, if one was given, on the request. 409 `status` NOT_WAITING: a PENDING one is cancelled through its approval request. Audited.", body = CustodyRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn cancel_custody_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<CustodyRequestPath>,
    OptionalApiJson(input): OptionalApiJson<CustodyRequestCloseInput>,
) -> Result<ApiJson<CustodyRequest>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::requests::cancel(
            &module(&state),
            &caller,
            &meta,
            path.request_id,
            &input.unwrap_or_default(),
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/custody/damage-cases",
    tag = "custody",
    operation_id = "listCustodyDamageCases",
    params(DamageCaseQuery),
    responses(
        (status = 200, description = "Damage cases, newest first: one's own with `employee_id`, otherwise with `custody.damage.manage`.", body = CustodyDamagePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_custody_damage_cases(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<DamageCaseQuery>,
) -> Result<ApiJson<CustodyDamagePage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = CustodyDamageFilter {
        employee_id: query.employee_id,
        status: query.status,
        objection_open: query.objection_open.unwrap_or(false),
        not_told: query.not_told.unwrap_or(false),
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::damage::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/damage-cases",
    tag = "custody",
    operation_id = "openCustodyDamageCase",
    request_body = CustodyDamageInput,
    responses(
        (status = 201, description = "The OPEN case of an item returned damaged, lost or incomplete; one per assignment. Needs `custody.damage.manage` on the employee, never for oneself (400 OWN_CUSTODY). 409 `assignment_id` NO_DAMAGE / CASE_EXISTS. Audited.", body = CustodyDamageCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn open_custody_damage_case(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<CustodyDamageInput>,
) -> Result<(StatusCode, ApiJson<CustodyDamageCase>), ApiError> {
    let caller = caller(&state, principal);
    let created = custody::damage::open(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/custody/damage-cases/{case_id}",
    tag = "custody",
    operation_id = "getCustodyDamageCase",
    params(DamageCasePath),
    responses(
        (status = 200, description = "The case: for the employee himself or with `custody.damage.manage` on him.", body = CustodyDamageCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_custody_damage_case(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<DamageCasePath>,
) -> Result<ApiJson<CustodyDamageCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::damage::get(&module(&state), &caller, path.case_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/custody/damage-cases/{case_id}",
    tag = "custody",
    operation_id = "updateCustodyDamageCase",
    params(DamageCasePath),
    request_body = CustodyDamageUpdate,
    responses(
        (status = 200, description = "The corrected case while it is not decided (409 `status` ALREADY_DECIDED). Needs `custody.damage.manage` on the employee, never for oneself (400 OWN_CUSTODY). Audited.", body = CustodyDamageCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_custody_damage_case(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DamageCasePath>,
    ApiJson(input): ApiJson<CustodyDamageUpdate>,
) -> Result<ApiJson<CustodyDamageCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::damage::update(&module(&state), &caller, &meta, path.case_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/damage-cases/{case_id}/decision",
    tag = "custody",
    operation_id = "decideCustodyDamageCase",
    params(DamageCasePath),
    request_body = CustodyDamageDecisionInput,
    responses(
        (status = 200, description = "A person decides the case with a reason: no charge, or a charge up to the estimated cost. The employee gets a notice (CUSTODY_CHARGED). His time to object starts the day he is told: `/seen` when he opens the case, or `/told` by HR. From then the case has both last days, `objection_deadline` inside the company and `court_deadline` for the labour court. Nothing is deducted before he was told and the company period is over; then payroll deducts from `deduct_from` on, at most five days' wage a month inside the half-wage limit, and carries the rest. Needs `custody.damage.manage` on the employee, never for oneself (400 OWN_CUSTODY). 409 `status` ALREADY_DECIDED. Audited.", body = CustodyDamageCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn decide_custody_damage_case(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DamageCasePath>,
    ApiJson(input): ApiJson<CustodyDamageDecisionInput>,
) -> Result<ApiJson<CustodyDamageCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::damage::decide(&module(&state), &caller, &meta, path.case_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/damage-cases/{case_id}/seen",
    tag = "custody",
    operation_id = "openCustodyCharge",
    params(DamageCasePath),
    responses(
        (status = 200, description = "The employee opens the case of his own charge (404 for anyone else's): the first time, he is told, and his time to object starts today. Call it when his page of the case opens; again, it changes nothing. Audited once.", body = CustodyDamageCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn open_custody_charge(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DamageCasePath>,
) -> Result<ApiJson<CustodyDamageCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::damage::seen(&module(&state), &caller, &meta, path.case_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/damage-cases/{case_id}/told",
    tag = "custody",
    operation_id = "recordCustodyChargeTold",
    params(DamageCasePath),
    request_body = CustodyToldInput,
    responses(
        (status = 200, description = "HR records the day and the way the employee was told of the charge outside the system; his time to object starts that day. Needs `custody.damage.manage` on him, never for oneself (400 OWN_CUSTODY). 409 `status` NOT_CHARGED, `told_on` ALREADY_TOLD. Audited.", body = CustodyDamageCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn record_custody_charge_told(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DamageCasePath>,
    ApiJson(input): ApiJson<CustodyToldInput>,
) -> Result<ApiJson<CustodyDamageCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::damage::tell(&module(&state), &caller, &meta, path.case_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/damage-cases/{case_id}/objection",
    tag = "custody",
    operation_id = "objectToCustodyCharge",
    params(DamageCasePath),
    request_body = CustodyObjectionInput,
    responses(
        (status = 200, description = "The employee objects to his own charge (404 for anyone else's), once; nothing is deducted until it is answered. 409 `status` NOT_CHARGED / OBJECTION_EXISTS, `objection_deadline` OBJECTION_DEADLINE_PASSED. Audited without the text.", body = CustodyDamageCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn object_to_custody_charge(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DamageCasePath>,
    ApiJson(input): ApiJson<CustodyObjectionInput>,
) -> Result<ApiJson<CustodyDamageCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::objections::file(&module(&state), &caller, &meta, path.case_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/damage-cases/{case_id}/objection/withdraw",
    tag = "custody",
    operation_id = "withdrawCustodyObjection",
    params(DamageCasePath),
    responses(
        (status = 200, description = "The employee takes his open objection back; the charge stands and there is no second objection. 409 `status` OBJECTION_NOT_OPEN. Audited.", body = CustodyDamageCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn withdraw_custody_objection(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DamageCasePath>,
) -> Result<ApiJson<CustodyDamageCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::objections::withdraw(&module(&state), &caller, &meta, path.case_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/damage-cases/{case_id}/objection/answer",
    tag = "custody",
    operation_id = "answerCustodyObjection",
    params(DamageCasePath),
    request_body = CustodyObjectionAnswerInput,
    responses(
        (status = 200, description = "Accepted (no charge), reduced or rejected, with a reason; the employee is told (CUSTODY_CHARGE_DECIDED). Needs `custody.damage.manage` on the employee, never for oneself (400 OWN_CUSTODY). Not by the person who decided the charge (403 `status` DECIDER_CANNOT_ANSWER). 409 `status` OBJECTION_NOT_OPEN. Audited.", body = CustodyDamageCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn answer_custody_objection(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DamageCasePath>,
    ApiJson(input): ApiJson<CustodyObjectionAnswerInput>,
) -> Result<ApiJson<CustodyDamageCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::objections::answer(&module(&state), &caller, &meta, path.case_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/damage-cases/{case_id}/waive",
    tag = "custody",
    operation_id = "waiveCustodyCharge",
    params(DamageCasePath),
    request_body = CustodyWaiveInput,
    responses(
        (status = 200, description = "HR gives up what is left of the charge, with a reason; the employee is told. A payroll run that held it must be calculated again. Needs `custody.damage.manage` on the employee, never for oneself (400 OWN_CUSTODY). 409 `status` NOT_CHARGED. Audited.", body = CustodyDamageCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn waive_custody_charge(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DamageCasePath>,
    ApiJson(input): ApiJson<CustodyWaiveInput>,
) -> Result<ApiJson<CustodyDamageCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::damage::waive(&module(&state), &caller, &meta, path.case_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/custody/damage-cases/{case_id}/payment",
    tag = "custody",
    operation_id = "recordCustodyPayment",
    params(DamageCasePath),
    request_body = CustodyPaymentInput,
    responses(
        (status = 200, description = "Records that the employee paid all that is left, outside payroll (no money moves here): RECOVERED. Needs `custody.damage.manage` on the employee, never for oneself (400 OWN_CUSTODY). 409 `status` NOT_CHARGED / OBJECTION_OPEN, `amount` STALE. Audited.", body = CustodyDamageCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn record_custody_payment(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DamageCasePath>,
    ApiJson(input): ApiJson<CustodyPaymentInput>,
) -> Result<ApiJson<CustodyDamageCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::damage::record_payment(&module(&state), &caller, &meta, path.case_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/custody/undertakings",
    tag = "custody",
    operation_id = "listCustodyUndertakings",
    responses(
        (status = 200, description = "Every wording of the undertaking, newest first; the first one is in force. Needs `custody.asset.read`.", body = CustodyUndertakingList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_custody_undertakings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<CustodyUndertakingList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::types::undertakings(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/custody/undertakings/{undertaking_id}",
    tag = "custody",
    operation_id = "getCustodyUndertakingVersion",
    params(UndertakingPath),
    responses(
        (status = 200, description = "One wording: the `undertaking_id` of an assignment is what the employee accepted with his receipt.", body = CustodyUndertaking),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_custody_undertaking_version(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<UndertakingPath>,
) -> Result<ApiJson<CustodyUndertaking>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::types::undertaking_by_id(&module(&state), &caller, path.undertaking_id).await?,
    ))
}

fn pdf_response(pdf: CustodyPdf) -> Result<Response, ApiError> {
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", pdf.file_name))
        .map_err(|_| ApiError(kernel::AppError::internal()))?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/pdf"),
            ),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        pdf.bytes,
    )
        .into_response())
}
