//! `/v1/reports/*`: the standard HR reports (T-0129). Thin HTTP layer: the permission checks
//! (`reports.<report>.read`, plus the module's read permission for payroll / EOS / loans /
//! discipline), the caller's scope, every calculation and the export audit live in the `reports`
//! crate. Every report is served as JSON and as an Excel workbook (`…/xlsx`, attachment, not
//! cached). Every endpoint needs an authenticated caller.

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use kernel::{CivilDate, SystemClock};
use people::contracts::ContractType;
use people::employee_list::{
    DocumentExpiry, EmployeeListParams, EmployeeSort, EmploymentState, ExpiryDocument,
    PaymentDetails, UserAccount,
};
use people::employees::{EmployeeFilter, EmployeeStatus};
use reports::attendance::AttendanceReport;
use reports::discipline::DisciplineReport;
use reports::documents::ExpiringDocumentsReport;
use reports::eos::EosLiabilityReport;
use reports::handover::HandoverInput;
use reports::headcount::HeadcountReport;
use reports::leave::LeaveReport;
use reports::loans::LoansReport;
use reports::payroll::PayrollReport;
use reports::person_summary::PersonSummaryInput;
use reports::{ReportCatalog, ReportFile, ReportFilter, Reports, XLSX_CONTENT_TYPE};
use serde::Deserialize;
use utoipa::openapi::RefOr;
use utoipa::openapi::schema::{KnownFormat, ObjectBuilder, Schema, SchemaFormat, Type};
use utoipa::{IntoParams, PartialSchema, ToSchema};
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::letters::PdfDocument;
use crate::routes::people::EmployeePath;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

fn module(state: &AppState) -> Reports {
    Reports::new(state.database.clone(), Arc::new(SystemClock))
}

/// An Excel workbook (binary). Documentation type only: the handler writes the bytes itself.
#[derive(Debug)]
pub struct XlsxWorkbook;

impl PartialSchema for XlsxWorkbook {
    fn schema() -> RefOr<Schema> {
        ObjectBuilder::new()
            .schema_type(Type::String)
            .format(Some(SchemaFormat::KnownFormat(KnownFormat::Binary)))
            .description(Some(
                "An Excel workbook (.xlsx): Arabic headers, right-to-left sheets, number and date cells.",
            ))
            .into()
    }
}
impl ToSchema for XlsxWorkbook {}

fn xlsx(file: ReportFile) -> Result<Response, ApiError> {
    attachment(file, XLSX_CONTENT_TYPE)
}

/// A report file as an attachment, never cached.
pub(crate) fn attachment(
    file: ReportFile,
    content_type: &'static str,
) -> Result<Response, ApiError> {
    download(&file.file_name, file.bytes, content_type)
}

/// An Excel workbook of another module as an attachment, never cached.
pub(super) fn xlsx_attachment(file_name: &str, bytes: Vec<u8>) -> Result<Response, ApiError> {
    download(file_name, bytes, XLSX_CONTENT_TYPE)
}

fn download(
    file_name: &str,
    bytes: Vec<u8>,
    content_type: &'static str,
) -> Result<Response, ApiError> {
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{file_name}\""))
        .map_err(|_| ApiError(kernel::AppError::internal()))?;
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        bytes,
    )
        .into_response())
}

