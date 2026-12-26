//! The employee file (T-0200): business contact, home data, emergency contacts, dependants,
//! qualifications, work locations and dated employment changes. Thin HTTP layer over the `people`
//! crate. Home, emergency and family data need `people.personal.read` / `people.personal.write`
//! (403 without them, file rights alone do not count); the rest `people.employee.*`.

use axum::extract::State;
use axum::http::StatusCode;
use kernel::PageRequest;
use people::contact::{EmployeeContact, EmployeeContactInput};
use people::dependants::{Dependant, DependantInput, DependantList};
use people::drafts::{
    EmployeeDraft, EmployeeDraftData, EmployeeDraftFinish, EmployeeDraftList, EmployeeDraftUpdate,
};
use people::emergency::{EmergencyContact, EmergencyContactInput, EmergencyContactList};
use people::employees::Employee;
use people::employment_changes::{
    EmploymentChange, EmploymentChangeInput, EmploymentChangeList, EmploymentChangePage,
    EmploymentChangeStatus,
};
use people::fences::WorkLocationFenceInput;
use people::home::{EmployeeHome, EmployeeHomeInput};
use people::qualifications::{Qualification, QualificationInput, QualificationList};
use people::work_locations::{
    WorkLocation, WorkLocationHeadInput, WorkLocationInput, WorkLocationList,
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::people::{EmployeePath, caller, ctx, sheet_dates};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct DraftPath {
    pub draft_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct EmergencyContactPath {
    pub employee_id: Uuid,
    pub contact_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct DependantPath {
    pub employee_id: Uuid,
    pub dependant_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct QualificationPath {
    pub employee_id: Uuid,
    pub qualification_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct EmploymentChangePath {
    pub employee_id: Uuid,
    pub change_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct WorkLocationPath {
    pub work_location_id: Uuid,
}

/// Filter and paging of the company's employment changes.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct EmploymentChangeQuery {
    /// Only changes in this state.
    #[param(inline)]
    pub status: Option<EmploymentChangeStatus>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/contact",
    tag = "people",
    operation_id = "getEmployeeContact",
    params(EmployeePath),
    responses(
        (status = 200, description = "Business contact data; unknown fields are null.", body = EmployeeContact),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_contact(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<EmployeeContact>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::contact::get(&ctx(&state, &caller), path.employee_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/people/employees/{employee_id}/contact",
    tag = "people",
    operation_id = "updateEmployeeContact",
    params(EmployeePath),
    request_body = EmployeeContactInput,
    responses(
        (status = 200, description = "The saved business contact data.", body = EmployeeContact),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_contact(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<EmployeeContactInput>,
) -> Result<ApiJson<EmployeeContact>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::contact::update(&ctx(&state, &caller), &meta, path.employee_id, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/home",
    tag = "people",
    operation_id = "getEmployeeHome",
    params(EmployeePath),
    responses(
        (status = 200, description = "Personal e-mail and home addresses; unknown parts are null. The opening is recorded in the audit log.", body = EmployeeHome),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_home(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<EmployeeHome>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::home::get(&ctx(&state, &caller), &meta, path.employee_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/people/employees/{employee_id}/home",
    tag = "people",
    operation_id = "updateEmployeeHome",
    params(EmployeePath),
    request_body = EmployeeHomeInput,
    responses(
        (status = 200, description = "The saved home data.", body = EmployeeHome),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_home(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<EmployeeHomeInput>,
) -> Result<ApiJson<EmployeeHome>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::home::update(&ctx(&state, &caller), &meta, path.employee_id, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/emergency-contacts",
    tag = "people",
    operation_id = "listEmergencyContacts",
    params(EmployeePath),
    responses(
        (status = 200, description = "The emergency contacts in the order to call them. The opening is recorded in the audit log.", body = EmergencyContactList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_emergency_contacts(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<EmergencyContactList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::emergency::list(&ctx(&state, &caller), &meta, path.employee_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/{employee_id}/emergency-contacts",
    tag = "people",
    operation_id = "createEmergencyContact",
    params(EmployeePath),
    request_body = EmergencyContactInput,
    responses(
        (status = 201, description = "The created emergency contact.", body = EmergencyContact),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_emergency_contact(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<EmergencyContactInput>,
) -> Result<(StatusCode, ApiJson<EmergencyContact>), ApiError> {
    let caller = caller(&state, principal);
    let created =
        people::emergency::create(&ctx(&state, &caller), &meta, path.employee_id, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    put,
    path = "/v1/people/employees/{employee_id}/emergency-contacts/{contact_id}",
    tag = "people",
    operation_id = "updateEmergencyContact",
    params(EmergencyContactPath),
    request_body = EmergencyContactInput,
    responses(
        (status = 200, description = "The updated emergency contact.", body = EmergencyContact),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_emergency_contact(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmergencyContactPath>,
    ApiJson(input): ApiJson<EmergencyContactInput>,
) -> Result<ApiJson<EmergencyContact>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::emergency::update(
            &ctx(&state, &caller),
            &meta,
            path.employee_id,
            path.contact_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/people/employees/{employee_id}/emergency-contacts/{contact_id}",
    tag = "people",
    operation_id = "deleteEmergencyContact",
    params(EmergencyContactPath),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_emergency_contact(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmergencyContactPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    people::emergency::delete(
        &ctx(&state, &caller),
        &meta,
        path.employee_id,
        path.contact_id,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/dependants",
    tag = "people",
    operation_id = "listDependants",
    params(EmployeePath),
    responses(
        (status = 200, description = "The dependants and why their data is kept. The opening is recorded in the audit log.", body = DependantList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_dependants(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<DependantList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::dependants::list(&ctx(&state, &caller), &meta, path.employee_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/{employee_id}/dependants",
    tag = "people",
    operation_id = "createDependant",
    params(EmployeePath),
    request_body = DependantInput,
    responses(
        (status = 201, description = "The created dependant.", body = Dependant),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_dependant(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<DependantInput>,
) -> Result<(StatusCode, ApiJson<Dependant>), ApiError> {
    let caller = caller(&state, principal);
    let created =
        people::dependants::create(&ctx(&state, &caller), &meta, path.employee_id, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    put,
    path = "/v1/people/employees/{employee_id}/dependants/{dependant_id}",
    tag = "people",
    operation_id = "updateDependant",
    params(DependantPath),
    request_body = DependantInput,
    responses(
        (status = 200, description = "The updated dependant.", body = Dependant),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_dependant(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DependantPath>,
    ApiJson(input): ApiJson<DependantInput>,
) -> Result<ApiJson<Dependant>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::dependants::update(
            &ctx(&state, &caller),
            &meta,
            path.employee_id,
            path.dependant_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/people/employees/{employee_id}/dependants/{dependant_id}",
    tag = "people",
    operation_id = "deleteDependant",
    params(DependantPath),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_dependant(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DependantPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    people::dependants::delete(
        &ctx(&state, &caller),
        &meta,
        path.employee_id,
        path.dependant_id,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/qualifications",
    tag = "people",
    operation_id = "listQualifications",
    params(EmployeePath),
    responses(
        (status = 200, description = "The qualifications, latest first.", body = QualificationList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_qualifications(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<QualificationList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::qualifications::list(&ctx(&state, &caller), path.employee_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/{employee_id}/qualifications",
    tag = "people",
    operation_id = "createQualification",
    params(EmployeePath),
    request_body = QualificationInput,
    responses(
        (status = 201, description = "The created qualification.", body = Qualification),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_qualification(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<QualificationInput>,
) -> Result<(StatusCode, ApiJson<Qualification>), ApiError> {
    let caller = caller(&state, principal);
    let created =
        people::qualifications::create(&ctx(&state, &caller), &meta, path.employee_id, &input)
            .await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    put,
    path = "/v1/people/employees/{employee_id}/qualifications/{qualification_id}",
    tag = "people",
    operation_id = "updateQualification",
    params(QualificationPath),
    request_body = QualificationInput,
    responses(
        (status = 200, description = "The updated qualification.", body = Qualification),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_qualification(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<QualificationPath>,
    ApiJson(input): ApiJson<QualificationInput>,
) -> Result<ApiJson<Qualification>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::qualifications::update(
            &ctx(&state, &caller),
            &meta,
            path.employee_id,
            path.qualification_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/people/employees/{employee_id}/qualifications/{qualification_id}",
    tag = "people",
    operation_id = "deleteQualification",
    params(QualificationPath),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_qualification(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<QualificationPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    people::qualifications::delete(
        &ctx(&state, &caller),
        &meta,
        path.employee_id,
        path.qualification_id,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/people/work-locations",
    tag = "people",
    operation_id = "listWorkLocations",
    responses(
        (status = 200, description = "Every work location, active ones first.", body = WorkLocationList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_work_locations(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<WorkLocationList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::work_locations::list(&ctx(&state, &caller)).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/work-locations",
    tag = "people",
    operation_id = "createWorkLocation",
    request_body = WorkLocationInput,
    responses(
        (status = 201, description = "The created work location. 400 `area_id` INVALID_REFERENCE / INACTIVE (an area that is switched off); 400 `time_zone` INVALID_FORMAT (not an IANA time zone id).", body = WorkLocation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_work_location(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<WorkLocationInput>,
) -> Result<(StatusCode, ApiJson<WorkLocation>), ApiError> {
    let caller = caller(&state, principal);
    let created = people::work_locations::create(&ctx(&state, &caller), &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    put,
    path = "/v1/people/work-locations/{work_location_id}",
    tag = "people",
    operation_id = "updateWorkLocation",
    params(WorkLocationPath),
    request_body = WorkLocationInput,
    responses(
        (status = 200, description = "The updated work location. `area_id` / `time_zone` left out = unchanged. 400 `area_id` INVALID_REFERENCE / INACTIVE when the area is set or changed; 400 `time_zone` INVALID_FORMAT.", body = WorkLocation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_work_location(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<WorkLocationPath>,
    ApiJson(input): ApiJson<WorkLocationInput>,
) -> Result<ApiJson<WorkLocation>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::work_locations::update(
            &ctx(&state, &caller),
            &meta,
            path.work_location_id,
            &input,
            &sheet_dates(),
        )
        .await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/people/work-locations/{work_location_id}/head",
    tag = "people",
    operation_id = "setWorkLocationHead",
    params(WorkLocationPath),
    request_body = WorkLocationHeadInput,
    responses(
        (status = 200, description = "The work location with its manager (approval step BRANCH_MANAGER, T-0236); version + 1 when something changed. Needs people.employee.write for the whole company. 404 unknown location; 409 `expected_version` STALE_VERSION; 400 `employee_id` NOT_FOUND (also another company's employee) / INACTIVE, `since` IN_THE_FUTURE / BEFORE_HIRE_DATE / NOT_ALLOWED. Audited.", body = WorkLocation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_work_location_head(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<WorkLocationPath>,
    ApiJson(input): ApiJson<WorkLocationHeadInput>,
) -> Result<ApiJson<WorkLocation>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::work_locations::set_head(
            &ctx(&state, &caller),
            &meta,
            path.work_location_id,
            &input,
        )
        .await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct WorkLocationVersionQuery {
    /// The `version` of the location you read.
    pub expected_version: i32,
}

#[utoipa::path(
    put,
    path = "/v1/people/work-locations/{work_location_id}/fence",
    tag = "people",
    operation_id = "setWorkLocationFence",
    params(WorkLocationPath),
    request_body = WorkLocationFenceInput,
    responses(
        (status = 200, description = "The work location with its geofence for self check-in / check-out (T-0242); version + 1 when something changed; new punches only. Needs people.employee.write for the whole company. 404 unknown location; 409 `expected_version` STALE_VERSION; 400 `latitude` / `longitude` INVALID_VALUE, `radius_m` OUT_OF_RANGE (50-5000). Audited without coordinates.", body = WorkLocation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_work_location_fence(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<WorkLocationPath>,
    ApiJson(input): ApiJson<WorkLocationFenceInput>,
) -> Result<ApiJson<WorkLocation>, ApiError> {
    let caller = caller(&state, principal);
    let id = path.work_location_id;
    Ok(ApiJson(
        people::fences::set_fence(&ctx(&state, &caller), &meta, id, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/people/work-locations/{work_location_id}/fence",
    tag = "people",
    operation_id = "clearWorkLocationFence",
    params(WorkLocationPath, WorkLocationVersionQuery),
    responses(
        (status = 200, description = "The work location without a geofence: it no longer matches self-punches (T-0242). Needs people.employee.write for the whole company. 404 unknown location; 409 `expected_version` STALE_VERSION. Audited.", body = WorkLocation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn clear_work_location_fence(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<WorkLocationPath>,
    ApiQuery(query): ApiQuery<WorkLocationVersionQuery>,
) -> Result<ApiJson<WorkLocation>, ApiError> {
    let caller = caller(&state, principal);
    let (id, version) = (path.work_location_id, query.expected_version);
    Ok(ApiJson(
        people::fences::clear_fence(&ctx(&state, &caller), &meta, id, version).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/employment-changes",
    tag = "people",
    operation_id = "listEmployeeEmploymentChanges",
    params(EmployeePath),
    responses(
        (status = 200, description = "The present placement and the dated changes, latest date first.", body = EmploymentChangeList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_employee_changes(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<EmploymentChangeList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::employment_changes::list(&ctx(&state, &caller), path.employee_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/{employee_id}/employment-changes",
    tag = "people",
    operation_id = "createEmploymentChange",
    params(EmployeePath),
    request_body = EmploymentChangeInput,
    responses(
        (status = 201, description = "The change: APPLIED (date up to today) or SCHEDULED.", body = EmploymentChange),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_employment_change(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<EmploymentChangeInput>,
) -> Result<(StatusCode, ApiJson<EmploymentChange>), ApiError> {
    let caller = caller(&state, principal);
    let created = people::employment_changes::create(
        &ctx(&state, &caller),
        &meta,
        path.employee_id,
        &input,
        &sheet_dates(),
    )
    .await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/{employee_id}/employment-changes/{change_id}/cancel",
    tag = "people",
    operation_id = "cancelEmploymentChange",
    params(EmploymentChangePath),
    responses(
        (status = 200, description = "The cancelled change.", body = EmploymentChange),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn cancel_employment_change(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmploymentChangePath>,
) -> Result<ApiJson<EmploymentChange>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::employment_changes::cancel(
            &ctx(&state, &caller),
            &meta,
            path.employee_id,
            path.change_id,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/people/employment-changes",
    tag = "people",
    operation_id = "listEmploymentChanges",
    params(EmploymentChangeQuery),
    responses(
        (status = 200, description = "The company's dated changes, earliest date first.", body = EmploymentChangePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_employment_changes(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<EmploymentChangeQuery>,
) -> Result<ApiJson<EmploymentChangePage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::employment_changes::page(&ctx(&state, &caller), query.status, &page).await?,
    ))
}

// --- half-entered people ---------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/people/employee-drafts",
    tag = "people",
    operation_id = "listEmployeeDrafts",
    responses(
        (status = 200, description = "The people your company has not finished entering, last saved first.", body = EmployeeDraftList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_employee_drafts(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<EmployeeDraftList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(people::drafts::list(&ctx(&state, &caller)).await?))
}

#[utoipa::path(
    post,
    path = "/v1/people/employee-drafts",
    tag = "people",
    operation_id = "createEmployeeDraft",
    request_body = EmployeeDraftData,
    responses(
        (status = 201, description = "The saved draft. It is not an employee.", body = EmployeeDraft),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_employee_draft(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<EmployeeDraftData>,
) -> Result<(StatusCode, ApiJson<EmployeeDraft>), ApiError> {
    let caller = caller(&state, principal);
    let draft = people::drafts::create(&ctx(&state, &caller), &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(draft)))
}

#[utoipa::path(
    get,
    path = "/v1/people/employee-drafts/{draft_id}",
    tag = "people",
    operation_id = "getEmployeeDraft",
    params(DraftPath),
    responses(
        (status = 200, description = "The draft with everything entered so far.", body = EmployeeDraft),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_employee_draft(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<DraftPath>,
) -> Result<ApiJson<EmployeeDraft>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::drafts::get(&ctx(&state, &caller), path.draft_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/people/employee-drafts/{draft_id}",
    tag = "people",
    operation_id = "updateEmployeeDraft",
    params(DraftPath),
    request_body = EmployeeDraftUpdate,
    responses(
        (status = 200, description = "The saved draft; its 30 days start again.", body = EmployeeDraft),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_employee_draft(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DraftPath>,
    ApiJson(input): ApiJson<EmployeeDraftUpdate>,
) -> Result<ApiJson<EmployeeDraft>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::drafts::update(&ctx(&state, &caller), &meta, path.draft_id, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/people/employee-drafts/{draft_id}",
    tag = "people",
    operation_id = "deleteEmployeeDraft",
    params(DraftPath),
    responses(
        (status = 204, description = "Deleted for good."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_employee_draft(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DraftPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    people::drafts::discard(&ctx(&state, &caller), &meta, path.draft_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/v1/people/employee-drafts/{draft_id}/finish",
    tag = "people",
    operation_id = "finishEmployeeDraft",
    params(DraftPath),
    request_body = EmployeeDraftFinish,
    responses(
        (status = 201, description = "The new employee; the draft is gone.", body = Employee),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn finish_employee_draft(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DraftPath>,
    ApiJson(input): ApiJson<EmployeeDraftFinish>,
) -> Result<(StatusCode, ApiJson<Employee>), ApiError> {
    let caller = caller(&state, principal);
    let employee =
        people::drafts::finish(&ctx(&state, &caller), &meta, path.draft_id, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(employee)))
}
