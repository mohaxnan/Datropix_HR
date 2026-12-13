//! `/v1/custody/*`: the asset catalog, custody assignments and the clearance (T-0124). Thin HTTP
//! layer: every rule (permission first, scope on the employee, audit) lives in the `custody`
//! crate. Every endpoint needs an authenticated caller.

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::StatusCode;
use custody::Custody;
use custody::assets::{
    Asset, AssetCategory, AssetFilter, AssetInput, AssetPage, AssetStatus, AssetUpdate,
};
use custody::assignments::{
    Assignment, AssignmentFilter, AssignmentInput, AssignmentPage, AssignmentStatus, ReturnInput,
};
use custody::clearance::Clearance;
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
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AssetQuery {
    #[param(inline)]
    pub status: Option<AssetStatus>,
    #[param(inline)]
    pub category: Option<AssetCategory>,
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
        category: query.category,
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
        (status = 201, description = "The OPEN assignment; the asset is now ASSIGNED.", body = Assignment),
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
    responses(
        (status = 200, description = "Receipt acknowledged: by the employee himself (EMPLOYEE) or, by HR, the signed paper form (SIGNED_FORM).", body = Assignment),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn acknowledge_custody(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<AssignmentPath>,
) -> Result<ApiJson<Assignment>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        custody::assignments::acknowledge(&module(&state), &caller, &meta, path.assignment_id)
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
        (status = 200, description = "The RETURNED assignment; the asset is AVAILABLE again.", body = Assignment),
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