/// The filters of the employee list (the same as `listEmployees`) and the columns of the file.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct EmployeeExportQuery {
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
    /// Column codes separated by commas, in the order of the file (all 31 codes of the list's
    /// registry, `people::employee_list::EmployeeColumn`). MOBILE, PERSONAL_EMAIL, BIRTH_DATE need
    /// `people.personal.read`; ID_NUMBER, PASSPORT_NUMBER, LEAVING_REASON need `people.employee.read`
    /// for the whole company (403, `columns.<CODE>` NOT_ALLOWED per refused column).
    pub columns: Option<String>,
    /// Conditions on the company's own fields (T-0238): a JSON array of `FieldCondition`, at most 10,
    /// all must hold. A PERSONAL field needs `people.personal.read` (403 otherwise).
    pub custom_filters: Option<String>,
    /// Ids of the company's own fields to send as `custom_values` / columns, comma-separated, at most
    /// 20, in this order (T-0238). A PERSONAL field needs `people.personal.read` (403 otherwise).
    pub custom_columns: Option<String>,
    // T-0239: the list's filters (see `listEmployees`).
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
    /// T-0249: only employees of this business unit.
    pub business_unit_id: Option<Uuid>,
    /// T-0249: only employees of this grade.
    pub grade_id: Option<Uuid>,
    /// T-0249 S2: only employees whose work location is in this area.
    pub area_id: Option<Uuid>,
    /// The order of the rows, as `sort` of `listEmployees` (default: by employee code).
    pub sort: Option<String>,
    /// With `sort`: largest first.
    pub descending: Option<bool>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct HeadcountQuery {
    /// Count the employees employed on this day (`YYYY-MM-DD`); default today (Saudi time).
    #[param(value_type = Option<String>, format = Date)]
    pub as_of: Option<CivilDate>,
    /// Start of the hires / leavers period; default the first day of the month 11 months before `as_of`.
    #[param(value_type = Option<String>, format = Date)]
    pub from: Option<CivilDate>,
    /// End of the period (at most 731 days after `from`); default `as_of`.
    #[param(value_type = Option<String>, format = Date)]
    pub to: Option<CivilDate>,
    pub legal_entity_id: Option<Uuid>,
    /// A department: the org unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
}

