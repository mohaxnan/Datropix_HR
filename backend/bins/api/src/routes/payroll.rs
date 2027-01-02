//! `/v1/payroll/*`: pay components, GOSI rates, monthly runs (entries, calculate, review = send for
//! approval, lock), payslips, the comparison with the previous month and the WPS bank file
//! (T-0121). Thin HTTP layer: every rule (permission first, state machine, the approvals request in
//! the same transaction, audit) lives in the `payroll` crate. The approval decision itself goes
//! through `/v1/approvals/requests/{approval_request_id}`. Every endpoint needs an authenticated
//! caller.

use std::sync::Arc;

use access::Caller;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use kernel::{PageRequest, SystemClock};
use payroll::Payroll;
use payroll::columns::RunColumns;
use payroll::company_names::{CompanyEntryName, CompanyEntryNameList, CompanyEntryNamePatch};
use payroll::components::{EmployeePay, PayComponent, PayComponentInput};
use payroll::entry_file_record::{self, EntryFileRefusals};
use payroll::entry_history::PayrollEntryHistory;
use payroll::entry_import::{self, EntryFileCheck, EntryFileSaved};
use payroll::entry_names::EntryNameList;
use payroll::gosi::{GosiRate, GosiRateInput, GosiRateList};
use payroll::history::PayHistory;
use payroll::mudad::MudadCheck;
use payroll::name_join::{EntryNameJoinInput, EntryNameJoinPreview, EntryNamesJoined};
use payroll::payslips::{Payslip, PayslipListing, PayslipPage, PayslipsPdfInput, RunComparison};
use payroll::reopen::{PayrollRunReopenInput, ReopenedPayslipPage};
use payroll::run_operations::{self, RunAction};
use payroll::run_people::{RunPeople, RunPeopleText};
use payroll::run_table::RunTableInput;
use payroll::runs::{
    Accepts, EntryKind, EntryScreen, PayrollRun, PayrollRunInput, PayrollRunPage, RunEntriesInput,
    RunEntry, RunEntryDeletion, RunEntryInput, RunEntryList, RunEntryUpdate, RunFilter, RunStatus,
};
use payroll::summary::RunSummary;
use payroll::wps::{WageType, WpsFile, WpsFileInput};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery, OptionalApiJson};
use crate::routes::AppState;
use crate::routes::files::{FileContent, receive};
use crate::routes::operations::{accepted, queued_key};
use crate::routes::reports::{XlsxWorkbook, xlsx_attachment};

pub(crate) fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

