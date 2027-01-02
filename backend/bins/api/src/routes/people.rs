//! `/v1/people/*`: employees, org units, positions, identity documents, contracts and employment
//! history (T-0117). Thin HTTP layer: every rule (permission first, validation, encryption, audit
//! in the same transaction) lives in the `people` crate. Every endpoint needs an authenticated
//! caller (401) and `people.employee.read` / `people.employee.write` (403).

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use kernel::{CivilDate, PageRequest};
use people::contracts::ContractType;
use people::contracts::{Contract, ContractInput, ContractList};
use people::directory::{UserLink, UserLinkInput};
use people::documents::{
    ExpiringDocumentPage, IdentityDocument, IdentityDocumentInput, IdentityDocumentList,
};
use people::employee_list::{
    DocumentExpiry, EmployeeCounts, EmployeeListParams, EmployeeSort, EmploymentState,
    ExpiryDocument, PaymentDetails, UserAccount,
};
use people::employees::{
    DeactivateInput, Employee, EmployeeFilter, EmployeeInput, EmployeePage, EmployeeStatus,
};
use people::events::EmploymentEventList;
use people::heads::{OrgUnitHeadInput, OrgUnitWithoutHeadList};
use people::identity_numbers::{
    DocumentNumberRevealed, IdentityNumberRevealInput, IdentityNumberRevealed,
};
use people::org_units::{OrgUnit, OrgUnitInput, OrgUnitList};
use people::pay_change_notices::{PayChangeNotifyInput, PayChangeToldList};
use people::payroll_details::{
    PayrollDetails, PayrollDetailsInput, PayrollNumberRevealInput, PayrollNumberRevealed,
};
use people::positions::{Position, PositionInput, PositionList};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;

pub(super) fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

pub(super) fn ctx<'a>(state: &'a AppState, caller: &'a Caller<'a>) -> people::Ctx<'a> {
    people::Ctx {
        database: &state.database,
        keyring: state.keyring.as_deref(),
        caller,
    }
}

/// Confirmed attendance sheets follow the dates of service (T-0149) and the time zone of a
/// person's days (T-0249 S2, q709-3); open payroll runs follow his nationality and birth date (T-0291).
pub(super) fn sheet_dates() -> payroll::time_locks::RecordFollows {
    payroll::time_locks::RecordFollows {
        dates: attendance::sheet::SheetDates {
            calendar: Arc::new(leave::calendar::LeaveCalendar),
            payroll_locks: Arc::new(payroll::time_locks::LockedMonths),
        },
    }
}

