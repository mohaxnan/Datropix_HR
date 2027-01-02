//! `/v1/eos/*`: end-of-service settlements and rules (T-0122), exit cases (T-0152, with the
//! profile's `/v1/people/employees/{employee_id}/exit-case`). Thin HTTP layer: every rule
//! (permission first, calculation, the approvals request in the same transaction, audit) lives in
//! the `eos` crate. End of service stays manual: the confirmation is the approval decision at
//! `/v1/approvals/requests/{approval_request_id}`. Every endpoint needs an authenticated caller.

use std::collections::HashMap;
use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use eos::Eos;
use eos::earlier_months::EarlierMonthAnswerInput;
use eos::exit_cases::{
    ExitCancelInput, ExitCase, ExitCaseInput, ExitCasePatch, ExitCaseStatus, ExitConfirmInput,
    ExitTaskProgress,
};
use eos::exit_close::ExitCloseInput;
use eos::exit_list::{self, ExitCaseFilter, ExitCasePage, ExitCaseSort, ExitCaseSource};
use eos::settlement_amounts::{
    SettlementAmountHistory, SettlementAmountInput, SettlementEntryInput, SettlementEntryUpdate,
};
use eos::settlement_formulas::{
    GroupSettlementFormulas, SettlementFormulaInput, SettlementFormulaPreview,
    SettlementFormulaPreviewInput, SettlementFormulas,
};
use eos::settlement_list::{SettlementFilter, SettlementOrder, SettlementSort, parse_statuses};
use eos::settlement_payments::{SettlementPaymentInput, SettlementPaymentReversalInput};
use eos::settlement_remarks::{SettlementRemarkInput, SettlementRemarkUpdate};
use eos::settlement_requests::SettlementRequestsInput;
use eos::settlement_settings::{GroupLeavePayInput, SettlementSettings, SettlementSettingsInput};
use eos::settlement_sheet_list::{self, SettlementSheetFilter, SettlementSheetPage};
use eos::settlement_sheets::{
    SettlementAttendance, SettlementSheetConfirmInput, SettlementSheetDismissInput,
    SettlementSheetHandOverInput, SettlementSheetKind, parse_states,
};
use eos::settlements::{
    EosRulesInput, EosRulesList, EosRulesVersion, RecalculateInput, Settlement,
    SettlementCustodyInput, SettlementDocument, SettlementExitLinesInput, SettlementInput,
    SettlementPage,
};
use kernel::{CivilDate, PageRequest, SystemClock};
use payroll::entry_names::EntryNameList;
use payroll::last_salary::SettlementSalaryMonthInput;
use payroll::runs::EntryKind;
use payroll::settlement_differences::SettlementDifferenceInput;
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::reports::{XlsxWorkbook, xlsx_attachment};

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

pub(crate) fn module(state: &AppState) -> Eos {
    Eos::new(state.database.clone(), Arc::new(SystemClock))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct SettlementPath {
    pub settlement_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SettlementQuery {
    pub employee_id: Option<Uuid>,
    /// One or more of DRAFT, PENDING_APPROVAL, CONFIRMED, CANCELLED, separated by commas (400 `status` INVALID_VALUE). Omitted = every
    /// state.
    pub status: Option<String>,
    /// Part of the name or the employee number (at most 100 characters, TOO_LONG).
    pub q: Option<String>,
    /// True: with a recorded payment. False: without one.
    pub paid: Option<bool>,
    /// True: the dues were to be paid before today (`due_by`, Art. 88), something is owed and no payment is recorded. False: all others.
    pub overdue: Option<bool>,
    /// The state of the attendance sheet: one or more of NOT_ASKED, PENDING, CONFIRMED, DISMISSED, separated by commas (400
    /// `attendance_sheet` INVALID_VALUE). Omitted = every state.
    pub attendance_sheet: Option<String>,
    pub legal_entity_id: Option<Uuid>,
    /// The unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
    pub work_location_id: Option<Uuid>,
    pub position_id: Option<Uuid>,
    /// Country code of three letters.
    pub nationality: Option<String>,
    /// Last working day on or after this day (`YYYY-MM-DD`).
    #[param(value_type = Option<String>, format = Date)]
    pub last_day_from: Option<CivilDate>,
    /// Last working day on or before this day (`YYYY-MM-DD`); 400 BEFORE_FROM.
    #[param(value_type = Option<String>, format = Date)]
    pub last_day_to: Option<CivilDate>,
    /// Default CREATED. EMPLOYEE: by employee number.
    #[param(inline)]
    pub sort: Option<SettlementSort>,
    /// Default DESC.
    #[param(inline)]
    pub order: Option<SettlementOrder>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page, with the same filters, sort and order; omit for the first page.
    pub cursor: Option<String>,
}

/// The filters of the list of attendance sheets.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SettlementSheetQuery {
    /// FINAL: the sheets of final settlements. LEAVE: those of leave settlements; there is none yet, so the answer is empty. Omitted = both.
    #[param(inline)]
    pub kind: Option<SettlementSheetKind>,
    /// One or more of PENDING, CONFIRMED, DISMISSED, separated by commas (400 `state` INVALID_VALUE, also for NOT_ASKED: then there is no
    /// sheet). Omitted = all three.
    pub state: Option<String>,
    /// Part of the name or the employee number (at most 100 characters, TOO_LONG).
    pub q: Option<String>,
    /// The pay group that pays him in the month of his last working day.
    pub pay_group_id: Option<Uuid>,
    pub legal_entity_id: Option<Uuid>,
    /// Last working day on or after this day (`YYYY-MM-DD`).
    #[param(value_type = Option<String>, format = Date)]
    pub last_day_from: Option<CivilDate>,
    /// Last working day on or before this day (`YYYY-MM-DD`); 400 BEFORE_FROM.
    #[param(value_type = Option<String>, format = Date)]
    pub last_day_to: Option<CivilDate>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page, with the same filters; omit for the first page.
    pub cursor: Option<String>,
}

/// The filters and the order of the list, for its file.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SettlementFileQuery {
    pub employee_id: Option<Uuid>,
    /// One or more of DRAFT, PENDING_APPROVAL, CONFIRMED, CANCELLED, separated by commas (400 `status` INVALID_VALUE). Omitted = every
    /// state.
    pub status: Option<String>,
    /// Part of the name or the employee number (at most 100 characters, TOO_LONG).
    pub q: Option<String>,
    /// True: with a recorded payment. False: without one.
    pub paid: Option<bool>,
    /// True: the dues were to be paid before today (`due_by`, Art. 88), something is owed and no payment is recorded. False: all others.
    pub overdue: Option<bool>,
    /// The state of the attendance sheet: one or more of NOT_ASKED, PENDING, CONFIRMED, DISMISSED, separated by commas (400
    /// `attendance_sheet` INVALID_VALUE). Omitted = every state.
    pub attendance_sheet: Option<String>,
    pub legal_entity_id: Option<Uuid>,
    /// The unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
    pub work_location_id: Option<Uuid>,
    pub position_id: Option<Uuid>,
    /// Country code of three letters.
    pub nationality: Option<String>,
    /// Last working day on or after this day (`YYYY-MM-DD`).
    #[param(value_type = Option<String>, format = Date)]
    pub last_day_from: Option<CivilDate>,
    /// Last working day on or before this day (`YYYY-MM-DD`); 400 BEFORE_FROM.
    #[param(value_type = Option<String>, format = Date)]
    pub last_day_to: Option<CivilDate>,
    /// Default CREATED. EMPLOYEE: by employee number.
    #[param(inline)]
    pub sort: Option<SettlementSort>,
    /// Default DESC.
    #[param(inline)]
    pub order: Option<SettlementOrder>,
}