/// The module with the leave calendar and the tenant keyring (bank file).
pub(crate) fn module(state: &AppState) -> Payroll {
    Payroll::new(
        state.database.clone(),
        Arc::new(SystemClock),
        Arc::new(leave::calendar::LeaveCalendar),
        state.keyring.clone(),
    )
    .with_leavers(Arc::new(eos::leavers::KnownLeavers))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PayrollEmployeePath {
    pub employee_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PayComponentPath {
    pub component_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PayrollRunPath {
    pub run_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayrollReviewQuery {
    /// HR looked at who may be paid twice and both payments are right: the mark of that list, `repeats_check` of
    /// the 409 MAY_PAY_TWICE or of `GET …/attendance`. Without it such a run is refused.
    pub accept_repeats: Option<String>,
    /// The people of sheets that are not confirmed are paid without attendance (T-0288): the mark the run was calculated with,
    /// `attendance_accepted.check` of `GET …/attendance`. Without it, or with another one, such a run is refused.
    pub accept_unconfirmed: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayrollCalculateQuery {
    /// Pays the people of sheets that are not confirmed without attendance, so that the run can be sent (T-0288): the mark of exactly
    /// these people, `unconfirmed.check` of `GET …/attendance` or of the 409 ATTENDANCE_NOT_CONFIRMED. Without it the calculation is
    /// the trial it always was, and an earlier yes is taken back.
    pub accept_unconfirmed: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct MudadCheckQuery {
    /// The file to check: WAGES (default) or SETTLEMENTS.
    #[param(inline)]
    pub wage_type: Option<WageType>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PayrollRunEmployeePath {
    pub run_id: Uuid,
    pub employee_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PayrollEntryPath {
    pub run_id: Uuid,
    pub entry_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PayslipPath {
    pub run_id: Uuid,
    pub employee_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayrollRunQuery {
    pub legal_entity_id: Option<Uuid>,
    /// Only the runs of this pay group (T-0250 S1).
    pub pay_group_id: Option<Uuid>,
    /// `YYYY-MM`: only the runs of this month (T-0278). 400 `month` INVALID_FORMAT.
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: Option<String>,
    #[param(inline)]
    pub status: Option<RunStatus>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayslipQuery {
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
    /// true: also `identity` of each person, masked, for a reader who may see it. Such a read is recorded in the audit log.
    pub with_identity: Option<bool>,
    /// true: also `bank` of each person, for a reader who may see it. No number is sent.
    pub with_bank: Option<bool>,
    /// Only this person of the run.
    pub employee_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayHistoryQuery {
    /// Calendar year of the payroll months, 2000–2100; default the newest year with data, else this year (Saudi time).
    #[param(minimum = 2000, maximum = 2100)]
    pub year: Option<i32>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct CompanyEntryNamePath {
    /// `code` of the name.
    pub code: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct EntryNameJoinQuery {
    /// `code` of the name that stays.
    pub into: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct EntryNameQuery {
    /// ADDITION or DEDUCTION; OVERTIME has no names (`kind` NOT_ALLOWED).
    #[param(inline)]
    pub kind: EntryKind,
    /// The letters typed so far (at most 60 characters); spelling variants find the same names. Omit for all.
    pub q: Option<String>,
    /// The pay group of the run: the names in use, the `payment_way` of each and `overtime_ways` are then those of this group. 404 for a group that is unknown, or that the caller has no such role in when his right is that of pay groups. Omit for the company's.
    pub pay_group_id: Option<Uuid>,
}

// --- pay components -------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/payroll/employees/{employee_id}/pay",
    tag = "payroll",
    operation_id = "getEmployeePay",
    params(PayrollEmployeePath),
    responses(
        (status = 200, description = "The employee's contract components in force today and his recurring components.", body = EmployeePay),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_employee_pay(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollEmployeePath>,
) -> Result<ApiJson<EmployeePay>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::components::employee_pay(&module(&state), &caller, path.employee_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/employees/{employee_id}/pay-history",
    tag = "payroll",
    operation_id = "getEmployeePayHistory",
    params(PayrollEmployeePath, PayHistoryQuery),
    responses(
        (status = 200, description = "One employee's payroll months of a year: his one-off entries and his payslip totals, with the total of the LOCKED months. Needs payroll.run.read. 404 unknown employee. A former employee keeps his history; a year without data answers with no months.", body = PayHistory),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_employee_pay_history(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollEmployeePath>,
    ApiQuery(query): ApiQuery<PayHistoryQuery>,
) -> Result<ApiJson<PayHistory>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::history::pay_history(&module(&state), &caller, path.employee_id, query.year)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/employees/{employee_id}/pay",
    tag = "payroll",
    operation_id = "createPayComponent",
    params(PayrollEmployeePath),
    request_body = PayComponentInput,
    responses(
        (status = 201, description = "The created recurring component.", body = PayComponent),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_pay_component(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollEmployeePath>,
    ApiJson(input): ApiJson<PayComponentInput>,
) -> Result<(StatusCode, ApiJson<PayComponent>), ApiError> {
    let caller = caller(&state, principal);
    let created =
        payroll::components::create(&module(&state), &caller, &meta, path.employee_id, &input)
            .await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    delete,
    path = "/v1/payroll/pay-components/{component_id}",
    tag = "payroll",
    operation_id = "deletePayComponent",
    params(PayComponentPath),
    responses(
        (status = 204, description = "Deleted (calculated payslips keep their lines)."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_pay_component(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayComponentPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    payroll::components::delete(&module(&state), &caller, &meta, path.component_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- GOSI rates -----------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/payroll/gosi-rates",
    tag = "payroll",
    operation_id = "listGosiRates",
    responses(
        (status = 200, description = "Every GOSI rate version, by regime then newest first.", body = GosiRateList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_gosi_rates(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<GosiRateList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::gosi::list(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/gosi-rates",
    tag = "payroll",
    operation_id = "createGosiRate",
    request_body = GosiRateInput,
    responses(
        (status = 201, description = "The new rate version. Needs payroll.component.manage. 400 a value (OUT_OF_RANGE, TOO_LONG) or `branches` (REQUIRED, DUPLICATE, OUT_OF_RANGE, SUM_MISMATCH); 409 `effective_from` DUPLICATE, or LOCKED_MONTH when it changes whether the commission counts (`counts_commission`) in a month that is locked; 409 `month` PAYROLL_BUSY while a run is being calculated, checked or locked (try again). Calculated runs it reaches ask for a new calculation.", body = GosiRate),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_gosi_rate(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<GosiRateInput>,
) -> Result<(StatusCode, ApiJson<GosiRate>), ApiError> {
    let caller = caller(&state, principal);
    let created = payroll::gosi::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

// --- runs -----------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/payroll/runs",
    tag = "payroll",
    operation_id = "listPayrollRuns",
    params(PayrollRunQuery),
    responses(
        (status = 200, description = "A page of payroll runs, newest month first.", body = PayrollRunPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_payroll_runs(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PayrollRunQuery>,
) -> Result<ApiJson<PayrollRunPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = RunFilter {
        legal_entity_id: query.legal_entity_id,
        status: query.status,
        pay_group_id: query.pay_group_id,
        month_start: query
            .month
            .as_deref()
            .map(payroll::runs::month_start)
            .transpose()?,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::runs::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs",
    tag = "payroll",
    operation_id = "createPayrollRun",
    request_body = PayrollRunInput,
    responses(
        (status = 201, description = "The new DRAFT run. 409 `month` DUPLICATE when the legal entity has a run of that month; 409 `month` EARLIER_THAN_LATEST when it has a run of a later month (detail `latest_month:<YYYY-MM>`, code = its status); 409 `month` PREVIOUS_UNCLOSED while an earlier run of the legal entity is neither LOCKED nor SKIPPED, with the oldest such month as the detail `previous_month:<YYYY-MM>` (code = its status). A legal entity's first run may be any month.", body = PayrollRun),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_payroll_run(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<PayrollRunInput>,
) -> Result<(StatusCode, ApiJson<PayrollRun>), ApiError> {
    let caller = caller(&state, principal);
    let created = payroll::runs::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}",
    tag = "payroll",
    operation_id = "getPayrollRun",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "The run with its totals.", body = PayrollRun),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_run(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<PayrollRun>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::runs::get(&module(&state), &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/payroll/runs/{run_id}",
    tag = "payroll",
    operation_id = "deletePayrollRun",
    params(PayrollRunPath),
    responses(
        (status = 204, description = "Deleted, with its entries, their files and its payslips."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_payroll_run(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    payroll::run_delete::delete(&module(&state), &caller, &meta, path.run_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/deletion",
    tag = "payroll",
    operation_id = "previewPayrollRunDeletion",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "What deleting the run would take away and set free. Nothing is changed.", body = payroll::run_delete::PayrollRunDeletion),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_payroll_run_deletion(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<payroll::run_delete::PayrollRunDeletion>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::run_delete::preview(&module(&state), &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/entries",
    tag = "payroll",
    operation_id = "listPayrollEntries",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "The run's one-off entries, oldest first.", body = RunEntryList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_payroll_entries(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<RunEntryList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::runs::list_entries(&module(&state), &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/employees/{employee_id}/entry-history",
    tag = "payroll",
    operation_id = "getPayrollEntryHistory",
    description = "Who added, changed or deleted each amount entered for this person in this run: when, from what to what, where and why. Deleted entries are listed too. Amounts that the calculation writes itself are not entries: see `facts.sources` of the payslip.\nNeeds `payroll.run.read`. 404 unknown run or employee, also of another company.",
    params(PayrollRunEmployeePath),
    responses(
        (status = 200, description = "Every entry of this person with its events, oldest first.", body = PayrollEntryHistory),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_entry_history(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunEmployeePath>,
) -> Result<ApiJson<PayrollEntryHistory>, ApiError> {
    let caller = caller(&state, principal);
    let (run, employee) = (path.run_id, path.employee_id);
    Ok(ApiJson(
        payroll::entry_history::of_person(&module(&state), &caller, run, employee).await?,
    ))
}

/// Where on the screen a single entry is added, changed or deleted (T-0244 S3).
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct EntrySourceQuery {
    /// TABLE_CELL: a cell of the run table; ENTRY_LIST (also when left out): the run's list of entries.
    /// Written as `source` into the entry's audit row; informational only, never used to decide who may
    /// do it.
    #[param(inline)]
    pub source: Option<EntryScreen>,
}

impl EntrySourceQuery {
    fn source(&self) -> payroll::runs::EntrySource {
        self.source.unwrap_or_default().into()
    }
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/entries",
    tag = "payroll",
    operation_id = "createPayrollEntry",
    params(PayrollRunPath, EntrySourceQuery),
    request_body = RunEntryInput,
    responses(
        (status = 201, description = "The entry (counted at the next calculation). The same idempotency_key again: the entry already stored, nothing new. Needs payroll.run.edit_amounts. Audited with `source`.", body = RunEntry),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_payroll_entry(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiQuery(query): ApiQuery<EntrySourceQuery>,
    ApiJson(input): ApiJson<RunEntryInput>,
) -> Result<(StatusCode, ApiJson<RunEntry>), ApiError> {
    let caller = caller(&state, principal);
    let created = payroll::runs::add_entry_from(
        &module(&state),
        &caller,
        &meta,
        path.run_id,
        &input,
        query.source(),
    )
    .await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/entries/bulk",
    tag = "payroll",
    operation_id = "createPayrollEntries",
    params(PayrollRunPath),
    request_body = RunEntriesInput,
    responses(
        (status = 201, description = "The entries, one per employee (counted at the next calculation). All or nothing. The same idempotency_key again: the entries already stored, nothing new. Needs payroll.run.edit_amounts. Audited with `source` BULK.", body = RunEntryList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_payroll_entries(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<RunEntriesInput>,
) -> Result<(StatusCode, ApiJson<RunEntryList>), ApiError> {
    let caller = caller(&state, principal);
    let entries =
        payroll::runs::add_entries(&module(&state), &caller, &meta, path.run_id, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(entries)))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct DeleteEntryQuery {
    /// The `version` of the entry that the person saw.
    pub expected_version: i32,
    /// As for createPayrollEntry.
    #[param(inline)]
    pub source: Option<EntryScreen>,
}

#[utoipa::path(
    delete,
    path = "/v1/payroll/runs/{run_id}/entries/{entry_id}",
    tag = "payroll",
    operation_id = "deletePayrollEntry",
    params(PayrollEntryPath, DeleteEntryQuery),
    request_body = Option<RunEntryDeletion>,
    responses(
        (status = 204, description = "Deleted, with its files. The body may be left out. Needs payroll.run.edit_amounts. 404 unknown run or entry; 409 `status` RUN_NOT_OPEN; 409 `expected_version` STALE_VERSION (someone else changed it: read it again). Audited with `source` and the reason."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_payroll_entry(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollEntryPath>,
    ApiQuery(query): ApiQuery<DeleteEntryQuery>,
    OptionalApiJson(input): OptionalApiJson<RunEntryDeletion>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    payroll::runs::delete_entry_from(
        &module(&state),
        &caller,
        &meta,
        (path.run_id, path.entry_id),
        query.expected_version,
        input.unwrap_or_default().reason.as_deref(),
        query.source.unwrap_or_default().into(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    patch,
    path = "/v1/payroll/runs/{run_id}/entries/{entry_id}",
    tag = "payroll",
    operation_id = "updatePayrollEntry",
    params(PayrollEntryPath, EntrySourceQuery),
    request_body = RunEntryUpdate,
    responses(
        (status = 200, description = "The entry as it is now (counted at the next calculation). The same change again answers the same and changes nothing. 404 unknown run or entry; 409 `status` RUN_NOT_OPEN; 409 `expected_version` STALE_VERSION (someone else changed it: read it again); 400 as for a new entry. Needs payroll.run.edit_amounts. Audited with `source`.", body = RunEntry),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_payroll_entry(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollEntryPath>,
    ApiQuery(query): ApiQuery<EntrySourceQuery>,
    ApiJson(input): ApiJson<RunEntryUpdate>,
) -> Result<ApiJson<RunEntry>, ApiError> {
    let caller = caller(&state, principal);
    let entry = payroll::runs::update_entry_from(
        &module(&state),
        &caller,
        &meta,
        path.run_id,
        path.entry_id,
        &input,
        query.source(),
    )
    .await?;
    Ok(ApiJson(entry))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/calculate",
    tag = "payroll",
    operation_id = "calculatePayrollRun",
    params(
        PayrollRunPath,
        PayrollCalculateQuery,
        ("Idempotency-Key" = Option<Uuid>, Header, description = "With `Prefer: respond-async`: a new uuid per click, reused only to repeat that same click. The same key again answers the same operation and never runs the action twice; with another run, other parameters or by another person: 422 `idempotency_key` IDEMPOTENCY_KEY_REUSED. Without `Prefer`: 400 `prefer` REQUIRED."),
        ("Prefer" = Option<String>, Header, description = "`respond-async` (with an `Idempotency-Key`): the action is queued and runs in the background as the caller, whose rights are checked again when it runs; the answer is 202 at once. Without it the action runs inside the request (to be removed once the web has moved, T-0244 S4).")
    ),
    responses(
        (status = 200, description = "The run, CALCULATED, with fresh payslips and totals. Also reopens a REVIEWED run whose approval request is RETURNED; any other run that is not open: 409 `status` RUN_NOT_OPEN. With `accept_unconfirmed` attendance takes and pays nothing for the people on sheets that are not confirmed; 409 `accept_unconfirmed` CHANGED when they are others than those of the mark, with the details `unconfirmed_people:<number>` and `unconfirmed_check:<mark>` of now (T-0288).", body = PayrollRun),
        (status = 202, description = "Queued (`Prefer: respond-async`): the operation, with `Retry-After` (seconds), `Location` (getAsyncOperation) and `Preference-Applied: respond-async`. Its result is what this endpoint would have answered: SUCCEEDED with the run's new status, or FAILED with the same error code and details. PAYROLL_BUSY is tried again by the worker, never answered. The right is checked before it is queued (403) and again when it runs.", body = crate::routes::operations::AsyncOperation),
        (status = 422, description = "`idempotency_key` IDEMPOTENCY_KEY_REUSED: the key started another request (another run, other parameters or another person). Nothing was queued.", body = ErrorResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn calculate_payroll_run(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiQuery(query): ApiQuery<PayrollCalculateQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    let accepts = Accepts {
        repeats: None,
        unconfirmed: query.accept_unconfirmed.as_deref(),
    };
    if let Some(key) = queued_key(&headers)? {
        return accepted(
            run_operations::start(
                &module,
                &caller,
                &meta,
                RunAction::Calculate,
                path.run_id,
                key,
                accepts,
            )
            .await,
        );
    }
    let run = payroll::runs::calculate_run_with(
        &module,
        &caller,
        &meta,
        path.run_id,
        accepts.unconfirmed,
    )
    .await?;
    Ok(ApiJson(run).into_response())
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/review",
    tag = "payroll",
    operation_id = "reviewPayrollRun",
    params(
        PayrollRunPath,
        PayrollReviewQuery,
        ("Idempotency-Key" = Option<Uuid>, Header, description = "With `Prefer: respond-async`: a new uuid per click, reused only to repeat that same click. The same key again answers the same operation and never runs the action twice; with another run, other parameters or by another person: 422 `idempotency_key` IDEMPOTENCY_KEY_REUSED. Without `Prefer`: 400 `prefer` REQUIRED."),
        ("Prefer" = Option<String>, Header, description = "`respond-async` (with an `Idempotency-Key`): the action is queued and runs in the background as the caller, whose rights are checked again when it runs; the answer is 202 at once. Without it the action runs inside the request (to be removed once the web has moved, T-0244 S4).")
    ),
    responses(
        (status = 200, description = "The run, REVIEWED and waiting in its approval chain (approval_request_id). 409 `status` NOT_CALCULATED; 409 `run` ATTENDANCE_NOT_CONFIRMED while the attendance sheet of the month is open, with the details `unconfirmed_people:<number>` and `unconfirmed_check:<mark>` of the people on it: calculate the run with `accept_unconfirmed=<mark>` and repeat it here to send it without their attendance (T-0288); 409 `accept_unconfirmed` CHANGED with the same details when they are others by then; 409 `run` ATTENDANCE_CHANGED when it was confirmed, or opened, after the calculation (calculate again), or when the sheet of its pay group has other days than the run (`days:<from>/<to>`; `unpaid_month:<YYYY-MM>` names an earlier month whose sheet is confirmed and that has no run: pay or skip it first, T-0288); 409 `run` MAY_PAY_TWICE with `employee:<code>` details OVERTIME_TWICE or ADDED_DAYS_MAY_REPEAT: an entry by hand may pay what the attendance sheet pays too. The detail `repeats_check:<value>` is the mark of that list: `accept_repeats=<value>` sends the run when both are right; 409 `accept_repeats` CHANGED with the new list and mark when it is another list by then; 409 `run` ENTRIES_CHANGED when `needs_recalculation` is true (calculate it again first). 409 `run` SENDING_STOPPED with `employee:<code>` details DEDUCTIONS_OVER_HALF, CONSENT_MISSING or CONTRACT_ENDED: the law does not allow it as it is; names, amounts and what to do are in listPayrollSendingStops. 409 `run` INPUTS_CHANGED when the pay would be different now; the run is then marked `needs_recalculation`, and every changed person is one or more details `employee:<code>` with the reason: EMPLOYEE_ADDED, EMPLOYEE_REMOVED, EMPLOYMENT_DATES_CHANGED, WAGE_CHANGED, ATTENDANCE_CHANGED, LEAVE_CHANGED, LOAN_CHANGED, PENALTY_CHANGED, CUSTODY_DAMAGE_CHANGED, GOSI_CHANGED, SETTLED_BY_HAND (his settlement pays by hand what this run carries, for example a business trip: the next calculation takes it off; of the caller himself PAY_CHANGED is said instead), PAY_CHANGED (another reason). 409 `run` PAYROLL_BUSY when data it depends on kept changing during the check: nothing was done, try again.", body = PayrollRun),
        (status = 202, description = "Queued (`Prefer: respond-async`): the operation, with `Retry-After` (seconds), `Location` (getAsyncOperation) and `Preference-Applied: respond-async`. Its result is what this endpoint would have answered: SUCCEEDED with the run's new status, or FAILED with the same error code and details. PAYROLL_BUSY is tried again by the worker, never answered. The right is checked before it is queued (403) and again when it runs.", body = crate::routes::operations::AsyncOperation),
        (status = 422, description = "`idempotency_key` IDEMPOTENCY_KEY_REUSED: the key started another request (another run, other parameters or another person). Nothing was queued.", body = ErrorResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn review_payroll_run(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiQuery(query): ApiQuery<PayrollReviewQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let accepts = Accepts {
        repeats: query.accept_repeats.as_deref(),
        unconfirmed: query.accept_unconfirmed.as_deref(),
    };
    let module = module(&state);
    if let Some(key) = queued_key(&headers)? {
        return accepted(
            run_operations::start(
                &module,
                &caller,
                &meta,
                RunAction::Review,
                path.run_id,
                key,
                accepts,
            )
            .await,
        );
    }
    let run = payroll::runs::review_with(&module, &caller, &meta, path.run_id, accepts).await?;
    Ok(ApiJson(run).into_response())
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/lock",
    tag = "payroll",
    operation_id = "lockPayrollRun",
    params(
        PayrollRunPath,
        ("Idempotency-Key" = Option<Uuid>, Header, description = "With `Prefer: respond-async`: a new uuid per click, reused only to repeat that same click. The same key again answers the same operation and never runs the action twice; with another run, other parameters or by another person: 422 `idempotency_key` IDEMPOTENCY_KEY_REUSED. Without `Prefer`: 400 `prefer` REQUIRED."),
        ("Prefer" = Option<String>, Header, description = "`respond-async` (with an `Idempotency-Key`): the action is queued and runs in the background as the caller, whose rights are checked again when it runs; the answer is 202 at once. Without it the action runs inside the request (to be removed once the web has moved, T-0244 S4).")
    ),
    responses(
        (status = 200, description = "The run, LOCKED (the manual payroll confirmation). 409 `status` NOT_APPROVED; 409 `run` TRIAL_RUN_EXISTS while a trial run of the legal entity exists (delete it first, T-0244 S9); 409 `run` ATTENDANCE_CHANGED when an attendance sheet the run used is no longer the confirmed one, and 409 `run` INPUTS_CHANGED with the same `employee:<code>` details as sending, when the pay would be different now, and 409 `run` DEDUCTIONS_OVER_HALF with `employee:<code>` details when a court decision it was sent with was ended: the run is then back to CALCULATED with `needs_recalculation`, to be calculated and sent again. 409 `run` PAYROLL_BUSY when data it depends on kept changing during the check: nothing was done, try again.", body = PayrollRun),
        (status = 202, description = "Queued (`Prefer: respond-async`): the operation, with `Retry-After` (seconds), `Location` (getAsyncOperation) and `Preference-Applied: respond-async`. Its result is what this endpoint would have answered: SUCCEEDED with the run's new status, or FAILED with the same error code and details. PAYROLL_BUSY is tried again by the worker, never answered. The right is checked before it is queued (403) and again when it runs.", body = crate::routes::operations::AsyncOperation),
        (status = 422, description = "`idempotency_key` IDEMPOTENCY_KEY_REUSED: the key started another request (another run, other parameters or another person). Nothing was queued.", body = ErrorResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn lock_payroll_run(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    if let Some(key) = queued_key(&headers)? {
        return accepted(
            run_operations::start(
                &module,
                &caller,
                &meta,
                RunAction::Lock,
                path.run_id,
                key,
                Accepts::default(),
            )
            .await,
        );
    }
    let run = payroll::runs::lock(&module, &caller, &meta, path.run_id).await?;
    Ok(ApiJson(run).into_response())
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/reopen",
    tag = "payroll",
    operation_id = "reopenPayrollRun",
    params(
        PayrollRunPath,
        ("Idempotency-Key" = Option<Uuid>, Header, description = "With `Prefer: respond-async`: a new uuid per click, reused only to repeat that same click. The same key again answers the same operation and never reopens twice; with another run, another `expected_reopen_count` / `acknowledge_bank_file` or by another person: 422 `idempotency_key` IDEMPOTENCY_KEY_REUSED. The reason is not compared: the same key with another reason answers the first operation, whose reason is the one audited. Without `Prefer`: 400 `prefer` REQUIRED."),
        ("Prefer" = Option<String>, Header, description = "`respond-async` (with an `Idempotency-Key`): the reopening is queued and runs in the background as the caller, whose right is checked again when it runs; the answer is 202 at once. `payroll.run.reopen` (403) and the reason (400 `reason` LENGTH) are checked before it is queued; the reason is kept in the audit entry of the request, never in the operation. Without it the reopening runs inside the request.")
    ),
    request_body = PayrollRunReopenInput,
    responses(
        (status = 200, description = "The run, CALCULATED again with `needs_recalculation` and one more `reopen_count` (T-0244 S2): calculate it, send it as a new approval request through the company's chain, then lock it again. Its payslips are not shown to the employees until then. Needs `payroll.run.reopen`, which no default role holds. 400 `reason` LENGTH (10-500 characters); 404 unknown run; 409 `expected_reopen_count` STALE_VERSION (read the run again); 409 `status` RUN_NOT_LOCKED; 409 `acknowledge_bank_file` BANK_FILE_EXPORTED (its bank file was exported after the last lock: send `acknowledge_bank_file: true` and say in the reason what happens to that file); 409 `run` RUN_HAS_PAYMENTS (a payment of it is recorded, or something was paid with it), RUN_HAS_TRANSFER (a prepared transfer has one of its salaries: cancel it first, T-0261), RUN_PAID_BY_HAND (an amount outside it is recorded as paid by hand: take that record back first), RUN_HAS_CORRECTIONS (a payslip of it was corrected), RUN_HAS_LATE_JOINERS (the pay of somebody who joined in its month and has no payslip in it was decided: take that decision back first), LATER_RUN_SENT (a later run of the legal entity was sent for approval) or RUN_SETTLED_DEDUCTIONS (its lock deducted loan installments, penalties or custody charges for good): the run stays locked, correct a payslip instead. Every later open run asks for a new calculation. The payslips of the locked version are kept (listReopenedPayslips). Audited with the reason.", body = PayrollRun),
        (status = 202, description = "Queued (`Prefer: respond-async`): the operation, with `Retry-After` (seconds), `Location` (getAsyncOperation) and `Preference-Applied: respond-async`. Its result is what this endpoint would have answered: SUCCEEDED with the run's new status (CALCULATED), or FAILED with the same error code and details (STALE_VERSION, RUN_NOT_LOCKED, RUN_HAS_PAYMENTS, ... ). The right and the reason are checked before it is queued and the right again when it runs.", body = crate::routes::operations::AsyncOperation),
        (status = 422, description = "`idempotency_key` IDEMPOTENCY_KEY_REUSED: the key started another request (another run, other terms or another person). Nothing was queued.", body = ErrorResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn reopen_payroll_run(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    headers: HeaderMap,
    ApiJson(input): ApiJson<PayrollRunReopenInput>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    if let Some(key) = queued_key(&headers)? {
        return accepted(
            run_operations::start_reopen(&module, &caller, &meta, path.run_id, key, &input).await,
        );
    }
    let run = payroll::reopen::reopen(&module, &caller, &meta, path.run_id, &input).await?;
    Ok(ApiJson(run).into_response())
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ReopenedPayslipQuery {
    /// Which reopening: the run's `reopen_count` after it, 1–1000 (1 = the version locked first).
    #[param(minimum = 1, maximum = 1000)]
    pub reopen_count: i32,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/reopened-payslips",
    tag = "payroll",
    operation_id = "listReopenedPayslips",
    params(PayrollRunPath, ReopenedPayslipQuery),
    responses(
        (status = 200, description = "A page of the payslips of a locked version of the run as they were when it was reopened (T-0244 S2), by employee code; empty when that reopening did not happen. Needs `payroll.run.read`. 404 unknown run; 400 `reopen_count` OUT_OF_RANGE.", body = ReopenedPayslipPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_reopened_payslips(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiQuery(query): ApiQuery<ReopenedPayslipQuery>,
) -> Result<ApiJson<ReopenedPayslipPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::reopen::reopened_payslips(
            &module(&state),
            &caller,
            path.run_id,
            query.reopen_count,
            &page,
        )
        .await?,
    ))
}

// --- entries from an Excel file (T-0170) -----------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct EntryFileQuery {
    /// `check` of the answer that showed the rows.
    pub check: String,
}

/// The file, once the caller may send one for this run.
async fn entry_file(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
    body: Body,
) -> Result<Vec<u8>, ApiError> {
    entry_import::begin(module, caller, run_id).await?;
    receive(body, entry_import::MAX_FILE, entry_import::too_large).await
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/entries-excel/template",
    tag = "payroll",
    operation_id = "downloadPayrollEntryTemplate",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "The Excel template of an open run: one row per employee, the company's names as a list (attachment, not cached). Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_payroll_entry_template(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let file = entry_import::template(&module(&state), &caller, &meta, path.run_id).await?;
    xlsx_attachment(&file.file_name, file.bytes)
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/entries-excel/check",
    tag = "payroll",
    operation_id = "checkPayrollEntryFile",
    params(PayrollRunPath),
    request_body(content = FileContent, content_type = "application/octet-stream"),
    responses(
        (status = 200, description = "What saving this file would do, row by row. Nothing is written.", body = EntryFileCheck),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn check_payroll_entry_file(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
    body: Body,
) -> Result<ApiJson<EntryFileCheck>, ApiError> {
    let (caller, module) = (caller(&state, principal), module(&state));
    let file = entry_file(&module, &caller, path.run_id, body).await?;
    Ok(ApiJson(
        entry_import::check(&module, &caller, path.run_id, file).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/entries-excel",
    tag = "payroll",
    operation_id = "savePayrollEntryFile",
    params(PayrollRunPath, EntryFileQuery),
    request_body(content = FileContent, content_type = "application/octet-stream"),
    responses(
        (status = 200, description = "The READY rows are entries of the run, all of them.", body = EntryFileSaved),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn save_payroll_entry_file(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiQuery(query): ApiQuery<EntryFileQuery>,
    body: Body,
) -> Result<ApiJson<EntryFileSaved>, ApiError> {
    let (caller, module) = (caller(&state, principal), module(&state));
    let file = entry_file(&module, &caller, path.run_id, body).await?;
    Ok(ApiJson(
        entry_import::save(&module, &caller, &meta, path.run_id, file, &query.check).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/entries-excel/refused",
    tag = "payroll",
    operation_id = "downloadRefusedPayrollEntries",
    params(PayrollRunPath),
    request_body(content = FileContent, content_type = "application/octet-stream"),
    responses(
        (status = 200, description = "The refused rows of this file as an Excel file, each with its reason in Arabic (attachment, not cached). Nothing is written.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_refused_payroll_entries(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
    body: Body,
) -> Result<Response, ApiError> {
    let (caller, module) = (caller(&state, principal), module(&state));
    let file = entry_file(&module, &caller, path.run_id, body).await?;
    let refused = entry_import::refused(&module, &caller, path.run_id, file).await?;
    xlsx_attachment(&refused.file_name, refused.bytes)
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/entries-excel/refused",
    tag = "payroll",
    operation_id = "listRefusedPayrollEntries",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "The refused rows of the last saved file.", body = EntryFileRefusals),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_refused_payroll_entries(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<EntryFileRefusals>, ApiError> {
    let (caller, module) = (caller(&state, principal), module(&state));
    Ok(ApiJson(
        entry_file_record::refusals(&module, &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/entry-names",
    tag = "payroll",
    operation_id = "suggestPayrollEntryNames",
    params(EntryNameQuery),
    responses(
        (status = 200, description = "What an addition or a deduction may be called: the listed types, then the company's remembered names. Needs payroll.run.edit_amounts, or a role that changes amounts in one pay group.", body = EntryNameList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn suggest_payroll_entry_names(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<EntryNameQuery>,
) -> Result<ApiJson<EntryNameList>, ApiError> {
    let caller = caller(&state, principal);
    let (q, group) = (query.q.as_deref(), query.pay_group_id);
    Ok(ApiJson(
        payroll::entry_names::suggest(&module(&state), &caller, query.kind, q, group).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/company-entry-names",
    tag = "payroll",
    operation_id = "listCompanyEntryNames",
    responses(
        (status = 200, description = "The names the company made for additions and deductions, with their use. Needs payroll.run.manage.", body = CompanyEntryNameList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_company_entry_names(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<CompanyEntryNameList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::company_names::list(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    patch,
    path = "/v1/payroll/company-entry-names/{code}",
    tag = "payroll",
    operation_id = "updateCompanyEntryName",
    params(CompanyEntryNamePath),
    request_body = CompanyEntryNamePatch,
    responses(
        (status = 200, description = "The name after the change.", body = CompanyEntryName),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_company_entry_name(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<CompanyEntryNamePath>,
    ApiJson(input): ApiJson<CompanyEntryNamePatch>,
) -> Result<ApiJson<CompanyEntryName>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::company_names::update(&module(&state), &caller, &meta, &path.code, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/company-entry-names/{code}/join",
    tag = "payroll",
    operation_id = "previewCompanyEntryNameJoin",
    params(CompanyEntryNamePath, EntryNameJoinQuery),
    responses(
        (status = 200, description = "What joining the two names would do now. Nothing is written.", body = EntryNameJoinPreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_company_entry_name_join(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<CompanyEntryNamePath>,
    ApiQuery(query): ApiQuery<EntryNameJoinQuery>,
) -> Result<ApiJson<EntryNameJoinPreview>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::name_join::preview(&module(&state), &caller, &path.code, &query.into).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/company-entry-names/{code}/join",
    tag = "payroll",
    operation_id = "joinCompanyEntryNames",
    params(CompanyEntryNamePath),
    request_body = EntryNameJoinInput,
    responses(
        (status = 200, description = "The names are one.", body = EntryNamesJoined),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn join_company_entry_names(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<CompanyEntryNamePath>,
    ApiJson(input): ApiJson<EntryNameJoinInput>,
) -> Result<ApiJson<EntryNamesJoined>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::name_join::join(&module(&state), &caller, &meta, &path.code, &input).await?,
    ))
}

// --- outputs --------------------------------------------------------------------------------------

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/payslips",
    tag = "payroll",
    operation_id = "listPayslips",
    params(PayrollRunPath, PayslipQuery),
    responses(
        (status = 200, description = "A page of the run's payslips, by employee code.", body = PayslipPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_payslips(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiQuery(query): ApiQuery<PayslipQuery>,
) -> Result<ApiJson<PayslipPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let listing = PayslipListing {
        with_identity: query.with_identity.unwrap_or(false),
        with_bank: query.with_bank.unwrap_or(false),
        employee_id: query.employee_id,
    };
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        payroll::payslips::list_as(&module, &caller, &meta, path.run_id, &page, listing).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/payslips/{employee_id}",
    tag = "payroll",
    operation_id = "getPayslip",
    params(PayslipPath),
    responses(
        (status = 200, description = "One employee's payslip in the run.", body = Payslip),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payslip(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayslipPath>,
) -> Result<ApiJson<Payslip>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::payslips::get(&module(&state), &caller, path.run_id, path.employee_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/payslips/{employee_id}/pdf",
    tag = "payroll",
    operation_id = "downloadPayslipPdf",
    params(PayslipPath, crate::routes::me::PdfQuery),
    responses(
        (status = 200, description = "One employee's payslip as a PDF (Arabic or English; attachment, not cached). Any calculated run; a run not locked yet prints a DRAFT banner. Audited.", content_type = "application/pdf", body = crate::routes::letters::PdfDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_payslip_pdf(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayslipPath>,
    ApiQuery(query): ApiQuery<crate::routes::me::PdfQuery>,
) -> Result<axum::response::Response, ApiError> {
    let caller = caller(&state, principal);
    let pdf = payroll::payslips::pdf(
        &module(&state),
        &caller,
        &meta,
        path.run_id,
        path.employee_id,
        query.language.unwrap_or_default(),
    )
    .await?;
    crate::routes::me::pdf_response(pdf)
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/payslips/pdf",
    tag = "payroll",
    operation_id = "createPayslipsPdf",
    params(
        PayrollRunPath,
        ("Idempotency-Key" = Option<Uuid>, Header, description = "With `Prefer: respond-async`: a new uuid per click, reused only to repeat that same click. The same key again answers the same operation and never makes the files twice; with another run, another language or by another person: 422 `idempotency_key` IDEMPOTENCY_KEY_REUSED. Without `Prefer`: 400 `prefer` REQUIRED."),
        ("Prefer" = Option<String>, Header, description = "`respond-async` (with an `Idempotency-Key`): one PDF per payslip of the whole run is made in the background as the caller (`employee_ids` must be omitted: 400 `employee_ids` NOT_ALLOWED), whose right is checked again when it runs; the answer is 202 at once. Without it one PDF of at most 200 payslips is made inside the request.")
    ),
    request_body = PayslipsPdfInput,
    responses(
        (status = 200, description = "The payslips of chosen employees, or of everyone in the run, as one PDF by employee code (attachment, not cached); each payslip starts a new page. Any calculated run; every page of a run not locked yet says DRAFT. All or nothing. Needs payroll.run.read, like one payslip. 404 unknown run; 409 `status` NOT_CALCULATED (the run has no payslips yet); 400 see PayslipsPdfInput; 429 `employee_ids` BUSY (another file of the company, or too many on the server, is being made: try again in a moment). A file of more than 40 payslips has no accessibility tags. Audited.", content_type = "application/pdf", body = crate::routes::letters::PdfDocument),
        (status = 202, description = "Queued (`Prefer: respond-async`): the operation, with `Retry-After` (seconds), `Location` (getAsyncOperation) and `Preference-Applied: respond-async`. SUCCEEDED (`outcome` FILES_READY): one PDF per employee, listed by listAsyncOperationFiles and opened with createFileLink, kept 7 days; FAILED: the same error code and details as here, or `run` RECALCULATED when the run was calculated again meanwhile. Needs payroll.run.read (403 before it is queued, checked again when it runs); 409 `status` NOT_CALCULATED at once.", body = crate::routes::operations::AsyncOperation),
        (status = 422, description = "`idempotency_key` IDEMPOTENCY_KEY_REUSED: the key started another request (another run, another language or another person). Nothing was queued.", body = ErrorResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_payslips_pdf(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    headers: HeaderMap,
    ApiJson(input): ApiJson<PayslipsPdfInput>,
) -> Result<axum::response::Response, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    if let Some(key) = queued_key(&headers)? {
        return accepted(
            payroll::payslip_files::start(&module, &caller, &meta, path.run_id, key, &input).await,
        );
    }
    let pdf = payroll::payslips::pdf_many(&module, &caller, &meta, path.run_id, &input).await?;
    crate::routes::me::pdf_response(pdf)
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/table/xlsx",
    tag = "payroll",
    operation_id = "createPayrollRunTable",
    params(PayrollRunPath),
    request_body = RunTableInput,
    responses(
        (status = 200, description = "The salary table as an Excel workbook (attachment, not cached): the people and columns named, in their order, and the total of those people. Every amount is read from the stored payslips and written as a number, every name as text. Needs payroll.run.read. All or nothing. 404 unknown run; 409 `status` NOT_CALCULATED; else see RunTableInput. Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_payroll_run_table(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<RunTableInput>,
) -> Result<axum::response::Response, ApiError> {
    let caller = caller(&state, principal);
    let file =
        payroll::run_table::xlsx(&module(&state), &caller, &meta, path.run_id, &input).await?;
    xlsx_attachment(&file.file_name, file.bytes)
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/table/pdf",
    tag = "payroll",
    operation_id = "createPayrollRunTablePdf",
    params(PayrollRunPath),
    request_body = RunTableInput,
    responses(
        (status = 200, description = "The same table as a PDF (T-0280 S5; A4 landscape, Arabic right to left, attachment, not cached).", content_type = "application/pdf", body = crate::routes::letters::PdfDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_payroll_run_table_pdf(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<RunTableInput>,
) -> Result<axum::response::Response, ApiError> {
    let caller = caller(&state, principal);
    let pdf = payroll::run_table::pdf(&module(&state), &caller, &meta, path.run_id, &input).await?;
    crate::routes::me::pdf_response(pdf)
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/columns",
    tag = "payroll",
    operation_id = "getPayrollRunColumns",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "One column per item that occurs in the run's payslips, with its total. Needs payroll.run.read. 404 unknown run; no columns before the first calculation.", body = RunColumns),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_run_columns(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<RunColumns>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::columns::run_columns(&module(&state), &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/comparison",
    tag = "payroll",
    operation_id = "getPayrollComparison",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "The run against the same legal entity's run of the previous month, per employee.", body = RunComparison),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_comparison(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<RunComparison>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::payslips::comparison(&module(&state), &caller, path.run_id).await?,
    ))
}

/// Of whom the figures are (T-0280 S5). All filters have to hold, each for one of its values.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct RunSummaryQuery {
    /// Ids of departments, comma-separated, at most 100; NONE = nobody set one.
    pub department_id: Option<String>,
    /// Ids of work locations, as `department_id`.
    pub location_id: Option<String>,
    /// Ids of job titles, as `department_id`.
    pub job_title_id: Option<String>,
    /// ISO 3166-1 alpha-3, comma-separated; NON_SAUDI = every recorded one but SAU, NONE = not recorded.
    pub nationality: Option<String>,
    /// BANK_TRANSFER, NO_BANK_ACCOUNT or CASH, comma-separated.
    pub payment: Option<String>,
    /// FULL_TIME or PART_TIME, comma-separated, as in the payslips; without a contract he is in none.
    pub employment_kind: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/summary",
    tag = "payroll",
    operation_id = "getPayrollRunSummary",
    params(PayrollRunPath, RunSummaryQuery),
    responses(
        (status = 200, description = "The summary of a calculated run, read from its stored payslips (T-0244): the totals by group, one line per item, the people and net per payment method, the people in and left out, and the latest LOCKED run of the same legal entity before this month with the change. Integer halalas. Needs payroll.run.read, or to be a party to the run's approval request (its requester, whoever acted on it, whoever it waits for now): then `breakdown_withheld` is true and only the totals and counts are sent (`by_item` and `by_payment_method` empty, `previous` and `change` null). 403 otherwise; 404 unknown run; 409 `status` NOT_CALCULATED for a DRAFT run.", body = RunSummary),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_run_summary(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiQuery(query): ApiQuery<RunSummaryQuery>,
) -> Result<ApiJson<RunSummary>, ApiError> {
    let people = RunPeople::read(&RunPeopleText {
        department_id: query.department_id,
        location_id: query.location_id,
        job_title_id: query.job_title_id,
        nationality: query.nationality,
        payment: query.payment,
        employment_kind: query.employment_kind,
        ..RunPeopleText::default()
    })?;
    let caller = caller(&state, principal);
    Ok(ApiJson(
        payroll::summary::summary(&module(&state), &caller, path.run_id, &people).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/summary/pdf",
    tag = "payroll",
    operation_id = "downloadPayrollRunSummaryPdf",
    params(PayrollRunPath, crate::routes::me::PdfQuery),
    responses(
        (status = 200, description = "The run summary as a PDF (T-0244 S9; Arabic or English; A4, attachment, not cached): the totals by group, one line per item, the people and net per payment method, salary destination and kind of employment, the people left out per reason, and the latest LOCKED run of the same legal entity before this month with the change. Totals and counts only, no employee named. Any calculated run; a run not locked yet says DRAFT on every page, a trial run TRIAL. Needs payroll.run.export. 404 unknown run; 409 `status` NOT_CALCULATED for a DRAFT run. Audited (`payroll.run.export_summary`).", content_type = "application/pdf", body = crate::routes::letters::PdfDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_payroll_run_summary_pdf(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiQuery(query): ApiQuery<crate::routes::me::PdfQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let language = query.language.unwrap_or_default();
    let pdf =
        payroll::summary_pdf::pdf(&module(&state), &caller, &meta, path.run_id, language).await?;
    crate::routes::me::pdf_response(pdf)
}

#[utoipa::path(
    post,
    path = "/v1/payroll/trial-runs",
    tag = "payroll",
    operation_id = "createTrialPayrollRun",
    request_body = PayrollRunInput,
    responses(
        (status = 201, description = "A new DRAFT trial run (T-0244 S9, `is_trial` true): calculated and exported like any run (run table, payslip PDFs, summary PDF), never sent for approval (409 `status` TRIAL_RUN), so never locked or paid; deletable; employees never see its payslips. Only while no run of the legal entity was ever locked: 409 `legal_entity_id` LIVE_RUN_LOCKED (also for calculating it afterwards). It takes the month: 409 `month` DUPLICATE when the legal entity has a run of that month. Needs payroll.run.manage. Audited.", body = PayrollRun),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_trial_payroll_run(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<PayrollRunInput>,
) -> Result<(StatusCode, ApiJson<PayrollRun>), ApiError> {
    let caller = caller(&state, principal);
    let created = payroll::trial::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/wps-file",
    tag = "payroll",
    operation_id = "exportWpsFile",
    params(PayrollRunPath),
    request_body = Option<WpsFileInput>,
    responses(
        (status = 200, description = "The Saudi WPS bank file of a LOCKED run (T-0244 S9: header group + one TAB-separated row per paid employee with basic, housing, other earnings, deductions and the identity number), for everyone (no body) or for chosen people, as WAGES or SETTLEMENTS, names in Arabic or English, on a value date (default today). Export only: never sent anywhere; contains account and identity numbers. People paid in cash, without a usable account or identity number, already recorded as paid or with a later salary are left out with their reason in `skipped`; `header_gaps` names establishment fields not recorded. 409 `status` RUN_NOT_LOCKED before the lock; 400 `value_date` IN_THE_PAST.", body = WpsFile),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_wps_file(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    OptionalApiJson(input): OptionalApiJson<WpsFileInput>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let input = input.unwrap_or_default();
    Ok(no_store(ApiJson(
        payroll::wps::export(&module(&state), &caller, &meta, path.run_id, &input).await?,
    )))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/mudad-check",
    tag = "payroll",
    operation_id = "getPayrollMudadCheck",
    params(PayrollRunPath, MudadCheckQuery),
    responses(
        (status = 200, description = "The Mudad pre-check of a calculated run (T-0244 S9): for the bank file the run would give, what Mudad will flag per person (deductions above half of the earnings, basic wage against the GOSI wage, not in the file, paid twice in the month, more than 30 days since the last wage, lines that do not add up to the net). Read only, nothing sent, no account or identity number. Needs payroll.run.read; 404 unknown run; 409 `status` NOT_CALCULATED for a DRAFT run.", body = MudadCheck),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_mudad_check(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiQuery(query): ApiQuery<MudadCheckQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    Ok(no_store(ApiJson(
        payroll::mudad::check(
            &module(&state),
            &caller,
            path.run_id,
            query.wage_type.unwrap_or_default(),
        )
        .await?,
    )))
}

/// Personal data (account and identity numbers): never kept by a browser or proxy cache (s788-2).
fn no_store(answer: impl IntoResponse) -> Response {
    (
        [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))],
        answer,
    )
        .into_response()
}