/// Filters and paging of the employee list. Every filter is optional (combined with AND).
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct EmployeeQuery {
    /// Part of a name (Arabic or English) or of the employee code, 1–100 characters. A 10-digit
    /// national ID or iqama number matches that employee exactly.
    pub q: Option<String>,
    /// Only employees of this legal entity.
    pub legal_entity_id: Option<Uuid>,
    /// Only employees of this org unit or any unit below it.
    pub org_unit_id: Option<Uuid>,
    /// Only employees with this status.
    #[param(inline)]
    pub status: Option<EmployeeStatus>,
    /// Only employees with this position.
    pub position_id: Option<Uuid>,
    /// Only employees who report directly to this employee.
    pub manager_id: Option<Uuid>,
    /// Only employees of this work location.
    pub work_location_id: Option<Uuid>,
    /// Only employees of this nationality (ISO 3166-1 alpha-3, e.g. `SAU`).
    pub nationality: Option<String>,
    /// Only employees whose latest contract ends on or after this day (`YYYY-MM-DD`).
    #[param(value_type = Option<String>, format = Date)]
    pub contract_end_from: Option<CivilDate>,
    /// Only employees whose latest contract ends on or before this day (`YYYY-MM-DD`).
    #[param(value_type = Option<String>, format = Date)]
    pub contract_end_to: Option<CivilDate>,
    /// Conditions on the company's own fields (T-0238): a JSON array of `FieldCondition`, at most 10,
    /// all must hold. A PERSONAL field needs `people.personal.read` (403 otherwise).
    pub custom_filters: Option<String>,
    /// Ids of the company's own fields to send as `custom_values` / columns, comma-separated, at most
    /// 20, in this order (T-0238). A PERSONAL field needs `people.personal.read` (403 otherwise).
    pub custom_columns: Option<String>,
    /// Only employees in this state today (T-0239): ACTIVE (at work), NEW (at work, hired in the
    /// last 30 days), PROBATION, NOTICE (last working day set, not yet passed), TERMINATED.
    #[param(inline)]
    pub employment_state: Option<EmploymentState>,
    /// Only employees with a document expired / expiring within `expiry_within_days`.
    #[param(inline)]
    pub document_expiry: Option<DocumentExpiry>,
    /// With `document_expiry`: only this document (contract end, national ID / iqama, passport).
    #[param(inline)]
    pub expiry_document: Option<ExpiryDocument>,
    /// The window of `document_expiry` EXPIRING and of the documents count, 1–365 (default 30).
    #[param(minimum = 1, maximum = 365)]
    pub expiry_within_days: Option<u32>,
    /// Only employees with (PRESENT) / without (MISSING) an IBAN on file.
    #[param(inline)]
    pub payment_details: Option<PaymentDetails>,
    /// Only employees whose latest contract is of this type.
    #[param(inline)]
    pub contract_type: Option<ContractType>,
    /// Only employees hired on or after this day (`YYYY-MM-DD`).
    #[param(value_type = Option<String>, format = Date)]
    pub hire_date_from: Option<CivilDate>,
    /// Only employees hired on or before this day (`YYYY-MM-DD`).
    #[param(value_type = Option<String>, format = Date)]
    pub hire_date_to: Option<CivilDate>,
    /// Only today's members of this employee group (400 `group_id` NOT_FOUND for an unknown one).
    pub group_id: Option<Uuid>,
    /// Only employees linked (LINKED) / not linked (NONE, never signed in) to a user.
    #[param(inline)]
    pub user_account: Option<UserAccount>,
    /// Only employees of this business unit (T-0249).
    pub business_unit_id: Option<Uuid>,
    /// Only employees of this grade (T-0249).
    pub grade_id: Option<Uuid>,
    /// Only employees whose work location is in this area (T-0249 S2).
    pub area_id: Option<Uuid>,
    /// Column codes to fill beyond the list (comma-separated): MOBILE, PERSONAL_EMAIL, BIRTH_DATE need
    /// `people.personal.read`; ID_NUMBER, PASSPORT_NUMBER, LEAVING_REASON need `people.employee.read`
    /// for the whole company (403 otherwise). A page that shows them is audited. Other codes are
    /// accepted and always filled.
    pub columns: Option<String>,
    /// Order by this column code (T-0239): EMPLOYEE_CODE (default), NAME_AR, NAME_EN, STATUS,
    /// ORG_UNIT, POSITION, MANAGER, WORK_LOCATION, BUSINESS_UNIT, GRADE (the company's ladder), AREA,
    /// NATIONALITY, GENDER, CONTRACT_TYPE, WORK_EMAIL,
    /// HIRE_DATE, END_DATE, CONTRACT_END, PROBATION_END, ID_EXPIRY, PASSPORT_EXPIRY (400 `sort`
    /// INVALID_VALUE otherwise). Empty values last; ties by employee code. A cursor belongs to its
    /// order (400 `cursor` INVALID_VALUE after a change of order).
    pub sort: Option<String>,
    /// With `sort`: largest first.
    pub descending: Option<bool>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

impl EmployeeQuery {
    /// The list filter (and the page) these parameters name.
    fn filter(self) -> Result<(EmployeeFilter, PageRequest), ApiError> {
        let page = PageRequest::new(self.limit, self.cursor)?;
        let params = EmployeeListParams {
            q: self.q,
            legal_entity_id: self.legal_entity_id,
            org_unit_id: self.org_unit_id,
            status: self.status,
            position_id: self.position_id,
            manager_id: self.manager_id,
            work_location_id: self.work_location_id,
            nationality: self.nationality,
            contract_end_from: self.contract_end_from,
            contract_end_to: self.contract_end_to,
            employment_state: self.employment_state,
            document_expiry: self.document_expiry,
            expiry_document: self.expiry_document,
            expiry_within_days: self.expiry_within_days,
            payment_details: self.payment_details,
            contract_type: self.contract_type,
            hire_date_from: self.hire_date_from,
            hire_date_to: self.hire_date_to,
            group_id: self.group_id,
            user_account: self.user_account,
            custom_filters: self.custom_filters,
            custom_columns: self.custom_columns,
            business_unit_id: self.business_unit_id,
            grade_id: self.grade_id,
            area_id: self.area_id,
        };
        let mut filter = params.into_filter(self.columns.as_deref())?;
        filter.sort = EmployeeSort::parse(
            "sort",
            self.sort.as_deref(),
            self.descending.unwrap_or(false),
        )?;
        Ok((filter, page))
    }
}

/// Filter of the org unit list.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct OrgUnitQuery {
    /// Only the units where this legal entity has employees (also former ones) and the units above
    /// them. `active_employee_count` still counts the whole unit. Empty for an unknown entity.
    pub legal_entity_id: Option<Uuid>,
}