impl From<HeadcountQuery> for ReportFilter {
    fn from(q: HeadcountQuery) -> Self {
        ReportFilter {
            as_of: q.as_of,
            from: q.from,
            to: q.to,
            legal_entity_id: q.legal_entity_id,
            org_unit_id: q.org_unit_id,
            ..ReportFilter::default()
        }
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PeriodQuery {
    /// Start of the period (`YYYY-MM-DD`); see the operation for the default.
    #[param(value_type = Option<String>, format = Date)]
    pub from: Option<CivilDate>,
    /// End of the period; see the operation for the default and the longest period.
    #[param(value_type = Option<String>, format = Date)]
    pub to: Option<CivilDate>,
    pub legal_entity_id: Option<Uuid>,
    /// A department: the org unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
}

impl From<PeriodQuery> for ReportFilter {
    fn from(q: PeriodQuery) -> Self {
        ReportFilter {
            from: q.from,
            to: q.to,
            legal_entity_id: q.legal_entity_id,
            org_unit_id: q.org_unit_id,
            ..ReportFilter::default()
        }
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct LeaveReportQuery {
    /// The balances are computed for this day (`YYYY-MM-DD`); default today (Saudi time).
    #[param(value_type = Option<String>, format = Date)]
    pub as_of: Option<CivilDate>,
    /// Start of the usage period; default 1 January of the `as_of` year.
    #[param(value_type = Option<String>, format = Date)]
    pub from: Option<CivilDate>,
    /// End of the usage period (at most 366 days); default `as_of`.
    #[param(value_type = Option<String>, format = Date)]
    pub to: Option<CivilDate>,
    pub legal_entity_id: Option<Uuid>,
    /// A department: the org unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
}

impl From<LeaveReportQuery> for ReportFilter {
    fn from(q: LeaveReportQuery) -> Self {
        ReportFilter {
            as_of: q.as_of,
            from: q.from,
            to: q.to,
            legal_entity_id: q.legal_entity_id,
            org_unit_id: q.org_unit_id,
            ..ReportFilter::default()
        }
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayrollReportQuery {
    /// The payroll run (its legal entity and month).
    pub run_id: Uuid,
    /// A department: the org unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
}

impl From<PayrollReportQuery> for ReportFilter {
    fn from(q: PayrollReportQuery) -> Self {
        ReportFilter {
            run_id: Some(q.run_id),
            org_unit_id: q.org_unit_id,
            ..ReportFilter::default()
        }
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct DocumentsReportQuery {
    /// Days ahead, 1–365 (default 90). Expired documents are always included.
    #[param(minimum = 1, maximum = 365)]
    pub within_days: Option<u32>,
    pub legal_entity_id: Option<Uuid>,
    /// A department: the org unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
}

impl From<DocumentsReportQuery> for ReportFilter {
    fn from(q: DocumentsReportQuery) -> Self {
        ReportFilter {
            within_days: q.within_days,
            legal_entity_id: q.legal_entity_id,
            org_unit_id: q.org_unit_id,
            ..ReportFilter::default()
        }
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AsOfQuery {
    /// The liability is computed as if the employment ended on this day (`YYYY-MM-DD`); default today.
    #[param(value_type = Option<String>, format = Date)]
    pub as_of: Option<CivilDate>,
    pub legal_entity_id: Option<Uuid>,
    /// A department: the org unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
}

impl From<AsOfQuery> for ReportFilter {
    fn from(q: AsOfQuery) -> Self {
        ReportFilter {
            as_of: q.as_of,
            legal_entity_id: q.legal_entity_id,
            org_unit_id: q.org_unit_id,
            ..ReportFilter::default()
        }
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ScopeQuery {
    pub legal_entity_id: Option<Uuid>,
    /// A department: the org unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
}

impl From<ScopeQuery> for ReportFilter {
    fn from(q: ScopeQuery) -> Self {
        ReportFilter {
            legal_entity_id: q.legal_entity_id,
            org_unit_id: q.org_unit_id,
            ..ReportFilter::default()
        }
    }
}

#[utoipa::path(
    get,
    path = "/v1/reports",
    tag = "reports",
    operation_id = "listReports",
    responses(
        (status = 200, description = "The reports you may open (the report menu); 403 when you may open none.", body = ReportCatalog),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_reports(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<ReportCatalog>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(reports::catalog(&module(&state), &caller).await?))
}

#[utoipa::path(
    get,
    path = "/v1/reports/headcount",
    tag = "reports",
    operation_id = "getHeadcountReport",
    params(HeadcountQuery),
    responses(
        (status = 200, description = "Employees on `as_of` by legal entity, department, position, nationality group and gender; monthly hires and leavers; the Saudi share (a plain share, not a Nitaqat figure). Needs reports.headcount.read.", body = HeadcountReport),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_headcount_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<HeadcountQuery>,
) -> Result<ApiJson<HeadcountReport>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        reports::headcount::get(&module(&state), &caller, &query.into()).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/employees/{employee_id}/summary/pdf",
    tag = "people",
    operation_id = "createEmployeeSummaryPdf",
    params(EmployeePath),
    request_body = PersonSummaryInput,
    responses(
        (status = 200, description = "The chosen parts of the employee's file as an A4 PDF (attachment, not cached). Audited.", content_type = "application/pdf", body = PdfDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_employee_summary_pdf(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmployeePath>,
    ApiJson(input): ApiJson<PersonSummaryInput>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let ctx = crate::routes::people::ctx(&state, &caller);
    let file = reports::person_summary::pdf(&module(&state), &ctx, &meta, path.employee_id, &input)
        .await?;
    attachment(file, "application/pdf")
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/xlsx",
    tag = "people",
    operation_id = "exportEmployees",
    params(EmployeeExportQuery),
    responses(
        (status = 200, description = "The filtered employee list as an Excel workbook (attachment, not cached). Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_employees(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<EmployeeExportQuery>,
) -> Result<Response, ApiError> {
    let columns = reports::employee_list::parse_columns(query.columns.as_deref())?;
    let filter: EmployeeFilter = EmployeeListParams {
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
        custom_columns: query.custom_columns,
        business_unit_id: query.business_unit_id,
        grade_id: query.grade_id,
        area_id: query.area_id,
    }
    .into_filter(None)?;
    let filter = EmployeeFilter {
        sort: EmployeeSort::parse(
            "sort",
            query.sort.as_deref(),
            query.descending.unwrap_or(false),
        )?,
        ..filter
    };
    let caller = caller(&state, principal);
    let ctx = crate::routes::people::ctx(&state, &caller);
    xlsx(reports::employee_list::export(&module(&state), &ctx, &meta, &filter, &columns).await?)
}

#[utoipa::path(
    get,
    path = "/v1/reports/headcount/xlsx",
    tag = "reports",
    operation_id = "exportHeadcountReport",
    params(HeadcountQuery),
    responses(
        (status = 200, description = "The headcount report as an Excel workbook (attachment, not cached). Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_headcount_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<HeadcountQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    xlsx(reports::headcount::export(&module(&state), &caller, &meta, &query.into()).await?)
}

#[utoipa::path(
    get,
    path = "/v1/reports/attendance",
    tag = "reports",
    operation_id = "getAttendanceReport",
    params(PeriodQuery),
    responses(
        (status = 200, description = "Per employee: late days / minutes, absent days, worked minutes, leave and missing punches of the period (default: the month of yesterday up to yesterday; at most 62 days), computed up to yesterday. Needs reports.attendance.read.", body = AttendanceReport),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_attendance_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PeriodQuery>,
) -> Result<ApiJson<AttendanceReport>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        reports::attendance::get(&module(&state), &caller, &query.into()).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/reports/attendance/xlsx",
    tag = "reports",
    operation_id = "exportAttendanceReport",
    params(PeriodQuery),
    responses(
        (status = 200, description = "The attendance report as an Excel workbook (attachment, not cached). Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_attendance_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<PeriodQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    xlsx(reports::attendance::export(&module(&state), &caller, &meta, &query.into()).await?)
}

#[utoipa::path(
    get,
    path = "/v1/reports/leave",
    tag = "reports",
    operation_id = "getLeaveReport",
    params(LeaveReportQuery),
    responses(
        (status = 200, description = "Per employee and leave type with a balance: the balance on `as_of` and the days of approved requests starting in the period. Needs reports.leave.read.", body = LeaveReport),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_leave_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<LeaveReportQuery>,
) -> Result<ApiJson<LeaveReport>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        reports::leave::get(&module(&state), &caller, &query.into()).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/reports/leave/xlsx",
    tag = "reports",
    operation_id = "exportLeaveReport",
    params(LeaveReportQuery),
    responses(
        (status = 200, description = "The leave report as an Excel workbook (attachment, not cached). Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_leave_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<LeaveReportQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    xlsx(reports::leave::export(&module(&state), &caller, &meta, &query.into()).await?)
}

#[utoipa::path(
    get,
    path = "/v1/reports/payroll",
    tag = "reports",
    operation_id = "getPayrollReport",
    params(PayrollReportQuery),
    responses(
        (status = 200, description = "A run's stored payslips summed: totals, by pay component, GOSI shares, by department and per employee. Needs reports.payroll.read AND payroll.run.read; only payslips of employees in both scopes count. 404 unknown run.", body = PayrollReport),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PayrollReportQuery>,
) -> Result<ApiJson<PayrollReport>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        reports::payroll::get(&module(&state), &caller, &query.into()).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/reports/payroll/xlsx",
    tag = "reports",
    operation_id = "exportPayrollReport",
    params(PayrollReportQuery),
    responses(
        (status = 200, description = "The payroll report as an Excel workbook (attachment, not cached; no IBAN or identity number). Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_payroll_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<PayrollReportQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    xlsx(reports::payroll::export(&module(&state), &caller, &meta, &query.into()).await?)
}

#[utoipa::path(
    post,
    path = "/v1/reports/payroll/handover/pdf",
    tag = "reports",
    operation_id = "createPayrollHandoverPdf",
    request_body = HandoverInput,
    responses(
        (status = 200, description = "The salary handover sheet of an APPROVED or LOCKED run as an A4 PDF (attachment, not cached). Locked = with signature and date; approved = a review copy without them. Never says a salary was paid; no identity number, IBAN or note. Needs reports.payroll.read AND payroll.run.read. 404 unknown run; 409 `status` RUN_NOT_APPROVED; 400 see HandoverInput. Audited.", content_type = "application/pdf", body = PdfDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_payroll_handover_pdf(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<HandoverInput>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let file = reports::handover::pdf(&module(&state), &caller, &meta, &input).await?;
    attachment(file, "application/pdf")
}

#[utoipa::path(
    post,
    path = "/v1/reports/payroll/handover/xlsx",
    tag = "reports",
    operation_id = "createPayrollHandoverXlsx",
    request_body = HandoverInput,
    responses(
        (status = 200, description = "The same people, order and totals as the PDF list as an Excel workbook (attachment, not cached; always Arabic, always the list). Same permissions and refusals. Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_payroll_handover_xlsx(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<HandoverInput>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    xlsx(reports::handover::xlsx(&module(&state), &caller, &meta, &input).await?)
}

#[utoipa::path(
    get,
    path = "/v1/reports/expiring-documents",
    tag = "reports",
    operation_id = "getExpiringDocumentsReport",
    params(DocumentsReportQuery),
    responses(
        (status = 200, description = "Identity documents expiring within the window or expired, and contract / probation ends (up to a year back), of active employees; never a document number. Needs reports.documents.read.", body = ExpiringDocumentsReport),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_expiring_documents_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<DocumentsReportQuery>,
) -> Result<ApiJson<ExpiringDocumentsReport>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        reports::documents::get(&module(&state), &caller, &query.into()).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/reports/expiring-documents/xlsx",
    tag = "reports",
    operation_id = "exportExpiringDocumentsReport",
    params(DocumentsReportQuery),
    responses(
        (status = 200, description = "The expiring documents report as an Excel workbook (attachment, not cached). Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_expiring_documents_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<DocumentsReportQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    xlsx(reports::documents::export(&module(&state), &caller, &meta, &query.into()).await?)
}

#[utoipa::path(
    get,
    path = "/v1/reports/eos-liability",
    tag = "reports",
    operation_id = "getEosLiabilityReport",
    params(AsOfQuery),
    responses(
        (status = 200, description = "Per employee employed on `as_of`: the Art. 84 award (as if the employer ended the contract that day) and the unused annual leave encashment, with the settlement calculation; loans and custody not deducted. Needs reports.eos.read AND eos.settlement.read.", body = EosLiabilityReport),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_eos_liability_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<AsOfQuery>,
) -> Result<ApiJson<EosLiabilityReport>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        reports::eos::get(&module(&state), &caller, &query.into()).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/reports/eos-liability/xlsx",
    tag = "reports",
    operation_id = "exportEosLiabilityReport",
    params(AsOfQuery),
    responses(
        (status = 200, description = "The EOS liability report as an Excel workbook (attachment, not cached). Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_eos_liability_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<AsOfQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    xlsx(reports::eos::export(&module(&state), &caller, &meta, &query.into()).await?)
}

#[utoipa::path(
    get,
    path = "/v1/reports/loans",
    tag = "reports",
    operation_id = "getLoansReport",
    params(ScopeQuery),
    responses(
        (status = 200, description = "Every ACTIVE loan and salary advance with what is repaid and still open. Needs reports.loans.read AND loans.loan.read.", body = LoansReport),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_loans_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ScopeQuery>,
) -> Result<ApiJson<LoansReport>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        reports::loans::get(&module(&state), &caller, &query.into()).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/reports/loans/xlsx",
    tag = "reports",
    operation_id = "exportLoansReport",
    params(ScopeQuery),
    responses(
        (status = 200, description = "The loans report as an Excel workbook (attachment, not cached). Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_loans_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<ScopeQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    xlsx(reports::loans::export(&module(&state), &caller, &meta, &query.into()).await?)
}

#[utoipa::path(
    get,
    path = "/v1/reports/discipline",
    tag = "reports",
    operation_id = "getDisciplineReport",
    params(PeriodQuery),
    responses(
        (status = 200, description = "Violations that occurred in the period (default 1 January up to today; at most 366 days) by status, penalty and type, and per employee, with the approved money penalties; never the investigation text. Needs reports.discipline.read AND discipline.violation.read.", body = DisciplineReport),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_discipline_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PeriodQuery>,
) -> Result<ApiJson<DisciplineReport>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        reports::discipline::get(&module(&state), &caller, &query.into()).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/reports/discipline/xlsx",
    tag = "reports",
    operation_id = "exportDisciplineReport",
    params(PeriodQuery),
    responses(
        (status = 200, description = "The discipline report as an Excel workbook (attachment, not cached). Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_discipline_report(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<PeriodQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    xlsx(reports::discipline::export(&module(&state), &caller, &meta, &query.into()).await?)
}
