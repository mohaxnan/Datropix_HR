//! `/v1/people/business-units*` and `/v1/people/grades*` — the company's own organization
//! catalogues (card T-0249 S1). The rules live in `people::business_units` and `people::grades`;
//! these handlers only translate HTTP.

use axum::extract::State;
use axum::http::StatusCode;
use people::business_units::{BusinessUnit, BusinessUnitInput, BusinessUnitList};
use people::grades::{Grade, GradeInput, GradeList};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath};
use crate::routes::AppState;
use crate::routes::people::{caller, ctx};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct BusinessUnitPath {
    pub business_unit_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct GradePath {
    pub grade_id: Uuid,
}

// --- business units -------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/people/business-units",
    tag = "people",
    operation_id = "listBusinessUnits",
    responses(
        (status = 200, description = "Every business unit, switched-on ones first. Needs people.employee.read at any scope: the manager is shown and the employees are counted only within the reader's reach (`limited`).", body = BusinessUnitList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_business_units(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<BusinessUnitList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::business_units::list(&ctx(&state, &caller)).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/business-units",
    tag = "people",
    operation_id = "createBusinessUnit",
    request_body = BusinessUnitInput,
    responses(
        (status = 201, description = "The created business unit. Needs people.employee.write for the whole company; 409 `code` DUPLICATE; 400 `manager_employee_id` INVALID_REFERENCE / INACTIVE. Audited.", body = BusinessUnit),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_business_unit(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<BusinessUnitInput>,
) -> Result<(StatusCode, ApiJson<BusinessUnit>), ApiError> {
    let caller = caller(&state, principal);
    let unit = people::business_units::create(&ctx(&state, &caller), &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(unit)))
}

#[utoipa::path(
    put,
    path = "/v1/people/business-units/{business_unit_id}",
    tag = "people",
    operation_id = "updateBusinessUnit",
    params(BusinessUnitPath),
    request_body = BusinessUnitInput,
    responses(
        (status = 200, description = "The updated business unit (switched off or on through `active`). Needs people.employee.write for the whole company. Audited when something changes.", body = BusinessUnit),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_business_unit(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<BusinessUnitPath>,
    ApiJson(input): ApiJson<BusinessUnitInput>,
) -> Result<ApiJson<BusinessUnit>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::business_units::update(&ctx(&state, &caller), &meta, path.business_unit_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/people/business-units/{business_unit_id}",
    tag = "people",
    operation_id = "deleteBusinessUnit",
    params(BusinessUnitPath),
    responses(
        (status = 204, description = "Deleted. 409 `id` IN_USE while an employee or an employment change names it: switch it off instead. Audited."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_business_unit(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<BusinessUnitPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    people::business_units::delete(&ctx(&state, &caller), &meta, path.business_unit_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- grades ---------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/people/grades",
    tag = "people",
    operation_id = "listGrades",
    responses(
        (status = 200, description = "Every grade, in the company's order. Needs people.employee.read at any scope: the employees are counted only within the reader's reach (`limited`).", body = GradeList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_grades(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<GradeList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(people::grades::list(&ctx(&state, &caller)).await?))
}

#[utoipa::path(
    post,
    path = "/v1/people/grades",
    tag = "people",
    operation_id = "createGrade",
    request_body = GradeInput,
    responses(
        (status = 201, description = "The created grade. Needs people.employee.write for the whole company; 409 `code` DUPLICATE. Audited.", body = Grade),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_grade(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<GradeInput>,
) -> Result<(StatusCode, ApiJson<Grade>), ApiError> {
    let caller = caller(&state, principal);
    let grade = people::grades::create(&ctx(&state, &caller), &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(grade)))
}

#[utoipa::path(
    put,
    path = "/v1/people/grades/{grade_id}",
    tag = "people",
    operation_id = "updateGrade",
    params(GradePath),
    request_body = GradeInput,
    responses(
        (status = 200, description = "The updated grade (switched off or on through `active`). Needs people.employee.write for the whole company. Audited when something changes.", body = Grade),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_grade(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<GradePath>,
    ApiJson(input): ApiJson<GradeInput>,
) -> Result<ApiJson<Grade>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::grades::update(&ctx(&state, &caller), &meta, path.grade_id, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/people/grades/{grade_id}",
    tag = "people",
    operation_id = "deleteGrade",
    params(GradePath),
    responses(
        (status = 204, description = "Deleted. 409 `id` IN_USE while an employee or an employment change names it: switch it off instead. Audited."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_grade(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<GradePath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    people::grades::delete(&ctx(&state, &caller), &meta, path.grade_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