/// Window and paging of the expiry list.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ExpiringQuery {
    /// Documents expiring within this many days from today (1–365, default 60); already expired
    /// documents are always included.
    #[param(minimum = 1, maximum = 365)]
    pub within_days: Option<u32>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct EmployeePath {
    pub employee_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct EmploymentEventPath {
    pub employee_id: Uuid,
    pub event_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct DocumentPath {
    pub employee_id: Uuid,
    pub document_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ContractPath {
    pub employee_id: Uuid,
    pub contract_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct OrgUnitPath {
    pub org_unit_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PositionPath {
    pub position_id: Uuid,
}

// --- employees ------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/people/employees",
    tag = "people",
    operation_id = "listEmployees",
    params(EmployeeQuery),
    responses(
        (status = 200, description = "A page of employees, by employee code or by `sort`. Needs people.employee.read at any scope: a reader of some employees gets only those (`limited`). Columns asked for with `columns` need their right (403).", body = EmployeePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_employees(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<EmployeeQuery>,
) -> Result<ApiJson<EmployeePage>, ApiError> {
    let (filter, page) = query.filter()?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::employees::list_audited(&ctx(&state, &caller), &meta, &filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/counts",
    tag = "people",
    operation_id = "countEmployees",
    params(EmployeeQuery),
    responses(
        (status = 200, description = "How many employees each quick filter finds today (all, active, new, probation, notice, terminated, documents due, active without a user = never signed in) among those the other filters find. `limit`, `cursor`, `columns`, `sort` and `descending` are ignored. Needs people.employee.read at any scope; counts only the employees the reader may read (`limited`).", body = EmployeeCounts),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn count_employees(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<EmployeeQuery>,
) -> Result<ApiJson<EmployeeCounts>, ApiError> {
    let (filter, _) = query.filter()?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::employees::counts(&ctx(&state, &caller), &filter).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees",
    tag = "people",
    operation_id = "createEmployee",
    request_body = EmployeeInput,
    responses(
        (status = 201, description = "The created employee.", body = Employee),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_employee(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<EmployeeInput>,
) -> Result<(StatusCode, ApiJson<Employee>), ApiError> {
    let caller = caller(&state, principal);
    let employee = people::employees::create(&ctx(&state, &caller), &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(employee)))
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}",
    tag = "people",
    operation_id = "getEmployee",
    params(EmployeePath),
    responses(
        (status = 200, description = "The employee.", body = Employee),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_employee(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<Employee>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::employees::get(&ctx(&state, &caller), path.employee_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/people/employees/{employee_id}",
    tag = "people",
    operation_id = "updateEmployee",
    params(EmployeePath),
    request_body = EmployeeInput,
    responses(
        (status = 200, description = "The updated employee. Another nationality, or another birth date of a Saudi, marks the calculated payroll runs that pay him (T-0291): 409 `month` PAYROLL_BUSY while one of them is being worked on.", body = Employee),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_employee(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<EmployeeInput>,
) -> Result<ApiJson<Employee>, ApiError> {
    let caller = caller(&state, principal);
    let employee = people::employees::update(
        &ctx(&state, &caller),
        &meta,
        path.employee_id,
        &input,
        &sheet_dates(),
    )
    .await?;
    Ok(ApiJson(employee))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/{employee_id}/deactivate",
    tag = "people",
    operation_id = "deactivateEmployee",
    params(EmployeePath),
    request_body = DeactivateInput,
    responses(
        (status = 200, description = "The deactivated employee.", body = Employee),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn deactivate_employee(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<DeactivateInput>,
) -> Result<ApiJson<Employee>, ApiError> {
    let caller = caller(&state, principal);
    let employee = people::employees::deactivate(
        &ctx(&state, &caller),
        &meta,
        path.employee_id,
        &input,
        &sheet_dates(),
    )
    .await?;
    Ok(ApiJson(employee))
}

#[utoipa::path(
    put,
    path = "/v1/people/employees/{employee_id}/user-link",
    tag = "people",
    operation_id = "linkEmployeeUser",
    params(EmployeePath),
    request_body = UserLinkInput,
    responses(
        (status = 200, description = "The employee's own user in this company (null = none).", body = UserLink),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn link_employee_user(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<UserLinkInput>,
) -> Result<ApiJson<UserLink>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::directory::link_user(&ctx(&state, &caller), &meta, path.employee_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/events",
    tag = "people",
    operation_id = "listEmploymentEvents",
    params(EmployeePath),
    responses(
        (status = 200, description = "The employment history, newest first. The recurring allowances of a salary change (fields `allowance:<code>`) are left out without payroll.run.read.", body = EmploymentEventList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_employment_events(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<EmploymentEventList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::events::list(&ctx(&state, &caller), path.employee_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/{employee_id}/events/{event_id}/notify",
    tag = "people",
    operation_id = "notifySalaryChange",
    params(EmploymentEventPath),
    request_body = PayChangeNotifyInput,
    responses(
        (status = 200, description = "What came of telling each of them, by employee code.", body = PayChangeToldList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn notify_salary_change(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmploymentEventPath>,
    ApiJson(input): ApiJson<PayChangeNotifyInput>,
) -> Result<ApiJson<PayChangeToldList>, ApiError> {
    let caller = caller(&state, principal);
    let line = (path.employee_id, path.event_id);
    Ok(ApiJson(
        people::pay_change_notices::notify(&ctx(&state, &caller), &meta, line, &input).await?,
    ))
}

// --- identity documents ---------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/documents",
    tag = "people",
    operation_id = "listIdentityDocuments",
    params(EmployeePath),
    responses(
        (status = 200, description = "The employee's identity documents, soonest expiry first.", body = IdentityDocumentList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_documents(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<IdentityDocumentList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::documents::list(&ctx(&state, &caller), path.employee_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/{employee_id}/documents",
    tag = "people",
    operation_id = "createIdentityDocument",
    params(EmployeePath),
    request_body = IdentityDocumentInput,
    responses(
        (status = 201, description = "The created identity document.", body = IdentityDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_document(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<IdentityDocumentInput>,
) -> Result<(StatusCode, ApiJson<IdentityDocument>), ApiError> {
    let caller = caller(&state, principal);
    let document =
        people::documents::create(&ctx(&state, &caller), &meta, path.employee_id, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(document)))
}

#[utoipa::path(
    put,
    path = "/v1/people/employees/{employee_id}/documents/{document_id}",
    tag = "people",
    operation_id = "updateIdentityDocument",
    params(DocumentPath),
    request_body = IdentityDocumentInput,
    responses(
        (status = 200, description = "The updated identity document.", body = IdentityDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_document(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DocumentPath>,
    ApiJson(input): ApiJson<IdentityDocumentInput>,
) -> Result<ApiJson<IdentityDocument>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::documents::update(
            &ctx(&state, &caller),
            &meta,
            path.employee_id,
            path.document_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/people/employees/{employee_id}/documents/{document_id}",
    tag = "people",
    operation_id = "deleteIdentityDocument",
    params(DocumentPath),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_document(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DocumentPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    people::documents::delete(
        &ctx(&state, &caller),
        &meta,
        path.employee_id,
        path.document_id,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/people/documents/expiring",
    tag = "people",
    operation_id = "listExpiringDocuments",
    params(ExpiringQuery),
    responses(
        (status = 200, description = "Documents of active employees expiring soon or expired, soonest first.", body = ExpiringDocumentPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_expiring_documents(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ExpiringQuery>,
) -> Result<ApiJson<ExpiringDocumentPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::documents::expiring(&ctx(&state, &caller), query.within_days, &page).await?,
    ))
}

// --- contracts ------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/contracts",
    tag = "people",
    operation_id = "listContracts",
    params(EmployeePath),
    responses(
        (status = 200, description = "The employee's contracts, newest start first.", body = ContractList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_contracts(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<ApiJson<ContractList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::contracts::list(&ctx(&state, &caller), path.employee_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/{employee_id}/contracts",
    tag = "people",
    operation_id = "createContract",
    params(EmployeePath),
    request_body = ContractInput,
    responses(
        (status = 201, description = "The created contract.", body = Contract),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_contract(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<ContractInput>,
) -> Result<(StatusCode, ApiJson<Contract>), ApiError> {
    let caller = caller(&state, principal);
    let contract =
        people::contracts::create(&ctx(&state, &caller), &meta, path.employee_id, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(contract)))
}

#[utoipa::path(
    put,
    path = "/v1/people/employees/{employee_id}/contracts/{contract_id}",
    tag = "people",
    operation_id = "updateContract",
    params(ContractPath),
    request_body = ContractInput,
    responses(
        (status = 200, description = "The updated contract. 409 `basic_salary`, `housing_allowance` or `other_allowances` PAY_CHANGED_FROM_DATE when the pay changes from a date (`pay_is_dated`) and another amount is sent; the amounts sent back unchanged keep it. 409 `housing_allowance` ITEM_OFF for a housing amount while the company switched housing off.", body = Contract),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_contract(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ContractPath>,
    ApiJson(input): ApiJson<ContractInput>,
) -> Result<ApiJson<Contract>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::contracts::update(
            &ctx(&state, &caller),
            &meta,
            path.employee_id,
            path.contract_id,
            &input,
        )
        .await?,
    ))
}

// --- payroll details (T-0244 S8) ------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/payroll-details",
    tag = "people",
    operation_id = "getEmployeePayrollDetails",
    params(EmployeePath),
    responses(
        (status = 200, description = "Where the employee's salary is paid (bank account in the Kingdom = the IBAN of the employee record, payroll card, account at a bank outside the Kingdom, or cash) with the account numbers MASKED (last 4 characters; POST …/payroll-details/reveal shows one whole), and his GOSI facts (contribution periods before 2024-07-03, the wage registered at GOSI per part and in total, and since T-0291 whether he is registered, his number there masked, since when, and his case). Needs people.employee.read; 404 unknown employee. Never cached (Cache-Control: no-store).", body = PayrollDetails),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_employee_payroll_details(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<EmployeePath>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    Ok(no_store(ApiJson(
        people::payroll_details::get(&ctx(&state, &caller), path.employee_id).await?,
    )))
}

#[utoipa::path(
    put,
    path = "/v1/people/employees/{employee_id}/payroll-details",
    tag = "people",
    operation_id = "updateEmployeePayrollDetails",
    params(EmployeePath),
    request_body = PayrollDetailsInput,
    responses(
        (status = 200, description = "The replaced payroll details (numbers masked). Needs people.employee.write. An omitted card number or foreign account is kept while the destination stays its own; null clears it. 400 for a field of another destination (NOT_FOR_DESTINATION), a wrong number, GOSI parts without their pair (BOTH_OR_NONE), a commission without them (WITHOUT_BASIC) or a total that is not their sum (TOTAL_MISMATCH); 409 `salary_destination` CASH_NOT_EXEMPT while the company has not recorded its exemption from paying through a bank. The facts at GOSI (T-0291) stay when they are left out; a change of one, or of `gosi_prior_periods`, needs `gosi_change_reason` (REQUIRED), calculates nothing and marks the calculated open runs that pay him for a month it reaches (`gosi_applies_from`) `needs_recalculation`; a run already sent or approved is not marked: its lock is refused (409 `run` INPUTS_CHANGED) until it is calculated again; 409 `month` PAYROLL_BUSY while one of those runs is being worked on; a locked run never changes. His number at GOSI is masked here as in the read; 400 `gosi_applies_from` NOT_MONTH_START, REQUIRED or TOO_MANY; 409 `gosi_later_facts` LATER_FACTS when facts that begin later are recorded and the save does not say what becomes of them. Audited with the changed field names, and for the facts at GOSI their values and the reason, never the number; a change of where the money goes tells the employee and HR (BANK_ACCOUNT_CHANGED).", body = PayrollDetails),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_employee_payroll_details(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<PayrollDetailsInput>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    Ok(no_store(ApiJson(
        people::payroll_details::update_marking(
            &ctx(&state, &caller),
            &meta,
            path.employee_id,
            &input,
            &payroll::time_locks::LockedMonths,
        )
        .await?,
    )))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/{employee_id}/payroll-details/reveal",
    tag = "people",
    operation_id = "revealEmployeePayrollNumber",
    params(EmployeePath),
    request_body = PayrollNumberRevealInput,
    responses(
        (status = 200, description = "One whole account number of the employee (IBAN, payroll card number, foreign account or his number at GOSI; value null when none is recorded). Needs people.payroll_details.reveal and people.employee.read, both company-wide; 404 unknown employee. Every call is audited (people.employee.payroll_details.reveal: who, whom, which field, never the number). Never cached (Cache-Control: no-store).", body = PayrollNumberRevealed),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn reveal_employee_payroll_number(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<PayrollNumberRevealInput>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    Ok(no_store(ApiJson(
        people::payroll_details::reveal(&ctx(&state, &caller), &meta, path.employee_id, &input)
            .await?,
    )))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/{employee_id}/identity-numbers/reveal",
    tag = "people",
    operation_id = "revealEmployeeIdentityNumber",
    params(EmployeePath),
    request_body = IdentityNumberRevealInput,
    responses(
        (status = 200, description = "One whole identity number of the employee record (national ID, iqama or passport; value null when none is recorded). Every other read shows them masked (last 4). Needs people.payroll_details.reveal and people.employee.read, both company-wide; 404 unknown employee. Every call is audited (people.employee.identity_number.reveal: who, whom, which number, never the number). Never cached (Cache-Control: no-store).", body = IdentityNumberRevealed),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn reveal_employee_identity_number(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<IdentityNumberRevealInput>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    Ok(no_store(ApiJson(
        people::identity_numbers::reveal(&ctx(&state, &caller), &meta, path.employee_id, &input)
            .await?,
    )))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/{employee_id}/documents/{document_id}/reveal",
    tag = "people",
    operation_id = "revealIdentityDocumentNumber",
    params(DocumentPath),
    responses(
        (status = 200, description = "The whole number of one identity document of the employee (every other read shows it masked, last 4). Needs people.payroll_details.reveal and people.employee.read, both company-wide; 404 when the document is not one of his. Every call is audited (people.employee.identity_number.reveal, field DOCUMENT_NUMBER: who, whom, which document, never the number). Never cached (Cache-Control: no-store).", body = DocumentNumberRevealed),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn reveal_identity_document_number(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<DocumentPath>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    Ok(no_store(ApiJson(
        people::identity_numbers::reveal_document(
            &ctx(&state, &caller),
            &meta,
            path.employee_id,
            path.document_id,
        )
        .await?,
    )))
}

// --- my team (T-0140) -----------------------------------------------------------------------------

/// The caller's reporting line.
#[derive(Debug, Serialize, ToSchema)]
pub struct TeamList {
    /// By employee code.
    pub items: Vec<kernel::EmployeeRef>,
}

/// The caller's own reporting line (UAT L7): names for a manager's team views without
/// `people.employee.read`. Nobody outside the line is ever returned; the only check is the
/// self-service permission every default role holds (`selfservice.summary.read`), so a member
/// without a usable role is refused like on `/v1/me/*`.
#[utoipa::path(
    get,
    path = "/v1/people/team",
    tag = "people",
    operation_id = "listMyTeam",
    responses(
        (status = 200, description = "The caller's team.", body = TeamList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_my_team(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<TeamList>, ApiError> {
    let mut tx = state
        .database
        .begin_tenant(&principal.tenant)
        .await
        .map_err(kernel::AppError::from)?;
    caller(&state, principal)
        .grants(&mut tx, selfservice::SUMMARY_READ)
        .await?;
    let items = people::insights::my_team(&mut tx, &principal).await?;
    tx.commit().await.map_err(kernel::AppError::from)?;
    Ok(ApiJson(TeamList { items }))
}

// --- org units ------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/people/org-units",
    tag = "people",
    operation_id = "listOrgUnits",
    params(OrgUnitQuery),
    responses(
        (status = 200, description = "Every org unit (flat; build the tree from parent_id).", body = OrgUnitList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_org_units(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<OrgUnitQuery>,
) -> Result<ApiJson<OrgUnitList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::org_units::list_of(&ctx(&state, &caller), query.legal_entity_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/org-units",
    tag = "people",
    operation_id = "createOrgUnit",
    request_body = OrgUnitInput,
    responses(
        (status = 201, description = "The created org unit.", body = OrgUnit),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_org_unit(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<OrgUnitInput>,
) -> Result<(StatusCode, ApiJson<OrgUnit>), ApiError> {
    let caller = caller(&state, principal);
    let unit = people::org_units::create(&ctx(&state, &caller), &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(unit)))
}

#[utoipa::path(
    get,
    path = "/v1/people/org-units/{org_unit_id}",
    tag = "people",
    operation_id = "getOrgUnit",
    params(OrgUnitPath),
    responses(
        (status = 200, description = "The org unit.", body = OrgUnit),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_org_unit(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<OrgUnitPath>,
) -> Result<ApiJson<OrgUnit>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::org_units::get(&ctx(&state, &caller), path.org_unit_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/people/org-units/{org_unit_id}",
    tag = "people",
    operation_id = "updateOrgUnit",
    params(OrgUnitPath),
    request_body = OrgUnitInput,
    responses(
        (status = 200, description = "The updated org unit.", body = OrgUnit),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_org_unit(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<OrgUnitPath>,
    ApiJson(input): ApiJson<OrgUnitInput>,
) -> Result<ApiJson<OrgUnit>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::org_units::update(&ctx(&state, &caller), &meta, path.org_unit_id, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/people/org-units/{org_unit_id}",
    tag = "people",
    operation_id = "deleteOrgUnit",
    params(OrgUnitPath),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_org_unit(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<OrgUnitPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    people::org_units::delete(&ctx(&state, &caller), &meta, path.org_unit_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/people/org-units/without-head",
    tag = "people",
    operation_id = "listOrgUnitsWithoutHead",
    responses(
        (status = 200, description = "The units whose own head cannot approve (T-0171).", body = OrgUnitWithoutHeadList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_org_units_without_head(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<OrgUnitWithoutHeadList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::heads::without_head(&ctx(&state, &caller)).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/people/org-units/{org_unit_id}/head",
    tag = "people",
    operation_id = "setOrgUnitHead",
    params(OrgUnitPath),
    request_body = OrgUnitHeadInput,
    responses(
        (status = 200, description = "The org unit with its head.", body = OrgUnit),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_org_unit_head(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<OrgUnitPath>,
    ApiJson(input): ApiJson<OrgUnitHeadInput>,
) -> Result<ApiJson<OrgUnit>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::heads::set(&ctx(&state, &caller), &meta, path.org_unit_id, &input).await?,
    ))
}

// --- positions ------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/people/positions",
    tag = "people",
    operation_id = "listPositions",
    responses(
        (status = 200, description = "Every position, by English title.", body = PositionList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_positions(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<PositionList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::positions::list(&ctx(&state, &caller)).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/positions",
    tag = "people",
    operation_id = "createPosition",
    request_body = PositionInput,
    responses(
        (status = 201, description = "The created position.", body = Position),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_position(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<PositionInput>,
) -> Result<(StatusCode, ApiJson<Position>), ApiError> {
    let caller = caller(&state, principal);
    let position = people::positions::create(&ctx(&state, &caller), &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(position)))
}

#[utoipa::path(
    get,
    path = "/v1/people/positions/{position_id}",
    tag = "people",
    operation_id = "getPosition",
    params(PositionPath),
    responses(
        (status = 200, description = "The position.", body = Position),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_position(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PositionPath>,
) -> Result<ApiJson<Position>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::positions::get(&ctx(&state, &caller), path.position_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/people/positions/{position_id}",
    tag = "people",
    operation_id = "updatePosition",
    params(PositionPath),
    request_body = PositionInput,
    responses(
        (status = 200, description = "The updated position.", body = Position),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_position(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PositionPath>,
    ApiJson(input): ApiJson<PositionInput>,
) -> Result<ApiJson<Position>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::positions::update(&ctx(&state, &caller), &meta, path.position_id, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/people/positions/{position_id}",
    tag = "people",
    operation_id = "deletePosition",
    params(PositionPath),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_position(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PositionPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    people::positions::delete(&ctx(&state, &caller), &meta, path.position_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Personal data (account numbers): never kept by a browser or proxy cache (s788-2).
fn no_store(answer: impl IntoResponse) -> Response {
    (
        [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))],
        answer,
    )
        .into_response()
}
