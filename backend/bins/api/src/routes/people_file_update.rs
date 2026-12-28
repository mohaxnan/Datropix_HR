//! T-0151 slice 1: many employee files completed from one Excel file (`people::file_update`). HTTP only: the
//! right is checked before the body is read, the body is read with the files module's limit and timeout
//! (`files::receive`), every rule is in the module. The file is never kept.

use axum::body::Body;
use axum::extract::State;
use axum::response::Response;
use kernel::CivilDate;
use people::contracts::ContractType;
use people::employee_list::{
    DocumentExpiry, EmployeeListParams, EmploymentState, ExpiryDocument, PaymentDetails,
    UserAccount,
};
use people::employees::EmployeeStatus;
use people::file_update::{self, FileUpdateExport, FileUpdateResult};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::AppState;
use crate::routes::files::{FileContent, receive};
use crate::routes::people::{caller, ctx, sheet_dates};
use crate::routes::reports::{XlsxWorkbook, xlsx_attachment};

/// The filters of the employee list (the same as `listEmployees`), the columns of the file and its switch.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct EmployeeFileUpdateExportQuery {
    pub q: Option<String>,
    pub legal_entity_id: Option<Uuid>,
    pub org_unit_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<EmployeeStatus>,
    pub position_id: Option<Uuid>,
    pub manager_id: Option<Uuid>,
    pub work_location_id: Option<Uuid>,
    pub nationality: Option<String>,
    #[param(value_type = Option<String>, format = Date)]
    pub contract_end_from: Option<CivilDate>,
    #[param(value_type = Option<String>, format = Date)]
    pub contract_end_to: Option<CivilDate>,
    /// Codes of `FileUpdateColumn` separated by commas (the file keeps its own order); none = every column the
    /// caller may see. WORK_EMAIL, WORK_PHONE, WORK_PHONE_EXTENSION come with the list; MOBILE, PERSONAL_EMAIL,
    /// the ADDRESS_ and EMERGENCY_ columns need `people.personal.read`; IBAN, SALARY_DESTINATION,
    /// PAYROLL_CARD_NUMBER and the FOREIGN_ columns need `people.employee.read` for the whole company (403,
    /// `columns.<CODE>` NOT_ALLOWED per refused column; 400 `columns` INVALID_VALUE for an unknown or repeated
    /// code).
    pub columns: Option<String>,
    /// True: only employees whose file lacks a value in one of the columns (an account number counts only for
    /// the way the employee is paid; an extension never counts).
    pub lacking_only: Option<bool>,
    /// Conditions on the company's own fields, as in `listEmployees`.
    pub custom_filters: Option<String>,
    #[param(inline)]
    pub employment_state: Option<EmploymentState>,
    #[param(inline)]
    pub document_expiry: Option<DocumentExpiry>,
    #[param(inline)]
    pub expiry_document: Option<ExpiryDocument>,
    #[param(minimum = 1, maximum = 365)]
    pub expiry_within_days: Option<u32>,
    #[param(inline)]
    pub payment_details: Option<PaymentDetails>,
    #[param(inline)]
    pub contract_type: Option<ContractType>,
    #[param(value_type = Option<String>, format = Date)]
    pub hire_date_from: Option<CivilDate>,
    #[param(value_type = Option<String>, format = Date)]
    pub hire_date_to: Option<CivilDate>,
    pub group_id: Option<Uuid>,
    #[param(inline)]
    pub user_account: Option<UserAccount>,
    pub business_unit_id: Option<Uuid>,
    pub grade_id: Option<Uuid>,
    pub area_id: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/file-update/export",
    tag = "people",
    operation_id = "exportEmployeeFileUpdate",
    params(EmployeeFileUpdateExportQuery),
    responses(
        (status = 200, description = "An Excel file to fill in and send back: one row per employee the filters find among those the caller reads in the list, with the employee number (the key), the name (read only), the present values of the columns and a stamp of the row (attachment, not cached). Account numbers are masked (last 4 characters): a file never reveals one. Needs people.employee.read at any scope. 400 `file` TOO_MANY_ROWS above 1000 employees (narrow the filters), or above 10000 before `lacking_only` narrows them. Audited (columns and count).", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_employee_file_update(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<EmployeeFileUpdateExportQuery>,
) -> Result<Response, ApiError> {
    let options = FileUpdateExport {
        columns: file_update::parse_columns("columns", query.columns.as_deref())?,
        lacking_only: query.lacking_only.unwrap_or(false),
    };
    let filter = EmployeeListParams {
        q: query.q,
        legal_entity_id: query.legal_entity_id,
        org_unit_id: query.org_unit_id,
        status: query.status,
        position_id: query.position_id,
        manager_id: query.manager_id,
        work_location_id: query.work_location_id,
        nationality: query.nationality,
        contract_end_from: query.contract_end_from,
        contract_end_to: query.contract_end_to,
        employment_state: query.employment_state,
        document_expiry: query.document_expiry,
        expiry_document: query.expiry_document,
        expiry_within_days: query.expiry_within_days,
        payment_details: query.payment_details,
        contract_type: query.contract_type,
        hire_date_from: query.hire_date_from,
        hire_date_to: query.hire_date_to,
        group_id: query.group_id,
        user_account: query.user_account,
        custom_filters: query.custom_filters,
        custom_columns: None,
        business_unit_id: query.business_unit_id,
        grade_id: query.grade_id,
        area_id: query.area_id,
    }
    .into_filter(None)?;
    let caller = caller(&state, principal);
    let file = file_update::export(&ctx(&state, &caller), &meta, &filter, &options).await?;
    xlsx_attachment(&file.file_name, file.bytes)
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/file-update/check",
    tag = "people",
    operation_id = "checkEmployeeFileUpdate",
    request_body(content = FileContent, content_type = "application/octet-stream"),
    responses(
        (status = 200, description = "What the filled file would change, row by row: old and new value per column (account numbers masked; `sensitive` marks a change of where the salary is paid), and the rejected rows with their problems. Nothing is saved. An empty cell leaves the value as it is; a cell with exactly `-` clears it; a masked number left as exported keeps the stored one. A row that asks for a change after the values its export showed were changed is rejected (`row` OUTDATED), never written over. An employee number that is unknown or outside the caller's reach is `employee_code` NOT_FOUND; one that is twice in the file is `row` REPEATED_IN_FILE on each. A cell that asks for a change of a column the caller may not change is NOT_ALLOWED on its field, and so is any filled cell of a column he may not see (the columns are listed in `refused_columns`). Every other problem is the one the single-employee endpoint of the column gives. Needs people.employee.read and one of people.employee.write, people.personal.write (403 before the file is read). The file as a whole: 413 `file` TOO_LARGE; 415 `file` NOT_XLSX (not an .xlsx, whatever its name) or MACROS_NOT_ALLOWED (macros, ActiveX or embedded objects); 400 `file` EMPTY_FILE, TOO_MANY_ROWS (more than 1000 rows), MISSING_COLUMNS (`employee_code`, `stamp`, or `columns` when no column to update is there) or REPEATED_COLUMNS. Audited (columns and counts).", body = FileUpdateResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn check_employee_file_update(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    body: Body,
) -> Result<ApiJson<FileUpdateResult>, ApiError> {
    let caller = caller(&state, principal);
    let ctx = ctx(&state, &caller);
    file_update::begin(&ctx).await?;
    let file = receive(body, file_update::max_file(), file_update::too_large).await?;
    Ok(ApiJson(
        file_update::check(&ctx, &meta, file, &sheet_dates()).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/file-update/commit",
    tag = "people",
    operation_id = "commitEmployeeFileUpdate",
    request_body(content = FileContent, content_type = "application/octet-stream"),
    responses(
        (status = 200, description = "The same file as checkEmployeeFileUpdate, saved: every CHANGED row is written through the single-employee endpoint of its columns (their checks, audit rows and notices), all rows in one transaction: everything of the good rows is saved, or nothing when the request fails. A rejected row saves nothing of itself; downloadRejectedEmployeeFileUpdateRows gives those rows as a file. The same rights, rules and refusals as the check. Audited once for the file (columns, counts and the ids of the changed employees).", body = FileUpdateResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn commit_employee_file_update(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    body: Body,
) -> Result<ApiJson<FileUpdateResult>, ApiError> {
    let caller = caller(&state, principal);
    let ctx = ctx(&state, &caller);
    file_update::begin(&ctx).await?;
    let file = receive(body, file_update::max_file(), file_update::too_large).await?;
    Ok(ApiJson(
        file_update::commit(&ctx, &meta, file, &sheet_dates()).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/file-update/rejected",
    tag = "people",
    operation_id = "downloadRejectedEmployeeFileUpdateRows",
    request_body(content = FileContent, content_type = "application/octet-stream"),
    responses(
        (status = 200, description = "The rejected rows of this file as an Excel file, as typed, each with its reason in Arabic as the last column (attachment, not cached). The same check as checkEmployeeFileUpdate, so after a commit of the same file these are the rows it did not save. Nothing is saved and no stored value is shown. The same rights and refusals of the file as a whole.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_rejected_employee_file_update_rows(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    body: Body,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let ctx = ctx(&state, &caller);
    file_update::begin(&ctx).await?;
    let file = receive(body, file_update::max_file(), file_update::too_large).await?;
    let rejected = file_update::rejected(&ctx, &meta, file, &sheet_dates()).await?;
    xlsx_attachment(&rejected.file_name, rejected.bytes)
}