/// The filter of either query.
macro_rules! settlement_filter {
    ($query:expr) => {
        SettlementFilter {
            employee_id: $query.employee_id,
            status: parse_statuses($query.status.as_deref())?,
            q: $query.q,
            paid: $query.paid,
            overdue: $query.overdue,
            attendance_sheet: parse_states($query.attendance_sheet.as_deref())?,
            legal_entity_id: $query.legal_entity_id,
            org_unit_id: $query.org_unit_id,
            work_location_id: $query.work_location_id,
            position_id: $query.position_id,
            nationality: $query.nationality,
            last_day_from: $query.last_day_from,
            last_day_to: $query.last_day_to,
            sort: $query.sort.unwrap_or_default(),
            order: $query.order.unwrap_or_default(),
        }
    };
}

#[utoipa::path(
    get,
    path = "/v1/eos/rules",
    tag = "eos",
    operation_id = "listEosRules",
    responses(
        (status = 200, description = "Every rules version (Art. 84/85/111 as data), oldest first.", body = EosRulesList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_eos_rules(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<EosRulesList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::list_rules(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/rules",
    tag = "eos",
    operation_id = "createEosRulesVersion",
    request_body = EosRulesInput,
    responses(
        (status = 201, description = "The new rules version.", body = EosRulesVersion),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_eos_rules_version(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<EosRulesInput>,
) -> Result<(StatusCode, ApiJson<EosRulesVersion>), ApiError> {
    let caller = caller(&state, principal);
    let created =
        eos::settlements::create_rules_version(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/eos/settlement-settings",
    tag = "eos",
    operation_id = "getSettlementSettings",
    responses(
        (status = 200, description = "What the company states about settlements, and what leave pay is counted on in each pay group. Needs `eos.settlement.read`. `not_in_effect` names what is saved without an effect yet.", body = SettlementSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_settlement_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<SettlementSettings>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_settings::get(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/eos/settlement-settings",
    tag = "eos",
    operation_id = "setSettlementSettings",
    request_body = SettlementSettingsInput,
    responses(
        (status = 200, description = "Saved; everything as it is now. Needs `eos.rule.manage`. When `final_needs_sheet` is set the system asks for the attendance sheet of every final settlement, also of the drafts that exist, and a settlement is sent only once its sheet is confirmed or dismissed; one that was sent goes on.", body = SettlementSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_settlement_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<SettlementSettingsInput>,
) -> Result<ApiJson<SettlementSettings>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_settings::set(&module(&state), &caller, &meta, &input).await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct GroupLeavePayPath {
    pub pay_group_id: Uuid,
}

#[utoipa::path(
    put,
    path = "/v1/eos/settlement-settings/groups/{pay_group_id}",
    tag = "eos",
    operation_id = "setGroupLeavePay",
    params(GroupLeavePayPath),
    request_body = GroupLeavePayInput,
    responses(
        (status = 200, description = "Saved; everything as it is now. Needs `eos.rule.manage`. A choice below the full wage is saved and marked (`below_full_wage`). Nobody's pay changes by it: see `not_in_effect`.", body = SettlementSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_group_leave_pay(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<GroupLeavePayPath>,
    ApiJson(input): ApiJson<GroupLeavePayInput>,
) -> Result<ApiJson<SettlementSettings>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_settings::set_group(
            &module(&state),
            &caller,
            &meta,
            path.pay_group_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/eos/settlement-formulas",
    tag = "eos",
    operation_id = "getSettlementFormulas",
    responses(
        (status = 200, description = "The formulas each pay group states for its settlements, every version, with what a formula may be made of and the company's rules written as one. Needs `eos.settlement.read`. A group without a version is paid by the rules. Settlements are calculated with them (`in_effect`, always true).", body = SettlementFormulas),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_settlement_formulas(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<SettlementFormulas>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_formulas::get(&module(&state), &caller).await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct SettlementFormulaGroupPath {
    pub pay_group_id: Uuid,
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlement-formulas/groups/{pay_group_id}",
    tag = "eos",
    operation_id = "createSettlementFormulaVersion",
    params(SettlementFormulaGroupPath),
    request_body = SettlementFormulaInput,
    responses(
        (status = 201, description = "Saved; the group as it is now. Needs `eos.rule.manage`. A formula that gives less than the Labour Law in a fixed case is refused (400 `parts` BELOW_LEGAL_MINIMUM).", body = GroupSettlementFormulas),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_settlement_formula_version(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementFormulaGroupPath>,
    ApiJson(input): ApiJson<SettlementFormulaInput>,
) -> Result<(StatusCode, ApiJson<GroupSettlementFormulas>), ApiError> {
    let caller = caller(&state, principal);
    let saved = eos::settlement_formulas::create(
        &module(&state),
        &caller,
        &meta,
        path.pay_group_id,
        &input,
    )
    .await?;
    Ok((StatusCode::CREATED, ApiJson(saved)))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlement-formulas/preview",
    tag = "eos",
    operation_id = "previewSettlementFormula",
    request_body = SettlementFormulaPreviewInput,
    responses(
        (status = 200, description = "What the formula says and gives with typed numbers, and the first case in which it is too low. Needs `eos.settlement.read`; nothing is saved and no employee is read.", body = SettlementFormulaPreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_settlement_formula(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiJson(input): ApiJson<SettlementFormulaPreviewInput>,
) -> Result<ApiJson<SettlementFormulaPreview>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_formulas::preview(&module(&state), &caller, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/eos/settlements",
    tag = "eos",
    operation_id = "listEosSettlements",
    params(SettlementQuery),
    responses(
        (status = 200, description = "The settlements the filters find, newest first unless `sort` or `order` says otherwise.", body = SettlementPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_eos_settlements(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<SettlementQuery>,
) -> Result<ApiJson<SettlementPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = settlement_filter!(query);
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_list::list(&module(&state), &caller, &filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/eos/settlements/xlsx",
    tag = "eos",
    operation_id = "exportEosSettlements",
    params(SettlementFileQuery),
    responses(
        (status = 200, description = "The same settlements in the same order as an Excel workbook (attachment, not cached): no notes, payment references or reasons. Needs `eos.settlement.read` and `eos.settlement.export`. 400 `last_day_from` TOO_MANY_ROWS above 5000 settlements. Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_eos_settlements(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<SettlementFileQuery>,
) -> Result<Response, ApiError> {
    let filter = settlement_filter!(query);
    let caller = caller(&state, principal);
    let file = reports::settlement_list::export(&module(&state), &caller, &meta, &filter).await?;
    xlsx_attachment(&file.file_name, file.bytes)
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements",
    tag = "eos",
    operation_id = "createEosSettlement",
    request_body = SettlementInput,
    responses(
        (status = 201, description = "The calculated DRAFT settlement.", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_eos_settlement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<SettlementInput>,
) -> Result<(StatusCode, ApiJson<Settlement>), ApiError> {
    let caller = caller(&state, principal);
    let created = eos::settlements::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/eos/settlements/{settlement_id}",
    tag = "eos",
    operation_id = "getEosSettlement",
    params(SettlementPath),
    responses(
        (status = 200, description = "The settlement.", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_eos_settlement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SettlementPath>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::get(&module(&state), &caller, path.settlement_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/recalculate",
    tag = "eos",
    operation_id = "recalculateEosSettlement",
    params(SettlementPath),
    request_body = RecalculateInput,
    responses(
        (status = 200, description = "The DRAFT recalculated with today's data (and new terms when given). A settlement that belongs to an exit case takes its last working day and its reason from the case: other terms here are refused with 409 `last_working_day` / `termination_type` TERMS_FROM_EXIT_CASE (change the case; it moves the settlement); no terms, or the same terms, recalculate. 409 NOT_DRAFT.", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn recalculate_eos_settlement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
    ApiJson(input): ApiJson<RecalculateInput>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::recalculate(&module(&state), &caller, &meta, path.settlement_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/eos/settlements/{settlement_id}/custody",
    tag = "eos",
    operation_id = "resolveEosSettlementCustody",
    params(SettlementPath),
    request_body = SettlementCustodyInput,
    responses(
        (status = 200, description = "The DRAFT recalculated with the new custody resolution: the charged items are deducted (CUSTODY_CHARGE line); uncharged items need the override reason before the settlement can be sent (409 CUSTODY_OUTSTANDING on submit).", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn resolve_eos_settlement_custody(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
    ApiJson(input): ApiJson<SettlementCustodyInput>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::resolve_custody_of(
            &module(&state),
            &caller,
            &meta,
            path.settlement_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/eos/settlements/{settlement_id}/exit-lines",
    tag = "eos",
    operation_id = "resolveEosSettlementExitLines",
    params(SettlementPath),
    request_body = SettlementExitLinesInput,
    responses(
        (status = 200, description = "The DRAFT recalculated with what HR said about its exit lines: the worker's notice debt is deducted only when confirmed here (NOTICE_OWED line), and a settlement with both the notice pay and the Art. 77 compensation can be sent only when confirmed here (409 NOTICE_AND_COMPENSATION_BOTH on submit). 400 `contract_compensation` OUT_OF_RANGE / NOT_FOR_TYPE, `deduct_notice_owed` NOTHING_OWED, `confirm_notice_and_compensation` NOT_BOTH_LINES; 409 NOT_DRAFT; 409 `seen_notice_owed` / `seen_notice_pay` / `seen_compensation` AMOUNTS_CHANGED when an amount sent as seen is not the current one (nothing is stored: recalculate and check again).", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn resolve_eos_settlement_exit_lines(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
    ApiJson(input): ApiJson<SettlementExitLinesInput>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::resolve_exit_lines_of(
            &module(&state),
            &caller,
            &meta,
            path.settlement_id,
            &input,
        )
        .await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SettlementItemQuery {
    /// ADDITION or DEDUCTION (OVERTIME: 400 `kind` NOT_ALLOWED).
    #[param(inline)]
    pub kind: EntryKind,
    /// Part of a name or a code. Omitted = every item.
    pub q: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct SettlementEntryPath {
    pub settlement_id: Uuid,
    pub entry_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct SettlementRemarkPath {
    pub settlement_id: Uuid,
    pub remark_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PartVersionQuery {
    /// Its `version` as it was read. Another one now: 409 `expected_version` STALE_VERSION and nothing changes.
    pub expected_version: i32,
}

#[utoipa::path(
    get,
    path = "/v1/eos/settlements/{settlement_id}/items",
    tag = "eos",
    operation_id = "listEosSettlementItems",
    params(SettlementPath, SettlementItemQuery),
    responses(
        (status = 200, description = "The additions or deductions this settlement can take: the items of the payroll list as the pay group of his last month uses them. Needs eos.settlement.manage. 404 unknown; 400 `kind` NOT_ALLOWED (OVERTIME), `q` TOO_LONG.", body = EntryNameList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_eos_settlement_items(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SettlementPath>,
    ApiQuery(query): ApiQuery<SettlementItemQuery>,
) -> Result<ApiJson<EntryNameList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_amounts::offered(
            &module(&state),
            &caller,
            path.settlement_id,
            query.kind,
            query.q.as_deref(),
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/entries",
    tag = "eos",
    operation_id = "addEosSettlementEntry",
    params(SettlementPath),
    request_body = SettlementEntryInput,
    responses(
        (status = 200, description = "The DRAFT recalculated with the addition or deduction: paid or taken with this settlement only, no part of any wage. 400 `settlement_id` OWN_SETTLEMENT (the account owner excepted); 400 `code` NOT_FOUND / NAME_STOPPED / RESERVED_CODE, `kind` NOT_ALLOWED, `amount` OUT_OF_RANGE, `note` TOO_LONG, `entries` TOO_MANY (50); 404 unknown; 409 `status` NOT_DRAFT, `idempotency_key` KEY_REUSED; 400 `payment_way` NOT_ALLOWED (a deduction). The same key and content again changes nothing.", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn add_eos_settlement_entry(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
    ApiJson(input): ApiJson<SettlementEntryInput>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_amounts::add_entry(
            &module(&state),
            &caller,
            &meta,
            path.settlement_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/requests",
    tag = "eos",
    operation_id = "addEosSettlementRequests",
    params(SettlementPath),
    request_body = SettlementRequestsInput,
    responses(
        (status = 200, description = "The DRAFT recalculated, with an addition for each of these approved trips and ticket requests of his (`unpaid_trips`, `unpaid_tickets`): its amount, the payout way of its item, and `request`. All or none; one that it has already changes nothing. From now on no payroll run takes them and nobody cancels them, until the addition is deleted or the settlement cancelled. Needs eos.settlement.manage. 400 `settlement_id` OWN_SETTLEMENT (the account owner excepted), `requests` REQUIRED / TOO_MANY (50), `entries` TOO_MANY (50), `requests.<request_id>` NOT_FOUND (unknown, or not his); 404 unknown; 409 `status` NOT_DRAFT, `requests.<request_id>` NOT_APPROVED, PAID_OUTSIDE (HR marked the trip as paid outside payroll), NO_AMOUNT, AFTER_LAST_DAY (it began after the last working day), IN_PAYROLL (its run is locked, or was: it may be paid), IN_SETTLEMENT (another settlement has it), CHANGED (a run took it at this moment: try again).", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn add_eos_settlement_requests(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
    ApiJson(input): ApiJson<SettlementRequestsInput>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_requests::add(&module(&state), &caller, &meta, path.settlement_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/eos/settlements/{settlement_id}/entries/{entry_id}",
    tag = "eos",
    operation_id = "changeEosSettlementEntry",
    params(SettlementEntryPath),
    request_body = SettlementEntryUpdate,
    responses(
        (status = 200, description = "The DRAFT recalculated with the changed amount, note and payout way. 400 `settlement_id` OWN_SETTLEMENT (the account owner excepted); 400 `amount` OUT_OF_RANGE, `note` TOO_LONG, `payment_way` NOT_ALLOWED (a deduction); 404 unknown; 409 `status` NOT_DRAFT, `expected_version` STALE_VERSION, `amount` FROM_REQUEST (it pays an approved request).", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn change_eos_settlement_entry(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementEntryPath>,
    ApiJson(input): ApiJson<SettlementEntryUpdate>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_amounts::change_entry(
            &module(&state),
            &caller,
            &meta,
            (path.settlement_id, path.entry_id),
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/eos/settlements/{settlement_id}/entries/{entry_id}",
    tag = "eos",
    operation_id = "deleteEosSettlementEntry",
    params(SettlementEntryPath, PartVersionQuery),
    responses(
        (status = 200, description = "The DRAFT recalculated without it. Its files go with it, and the request it paid is free again. 400 `settlement_id` OWN_SETTLEMENT (the account owner excepted); 404 unknown; 409 `status` NOT_DRAFT, `expected_version` STALE_VERSION.", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_eos_settlement_entry(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementEntryPath>,
    ApiQuery(query): ApiQuery<PartVersionQuery>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_amounts::delete_entry(
            &module(&state),
            &caller,
            &meta,
            (path.settlement_id, path.entry_id),
            query.expected_version,
        )
        .await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct SettlementMonthPath {
    pub settlement_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
}

#[utoipa::path(
    put,
    path = "/v1/eos/settlements/{settlement_id}/earlier-months/{month}",
    tag = "eos",
    operation_id = "answerEosSettlementMonth",
    params(SettlementMonthPath),
    request_body = EarlierMonthAnswerInput,
    responses(
        (status = 200, description = "The settlement with the answer. PAID_OUTSIDE is possible until it is paid, IN_SETTLEMENT while it is a draft. Answering a month of `answered_months` again replaces the answer named in `replaces`; the same answer of the same person again changes nothing. 400 `settlement_id` OWN_SETTLEMENT (the account owner excepted), `month` INVALID_FORMAT, `reason` LENGTH (10 to 300), `entry_id` REQUIRED / NOT_FOUND / NOT_AN_ADDITION / NOT_ALLOWED; 404 unknown; 409 `status` NOT_DRAFT / CANCELLED, `payment` ALREADY_PAID, `month` NOT_OWED, `check` CHANGED and `replaces` ANSWERED_MEANWHILE (read it again).", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn answer_eos_settlement_month(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementMonthPath>,
    ApiJson(input): ApiJson<EarlierMonthAnswerInput>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    let place = (path.settlement_id, path.month.as_str());
    Ok(ApiJson(
        eos::earlier_months::answer(&module(&state), &caller, &meta, place, &input).await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct SettlementDifferencePath {
    pub settlement_id: Uuid,
    /// `difference_id` of one of `attendance_lines`.
    pub difference_id: Uuid,
}

#[utoipa::path(
    put,
    path = "/v1/eos/settlements/{settlement_id}/attendance-differences/{difference_id}",
    tag = "eos",
    operation_id = "chooseEosSettlementDifference",
    params(SettlementDifferencePath),
    request_body = SettlementDifferenceInput,
    responses(
        (status = 200, description = "The recalculated DRAFT. The same choice again changes nothing. 400 `settlement_id` OWN_SETTLEMENT (the account owner excepted), `reason` REQUIRED / LENGTH (10 to 300), `accepted_minutes` REQUIRED / NOT_ALLOWED / INVALID_VALUE; 404 unknown; 409 `status` NOT_DRAFT, `difference_id` NOT_HERE (a payroll run has it, a later one covers him, or it is settled by now), IN_REVIEW (its sheet waits for its review) or NOT_TAKEN_BACK, `facts_key` DAY_CHANGED (read the settlement again).", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn choose_eos_settlement_difference(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementDifferencePath>,
    ApiJson(input): ApiJson<SettlementDifferenceInput>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    let place = (path.settlement_id, path.difference_id);
    Ok(ApiJson(
        eos::settlement_differences::choose(&module(&state), &caller, &meta, place, &input).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/eos/settlements/{settlement_id}/salary-months/{month}",
    tag = "eos",
    operation_id = "decideEosSettlementSalaryMonth",
    params(SettlementMonthPath),
    request_body = SettlementSalaryMonthInput,
    responses(
        (status = 200, description = "The DRAFT, calculated again. The same decision again changes nothing. 400 `settlement_id` OWN_SETTLEMENT (the account owner excepted), `month` INVALID_FORMAT, `reason` LENGTH (10 to 300) / NOT_ALLOWED; 404 unknown; 409 `status` NOT_DRAFT, `month` NOT_IN_SETTLEMENT or PAYROLL_BUSY (try again), `seen_amount` AMOUNTS_CHANGED (read it again).", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn decide_eos_settlement_salary_month(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementMonthPath>,
    ApiJson(input): ApiJson<SettlementSalaryMonthInput>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    let place = (path.settlement_id, path.month.as_str());
    Ok(ApiJson(
        eos::last_salary::decide(&module(&state), &caller, &meta, place, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/eos/settlements/{settlement_id}/amounts",
    tag = "eos",
    operation_id = "getEosSettlementAmountHistory",
    params(SettlementPath),
    responses(
        (status = 200, description = "Every amount of the award, the leave balance and the compensation that somebody set by hand, with what was calculated, who, when and why; the first row of each is the calculated amount. Needs eos.settlement.read. 404 unknown.", body = SettlementAmountHistory),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_eos_settlement_amount_history(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SettlementPath>,
) -> Result<ApiJson<SettlementAmountHistory>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_amounts::history(&module(&state), &caller, path.settlement_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/eos/settlements/{settlement_id}/amounts",
    tag = "eos",
    operation_id = "setEosSettlementAmount",
    params(SettlementPath),
    request_body = SettlementAmountInput,
    responses(
        (status = 200, description = "The DRAFT recalculated with the amount set for the award or the leave balance, or with the calculated one again (`amount` null). It may be below the calculated amount: say so before sending it, with the difference, and send `accept_below_calculated`. 400 `settlement_id` OWN_SETTLEMENT (the account owner excepted); 400 `reason` LENGTH (10 to 500), `amount` OUT_OF_RANGE / NOTHING_TO_UNDO, `part` NOT_ALLOWED; 404 unknown; 409 `status` NOT_DRAFT, `seen_calculated` AMOUNTS_CHANGED, `expected_edit_id` STALE_VERSION (somebody else saved an amount here or took it back: read the settlement again and show his first), `amount` BELOW_CALCULATED (nothing is stored).", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_eos_settlement_amount(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
    ApiJson(input): ApiJson<SettlementAmountInput>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_amounts::set_amount(
            &module(&state),
            &caller,
            &meta,
            path.settlement_id,
            &input,
        )
        .await?,
    ))
}

// --- the attendance sheet of a settlement (T-0290 S-SHEET, T-0326) -----------------------------------

#[utoipa::path(
    get,
    path = "/v1/eos/settlement-sheets",
    tag = "eos",
    operation_id = "listEosSettlementSheets",
    params(SettlementSheetQuery),
    responses(
        (status = 200, description = "The attendance sheets of settlements, the one asked for last first; one per settlement, its newest. Needs `eos.settlement.read` for all of them. Without it, `time.sheet.confirm`: those of the people it reaches and those handed to the caller, never his own (the account owner excepted). 403 with neither. Sheets of cancelled settlements are not here. No amount is in it.", body = SettlementSheetPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_eos_settlement_sheets(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<SettlementSheetQuery>,
) -> Result<ApiJson<SettlementSheetPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = SettlementSheetFilter {
        kind: query.kind,
        state: settlement_sheet_list::parse_states(query.state.as_deref())?,
        q: query.q,
        pay_group_id: query.pay_group_id,
        legal_entity_id: query.legal_entity_id,
        last_day_from: query.last_day_from,
        last_day_to: query.last_day_to,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        settlement_sheet_list::list(&module(&state), &caller, &filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/eos/settlements/{settlement_id}/attendance-sheet",
    tag = "eos",
    operation_id = "getEosSettlementAttendance",
    params(SettlementPath),
    responses(
        (status = 200, description = "The review of his last days: which days, who can confirm them, every request. Needs `eos.settlement.read`, or, once it was asked for, the right to decide it; no amount is in it. 404 unknown.", body = SettlementAttendance),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_eos_settlement_attendance(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SettlementPath>,
) -> Result<ApiJson<SettlementAttendance>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_sheets::get(&module(&state), &caller, path.settlement_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/attendance-sheet",
    tag = "eos",
    operation_id = "askEosSettlementAttendance",
    params(SettlementPath),
    responses(
        (status = 200, description = "Asked for; whoever can confirm it is told. Needs `eos.settlement.manage`. 400 `settlement_id` OWN_SETTLEMENT (the account owner excepted); 404 unknown; 409 `status` NOT_DRAFT, `state` SHEET_PENDING (it waits already), NOTHING_TO_REVIEW (no day is left to review, or the days of today are confirmed). After a dismissal this takes the dismissal back: the sheet waits again. With `final_needs_sheet` the system asks by itself when a settlement is made and when a recalculation finds days that fit no decision.", body = SettlementAttendance),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn ask_eos_settlement_attendance(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
) -> Result<ApiJson<SettlementAttendance>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_sheets::ask(&module(&state), &caller, &meta, path.settlement_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/attendance-sheet/confirm",
    tag = "eos",
    operation_id = "confirmEosSettlementAttendance",
    params(SettlementPath),
    request_body = SettlementSheetConfirmInput,
    responses(
        (status = 200, description = "The days are confirmed for this settlement; no day is confirmed for pay by it. Needs `time.sheet.confirm` covering the leaver, or that the sheet was handed to the caller; never for his own (400 `settlement_id` OWN_SETTLEMENT) and not by whoever asked for it (409 `member` PREPARED_THE_SHEET), the account owner excepted. 404 unknown; 409 `status` NOT_OPEN (the settlement is decided), `state` NOT_PENDING, `days` NOT_OVER (the last working day is not over), `days_key` DAYS_CHANGED.", body = SettlementAttendance),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn confirm_eos_settlement_attendance(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
    ApiJson(input): ApiJson<SettlementSheetConfirmInput>,
) -> Result<ApiJson<SettlementAttendance>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_sheets::confirm(
            &module(&state),
            &caller,
            &meta,
            path.settlement_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/attendance-sheet/dismiss",
    tag = "eos",
    operation_id = "dismissEosSettlementAttendance",
    params(SettlementPath),
    request_body = SettlementSheetDismissInput,
    responses(
        (status = 200, description = "The settlement goes on WITHOUT the days of this sheet: no addition and no deduction of them counts, and the sheet no longer stops the sending. While the settlement is a DRAFT it can be asked for again. Recalculate the draft afterwards. Needs `time.sheet.confirm` covering the leaver, or that the sheet was handed to the caller; never for his own (400 `settlement_id` OWN_SETTLEMENT) and not by whoever asked for it (409 `member` PREPARED_THE_SHEET), the account owner excepted. 400 `reason` LENGTH; 404 unknown; 409 `status` NOT_OPEN, `state` NOT_PENDING, `days` NOT_OVER (the last working day is not over), `days_key` DAYS_CHANGED, `leave_overtime_unpaid` OVERTIME_UNPAID (the sheet has overtime, and `leave_overtime_unpaid` is not true).", body = SettlementAttendance),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn dismiss_eos_settlement_attendance(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
    ApiJson(input): ApiJson<SettlementSheetDismissInput>,
) -> Result<ApiJson<SettlementAttendance>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_sheets::dismiss(
            &module(&state),
            &caller,
            &meta,
            path.settlement_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/attendance-sheet/hand-over",
    tag = "eos",
    operation_id = "handOverEosSettlementAttendance",
    params(SettlementPath),
    request_body = SettlementSheetHandOverInput,
    responses(
        (status = 200, description = "The person may decide this one and is told. Needs `eos.settlement.manage`, and only while nobody but the leaver and whoever asked can confirm it (`no_reviewer`; 409 `state` HAS_REVIEWER). 400 `settlement_id` OWN_SETTLEMENT (the account owner excepted), `employee_id` NOT_FOUND, IS_LEAVER, NO_USER, CANNOT_READ (he may not read the attendance of the leaver), PREPARED_THE_SHEET (the caller, or whoever asked for it; the account owner excepted); 404 unknown; 409 `status` NOT_OPEN, `state` NOT_PENDING.", body = SettlementAttendance),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn hand_over_eos_settlement_attendance(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
    ApiJson(input): ApiJson<SettlementSheetHandOverInput>,
) -> Result<ApiJson<SettlementAttendance>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_sheets::hand_over(
            &module(&state),
            &caller,
            &meta,
            path.settlement_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/remarks",
    tag = "eos",
    operation_id = "addEosSettlementRemark",
    params(SettlementPath),
    request_body = SettlementRemarkInput,
    responses(
        (status = 200, description = "The DRAFT with the remark. It changes no amount. 400 `settlement_id` OWN_SETTLEMENT (the account owner excepted); 400 `body` LENGTH, `remarks` TOO_MANY (50); 404 unknown; 409 `status` NOT_DRAFT, `idempotency_key` KEY_REUSED. The same key and text again changes nothing.", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn add_eos_settlement_remark(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
    ApiJson(input): ApiJson<SettlementRemarkInput>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_remarks::add(&module(&state), &caller, &meta, path.settlement_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/eos/settlements/{settlement_id}/remarks/{remark_id}",
    tag = "eos",
    operation_id = "changeEosSettlementRemark",
    params(SettlementRemarkPath),
    request_body = SettlementRemarkUpdate,
    responses(
        (status = 200, description = "The DRAFT with the changed remark. 400 `settlement_id` OWN_SETTLEMENT (the account owner excepted); 400 `body` LENGTH; 404 unknown; 409 `status` NOT_DRAFT, `expected_version` STALE_VERSION.", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn change_eos_settlement_remark(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementRemarkPath>,
    ApiJson(input): ApiJson<SettlementRemarkUpdate>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_remarks::change(
            &module(&state),
            &caller,
            &meta,
            (path.settlement_id, path.remark_id),
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/eos/settlements/{settlement_id}/remarks/{remark_id}",
    tag = "eos",
    operation_id = "deleteEosSettlementRemark",
    params(SettlementRemarkPath, PartVersionQuery),
    responses(
        (status = 200, description = "The DRAFT without the remark. Its files go with it. 400 `settlement_id` OWN_SETTLEMENT (the account owner excepted); 404 unknown; 409 `status` NOT_DRAFT, `expected_version` STALE_VERSION.", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_eos_settlement_remark(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementRemarkPath>,
    ApiQuery(query): ApiQuery<PartVersionQuery>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_remarks::delete(
            &module(&state),
            &caller,
            &meta,
            (path.settlement_id, path.remark_id),
            query.expected_version,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/payment",
    tag = "eos",
    operation_id = "recordEosSettlementPayment",
    params(SettlementPath),
    request_body = SettlementPaymentInput,
    responses(
        (status = 200, description = "The settlement with its recorded payment (its whole net amount; the system records, it sends no money). 400 `settlement_id` OWN_SETTLEMENT, `method` CASH_NOT_EXEMPT / NOT_OFFERED, bad fields; 409 `status` NOT_CONFIRMED, `payment` ALREADY_PAID, `net_amount` NOTHING_TO_PAY, `idempotency_key` KEY_REUSED.", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn record_eos_settlement_payment(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
    ApiJson(input): ApiJson<SettlementPaymentInput>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_payments::record(
            &module(&state),
            &caller,
            &meta,
            path.settlement_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/payment/reversal",
    tag = "eos",
    operation_id = "reverseEosSettlementPayment",
    params(SettlementPath),
    request_body = SettlementPaymentReversalInput,
    responses(
        (status = 200, description = "The settlement without a payment: the wrong record is kept under `payment_reversals` with who, when and why, and the right payment can be recorded. Corrects the record only: no money moves, the settlement stays CONFIRMED. 400 `reason` REQUIRED / LENGTH, `settlement_id` OWN_SETTLEMENT, `payment_id` NOT_FOUND (no payment of this settlement); 409 `payment_id` ALREADY_REVERSED, OTHER_OPEN_CASE (the exit case closed on this payment cannot open again while the employee has another open one), `idempotency_key` KEY_REUSED. The exit case of the settlement is IN_PROGRESS again.", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn reverse_eos_settlement_payment(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
    ApiJson(input): ApiJson<SettlementPaymentReversalInput>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlement_payments::reverse(
            &module(&state),
            &caller,
            &meta,
            path.settlement_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/submit",
    tag = "eos",
    operation_id = "submitEosSettlement",
    params(SettlementPath),
    responses(
        (status = 200, description = "The settlement, recalculated and PENDING_APPROVAL (a person confirms it in the approvals inbox). Nothing is sent and nothing of the recalculation is stored when it is refused: 409 `custody` CUSTODY_OUTSTANDING; `wage` NO_CONTRACT (no contract covers his last working day) or FORMULA_STOPPED (a formula of his pay cannot be worked out for him); `rules` RULES_BELOW_LAW (a value in the rules version of his last working day is below the legal minimum: the values, their articles and what to do in the message; when that version starts on the last working day itself it is corrected for that day, T-0290); `exit_lines` CONFIRMATION_OUTDATED (an amount HR confirmed on the exit lines changed since, or an earlier change took the notice deduction back and HR has not answered, warning NOTICE_CONFIRMATION_TAKEN_BACK: recalculate, read the new amounts, set the exit lines again); `exit_lines` NOTICE_AND_COMPENSATION_BOTH (both lines, not confirmed); `award` / `leave` EDIT_OUTDATED (set by hand for another calculated amount); `salary_months` SALARY_NOT_CALCULATED (a month of the last salary has a `problem` and is not left out) or SALARY_CHANGED (one is not worth what the draft says: recalculate and read it); `open_leaves` LEAVE_NOT_APPLIED (a leave was decided and is being applied: try again in a moment) or OPEN_LEAVES_WAITING (one waits for an answer: decide or withdraw it first); `month` PAYROLL_BUSY (a payroll run or a leave of his is being worked on: try again); NOT_DRAFT. 400 `settlement_id` OWN_SETTLEMENT: nobody sends his own, the account owner excepted.", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn submit_eos_settlement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::submit(&module(&state), &caller, &meta, path.settlement_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/settlements/{settlement_id}/cancel",
    tag = "eos",
    operation_id = "cancelEosSettlement",
    params(SettlementPath),
    responses(
        (status = 200, description = "The settlement, CANCELLED (drafts only).", body = Settlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn cancel_eos_settlement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SettlementPath>,
) -> Result<ApiJson<Settlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::cancel(&module(&state), &caller, &meta, path.settlement_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/eos/settlements/{settlement_id}/document",
    tag = "eos",
    operation_id = "getEosSettlementDocument",
    params(SettlementPath),
    responses(
        (status = 200, description = "The data of the printable settlement (PDF rendered by the client).", body = SettlementDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_eos_settlement_document(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SettlementPath>,
) -> Result<ApiJson<SettlementDocument>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::settlements::document(&module(&state), &caller, path.settlement_id).await?,
    ))
}

// --- T-0152 exit cases ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ExitCasePath {
    pub case_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct ExitEmployeePath {
    pub employee_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ExitCaseQuery {
    #[param(inline)]
    pub status: Option<ExitCaseStatus>,
    pub employee_id: Option<Uuid>,
    /// One or more, separated by commas; a case in any of them is listed: LAST_DAY_THIS_WEEK (the last working day is in this week of the company, not cancelled), WAITING_TO_START (DRAFT), UNDER_WAY (IN_PROGRESS), COMPLETED, CANCELLED. 400 INVALID_VALUE.
    pub group: Option<String>,
    /// Part of the name or the employee number (at most 100 characters, TOO_LONG).
    pub q: Option<String>,
    /// Last working day on or after this day (`YYYY-MM-DD`).
    #[param(value_type = Option<String>, format = Date)]
    pub last_day_from: Option<CivilDate>,
    /// Last working day on or before this day (`YYYY-MM-DD`); 400 BEFORE_FROM.
    #[param(value_type = Option<String>, format = Date)]
    pub last_day_to: Option<CivilDate>,
    /// One or more legal reasons (`ExitCase.legal_reason`), separated by commas. 400 INVALID_VALUE.
    pub legal_reason: Option<String>,
    /// Who ended it: one or more of EMPLOYEE, EMPLOYER, BOTH, NONE, separated by commas. 400 INVALID_VALUE.
    pub initiated_by: Option<String>,
    /// State of the settlement the case shows: one or more of NONE (there is none yet), DRAFT, PENDING_APPROVAL, CONFIRMED, CANCELLED, separated by commas. 400 INVALID_VALUE.
    pub settlement: Option<String>,
    /// HR: opened by HR. RESIGNATION: by the employee's own resignation request.
    #[param(inline)]
    pub source: Option<ExitCaseSource>,
    /// Where he is now, or was when he left.
    pub legal_entity_id: Option<Uuid>,
    /// The unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
    pub work_location_id: Option<Uuid>,
    pub position_id: Option<Uuid>,
    pub business_unit_id: Option<Uuid>,
    /// The pay group that pays him in the month of his last working day.
    pub pay_group_id: Option<Uuid>,
    /// As `ExitCase.overdue`.
    pub overdue: Option<bool>,
    /// Default CREATED. NAME_AR, NAME_EN: the full name. PROGRESS: the part of his tasks that is done (`tasks`), cases without tasks last either way.
    #[param(inline)]
    pub sort: Option<ExitCaseSort>,
    /// Default DESC.
    #[param(inline)]
    pub order: Option<SettlementOrder>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page, with the same filters, sort and order; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/eos/exit-cases",
    tag = "eos",
    operation_id = "listExitCases",
    params(ExitCaseQuery),
    responses(
        (status = 200, description = "Exit cases, newest first unless `sort` says otherwise (no internal reason, no history), with how many there are in each group.", body = ExitCasePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_exit_cases(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ExitCaseQuery>,
) -> Result<ApiJson<ExitCasePage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let mut filter = ExitCaseFilter {
        status: query.status,
        groups: exit_list::parse_groups(query.group.as_deref())?,
        employee_id: query.employee_id,
        q: query.q,
        last_day_from: query.last_day_from,
        last_day_to: query.last_day_to,
        legal_reasons: exit_list::parse_legal_reasons(query.legal_reason.as_deref())?,
        initiated_by: exit_list::parse_initiators(query.initiated_by.as_deref())?,
        settlement: exit_list::parse_settlement(query.settlement.as_deref())?,
        source: query.source,
        legal_entity_id: query.legal_entity_id,
        org_unit_id: query.org_unit_id,
        work_location_id: query.work_location_id,
        position_id: query.position_id,
        business_unit_id: query.business_unit_id,
        pay_group_id: query.pay_group_id,
        overdue: query.overdue,
        sort: query.sort.unwrap_or_default(),
        order: query.order.unwrap_or_default(),
        progress: HashMap::new(),
    };
    let caller = caller(&state, principal);
    if filter.sort == ExitCaseSort::Progress {
        let ids = exit_list::ids(&module(&state), &caller, &filter).await?;
        filter.progress = task_progress(&state, &caller, &ids).await?;
    }
    let mut found = exit_list::list(&module(&state), &caller, &filter, &page).await?;
    with_tasks(&state, &caller, &mut found.items).await?;
    Ok(ApiJson(found))
}

/// How far the tasks of the cases are; a case without tasks is not in it. The caller may read the cases.
async fn task_progress(
    state: &AppState,
    caller: &Caller<'_>,
    cases: &[Uuid],
) -> Result<HashMap<Uuid, ExitTaskProgress>, ApiError> {
    let tasks = super::tasks::module(state);
    let found = tasks::runs::progress_of_sources(&tasks, &caller.principal.tenant, cases).await?;
    let of = |(case, progress): (Uuid, tasks::model::TaskProgress)| {
        let (done, total) = (progress.done, progress.total);
        (case, ExitTaskProgress { done, total })
    };
    Ok(found.into_iter().map(of).collect())
}

/// Adds how far the tasks of the cases are. The caller may read the cases.
async fn with_tasks(
    state: &AppState,
    caller: &Caller<'_>,
    cases: &mut [ExitCase],
) -> Result<(), ApiError> {
    let ids: Vec<Uuid> = cases.iter().map(|case| case.id).collect();
    let progress = task_progress(state, caller, &ids).await?;
    for case in cases {
        case.tasks = progress.get(&case.id).copied();
    }
    Ok(())
}

#[utoipa::path(
    post,
    path = "/v1/eos/exit-cases",
    tag = "eos",
    operation_id = "createExitCase",
    request_body = ExitCaseInput,
    responses(
        (status = 201, description = "The new DRAFT case with its notice, payment deadline and warnings (409 OPEN_CASE when the employee has an open case).", body = ExitCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_exit_case(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<ExitCaseInput>,
) -> Result<(StatusCode, ApiJson<ExitCase>), ApiError> {
    let caller = caller(&state, principal);
    let created = eos::exit_cases::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    get,
    path = "/v1/eos/exit-cases/{case_id}",
    tag = "eos",
    operation_id = "getExitCase",
    params(ExitCasePath),
    responses(
        (status = 200, description = "The case with its history.", body = ExitCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_exit_case(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<ExitCasePath>,
) -> Result<ApiJson<ExitCase>, ApiError> {
    let caller = caller(&state, principal);
    let mut found = eos::exit_cases::get(&module(&state), &caller, path.case_id).await?;
    with_tasks(&state, &caller, std::slice::from_mut(&mut found)).await?;
    Ok(ApiJson(found))
}

#[utoipa::path(
    patch,
    path = "/v1/eos/exit-cases/{case_id}",
    tag = "eos",
    operation_id = "updateExitCase",
    params(ExitCasePath),
    request_body = ExitCasePatch,
    responses(
        (status = 200, description = "The changed case; a new reason or last day of a confirmed case recalculates its settlement draft (409 STALE_VERSION, NOT_OPEN, SETTLEMENT_PENDING).", body = ExitCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_exit_case(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ExitCasePath>,
    ApiJson(input): ApiJson<ExitCasePatch>,
) -> Result<ApiJson<ExitCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::exit_cases::update(&module(&state), &caller, &meta, path.case_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/exit-cases/{case_id}/confirm",
    tag = "eos",
    operation_id = "confirmExitCase",
    params(ExitCasePath),
    request_body = ExitConfirmInput,
    responses(
        (status = 200, description = "The case IN_PROGRESS with its settlement draft (400 a date the reason needs; 409 LAST_ADMIN, OPEN_SETTLEMENT, STALE_VERSION, NOT_DRAFT).", body = ExitCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn confirm_exit_case(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ExitCasePath>,
    ApiJson(input): ApiJson<ExitConfirmInput>,
) -> Result<ApiJson<ExitCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::exit_cases::confirm(&module(&state), &caller, &meta, path.case_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/exit-cases/{case_id}/cancel",
    tag = "eos",
    operation_id = "cancelExitCase",
    params(ExitCasePath),
    request_body = ExitCancelInput,
    responses(
        (status = 200, description = "The case CANCELLED, its settlement draft too (409 AFTER_LAST_DAY, ALREADY_ACCEPTED, WITHDRAWAL_CLOSED, SETTLEMENT_PENDING, SETTLEMENT_CONFIRMED). The case of an approved resignation request is cancelled only as WITHDRAWN with a note (400 `note` REQUIRED), at any time; another reason: 409 `reason` RESIGNATION_APPROVED_NEEDS_CASE.", body = ExitCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn cancel_exit_case(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ExitCasePath>,
    ApiJson(input): ApiJson<ExitCancelInput>,
) -> Result<ApiJson<ExitCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::exit_cases::cancel(&module(&state), &caller, &meta, path.case_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/eos/exit-cases/{case_id}/close",
    tag = "eos",
    operation_id = "closeExitCase",
    params(ExitCasePath),
    request_body = ExitCloseInput,
    responses(
        (status = 200, description = "The case COMPLETED by hand, because the employee owes the company: the net of his confirmed settlement is below 0 (`employee_owes`), so no payment will close it. Every other case closes by itself, when its payment is recorded or when its settlement is confirmed with nothing to pay, and opens again when that payment is undone. A case that is settled and still open (the release before this one did not close it) is taken too. 400 `note` LENGTH; 403 `employee_id` SELF_EXIT_CASE; 409 `version` STALE_VERSION, `status` NOT_OPEN, `settlement` NOTHING_OWED. Needs eos.exit.manage.", body = ExitCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn close_exit_case(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ExitCasePath>,
    ApiJson(input): ApiJson<ExitCloseInput>,
) -> Result<ApiJson<ExitCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::exit_close::close(&module(&state), &caller, &meta, path.case_id, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/exit-case",
    tag = "eos",
    operation_id = "getEmployeeExitCase",
    params(ExitEmployeePath),
    responses(
        (status = 200, description = "The employee's open exit case, else the completed one he left with, with its history (404 when there is none).", body = ExitCase),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_employee_exit_case(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<ExitEmployeePath>,
) -> Result<ApiJson<ExitCase>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        eos::exit_cases::open_of_employee(&module(&state), &caller, path.employee_id).await?,
    ))
}
