//! The company's own employee fields (T-0238): their definitions and an employee's values. Thin HTTP
//! layer over `people::custom_fields`. Defining fields needs `people.employee.write`; a value of a
//! PERSONAL field is read and written with `people.personal.*`, of a JOB field with `people.employee.*`.

use axum::extract::State;
use axum::http::StatusCode;
use people::custom_fields::{
    CustomField, CustomFieldDeletion, CustomFieldInput, CustomFieldList, CustomFieldUpdate,
    CustomFieldValuesInput, EmployeeCustomFields,
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::people::{EmployeePath, caller, ctx};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct CustomFieldPath {
    pub field_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct CustomFieldListQuery {
    /// Also the archived fields (after the others). Default false.
    pub include_archived: Option<bool>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct CustomFieldVersionQuery {
    /// The `version` of the field that the person saw.
    pub expected_version: i32,
}

#[utoipa::path(
    get,
    path = "/v1/people/custom-fields",
    tag = "people",
    operation_id = "listCustomFields",
    params(CustomFieldListQuery),
    responses(
        (status = 200, description = "The company's own employee fields by position. Needs people.employee.read.", body = CustomFieldList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_custom_fields(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<CustomFieldListQuery>,
) -> Result<ApiJson<CustomFieldList>, ApiError> {
    let caller = caller(&state, principal);
    let include_archived = query.include_archived.unwrap_or(false);
    Ok(ApiJson(
        people::custom_fields::list(&ctx(&state, &caller), include_archived).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/custom-fields",
    tag = "people",
    operation_id = "createCustomField",
    request_body = CustomFieldInput,
    responses(
        (status = 201, description = "The created field. Needs people.employee.write. 409 `label_ar` / `label_en` DUPLICATE; 400 `options` NOT_FOR_TYPE / INVALID_VALUE. Audited.", body = CustomField),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_custom_field(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<CustomFieldInput>,
) -> Result<(StatusCode, ApiJson<CustomField>), ApiError> {
    let caller = caller(&state, principal);
    let created = people::custom_fields::create(&ctx(&state, &caller), &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    put,
    path = "/v1/people/custom-fields/{field_id}",
    tag = "people",
    operation_id = "updateCustomField",
    params(CustomFieldPath),
    request_body = CustomFieldUpdate,
    responses(
        (status = 200, description = "The field; version + 1 when something changed. Needs people.employee.write. 404 unknown field; 409 `expected_version` STALE_VERSION; 400 `field_type` TYPE_LOCKED; 409 `options` OPTION_IN_USE (a left-out choice is held by an employee); 409 `options` FIELD_USED_BY_GROUP (an employee group reads a left-out choice; the message names the groups). Audited.", body = CustomField),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_custom_field(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<CustomFieldPath>,
    ApiJson(input): ApiJson<CustomFieldUpdate>,
) -> Result<ApiJson<CustomField>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::custom_fields::update(&ctx(&state, &caller), &meta, path.field_id, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/people/custom-fields/{field_id}",
    tag = "people",
    operation_id = "deleteCustomField",
    params(CustomFieldPath, CustomFieldVersionQuery),
    responses(
        (status = 200, description = "DELETED when nobody held a value, ARCHIVED otherwise (hidden, values kept, can be restored). Needs people.employee.write. 404 unknown field; 409 `expected_version` STALE_VERSION. Audited.", body = CustomFieldDeletion),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_custom_field(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<CustomFieldPath>,
    ApiQuery(query): ApiQuery<CustomFieldVersionQuery>,
) -> Result<ApiJson<CustomFieldDeletion>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::custom_fields::delete(
            &ctx(&state, &caller),
            &meta,
            path.field_id,
            query.expected_version,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/custom-fields/{field_id}/restore",
    tag = "people",
    operation_id = "restoreCustomField",
    params(CustomFieldPath, CustomFieldVersionQuery),
    responses(
        (status = 200, description = "The field, shown again with its values. Needs people.employee.write. 404 unknown field; 409 `expected_version` STALE_VERSION. Audited.", body = CustomField),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn restore_custom_field(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<CustomFieldPath>,
    ApiQuery(query): ApiQuery<CustomFieldVersionQuery>,
) -> Result<ApiJson<CustomField>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::custom_fields::restore(
            &ctx(&state, &caller),
            &meta,
            path.field_id,
            query.expected_version,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/custom-fields",
    tag = "people",
    operation_id = "getEmployeeCustomFields",
    params(EmployeePath),
    responses(
        (status = 200, description = "The company's own fields of the employee with their values: JOB fields with people.employee.read, PERSONAL ones only with people.personal.read as well (opening them is audited). 404 unknown employee.", body = EmployeeCustomFields),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_employee_custom_fields(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<EmployeeCustomFields>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::custom_fields::values(&ctx(&state, &caller), &meta, path.employee_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/people/employees/{employee_id}/custom-fields",
    tag = "people",
    operation_id = "updateEmployeeCustomFields",
    params(EmployeePath),
    request_body = CustomFieldValuesInput,
    responses(
        (status = 200, description = "The employee's fields after the change; fields not named stay. Each value needs the write right of its field's category (403 otherwise). 404 unknown employee; 400 `values[i].field_id` NOT_FOUND / DUPLICATE, `values[i].value` NOT_FOR_TYPE / INVALID_VALUE / REQUIRED; 409 `values[i].expected_version` STALE_VERSION. Audited.", body = EmployeeCustomFields),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_employee_custom_fields(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<CustomFieldValuesInput>,
) -> Result<ApiJson<EmployeeCustomFields>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::custom_fields::update_values(
            &ctx(&state, &caller),
            &meta,
            path.employee_id,
            &input,
        )
        .await?,
    ))
}
