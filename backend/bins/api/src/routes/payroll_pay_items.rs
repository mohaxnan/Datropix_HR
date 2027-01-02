//! The pay items of the company (T-0280 S2, migration 0129) and how each is set for the company or a pay group (S3a,
//! migration 0131): `/v1/payroll/pay-items`. Thin HTTP layer over `payroll::pay_items` and `payroll::item_settings`.

use axum::extract::State;
use axum::http::StatusCode;
use payroll::item_settings::{
    self, FormulaCheck, FormulaCheckInput, FormulaWords, PayItemSetting, PayItemSettingInput,
};
use payroll::pay_items::{self, PayItem, PayItemInput, PayItemKind, PayItemList, PayItemPatch};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::payroll::module;

fn caller(state: &AppState, principal: access::Principal) -> access::Caller<'_> {
    access::Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayItemQuery {
    /// Only the items of this kind.
    #[param(inline)]
    pub kind: Option<PayItemKind>,
    /// Adds to each item how it stands for this pay group (`pay_group_setting`).
    pub pay_group_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PayItemPath {
    /// `kind` of the item: a code is unique within its kind.
    #[param(inline)]
    pub kind: PayItemKind,
    /// `code` of the item.
    pub code: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct DeletePayItemQuery {
    /// The `version` that was read.
    pub expected_version: i32,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/pay-items",
    tag = "payroll",
    operation_id = "listPayItems",
    params(PayItemQuery),
    responses(
        (status = 200, description = "The items with their state and use. Needs payroll.run.read.", body = PayItemList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_pay_items(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PayItemQuery>,
) -> Result<ApiJson<PayItemList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        pay_items::list(&module(&state), &caller, query.kind, query.pay_group_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/pay-items",
    tag = "payroll",
    operation_id = "createPayItem",
    request_body = PayItemInput,
    responses(
        (status = 201, description = "The new item, in use.", body = PayItem),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_pay_item(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<PayItemInput>,
) -> Result<(StatusCode, ApiJson<PayItem>), ApiError> {
    let caller = caller(&state, principal);
    let created = pay_items::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    patch,
    path = "/v1/payroll/pay-items/{kind}/{code}",
    tag = "payroll",
    operation_id = "updatePayItem",
    params(PayItemPath),
    request_body = PayItemPatch,
    responses(
        (status = 200, description = "The item after the change. 409 `stopped` SWITCH_LOCKED while nothing fills the item (`switch_lock`); for housing IN_CONTRACTS while somebody has it in his contract, with the detail `employee_count` (the number as code); for business trips IN_OPEN_TRIPS while trips wait for a decision or a run, with `trip_count`.", body = PayItem),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_pay_item(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayItemPath>,
    ApiJson(input): ApiJson<PayItemPatch>,
) -> Result<ApiJson<PayItem>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        pay_items::update(&module, &caller, &meta, path.kind, &path.code, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/payroll/pay-items/{kind}/{code}",
    tag = "payroll",
    operation_id = "deletePayItem",
    params(PayItemPath, DeletePayItemQuery),
    responses(
        (status = 204, description = "Deleted; a ready item is off the list and in `removed_items`. 409 `code` ITEM_USED when it was ever used, with the details `employee_count` and `run_count` (the number as code; not sent when it is 0) and `instead` SWITCH_OFF while it can be switched off; READY_ITEM, CONTRACT_ITEM, SWITCH_LOCKED, NAME_JOINED, IN_OPEN_TRIPS, IN_FORMULA; `expected_version` STALE_VERSION."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_pay_item(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayItemPath>,
    ApiQuery(query): ApiQuery<DeletePayItemQuery>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    let version = query.expected_version;
    pay_items::delete(
        &module(&state),
        &caller,
        &meta,
        path.kind,
        &path.code,
        version,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/v1/payroll/pay-items/{kind}/{code}/restore",
    tag = "payroll",
    operation_id = "restorePayItem",
    params(PayItemPath),
    responses(
        (status = 200, description = "The ready item is on the list again, switched on. Needs payroll.component.manage. 404 when it is not in `removed_items`.", body = PayItem),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn restore_pay_item(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayItemPath>,
) -> Result<ApiJson<PayItem>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        pay_items::restore(&module, &caller, &meta, path.kind, &path.code).await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayItemSettingQuery {
    /// The setting of this pay group. Left out: the company's.
    pub pay_group_id: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/pay-items/{kind}/{code}/setting",
    tag = "payroll",
    operation_id = "getPayItemSetting",
    params(PayItemPath, PayItemSettingQuery),
    responses(
        (status = 200, description = "What is in force there, and which of it is inherited. Needs payroll.run.read.", body = PayItemSetting),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_pay_item_setting(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayItemPath>,
    ApiQuery(query): ApiQuery<PayItemSettingQuery>,
) -> Result<ApiJson<PayItemSetting>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        item_settings::get(&module, &caller, path.kind, &path.code, query.pay_group_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/payroll/pay-items/{kind}/{code}/setting",
    tag = "payroll",
    operation_id = "setPayItemSetting",
    params(PayItemPath, PayItemSettingQuery),
    request_body = PayItemSettingInput,
    responses(
        (status = 200, description = "What is in force now.", body = PayItemSetting),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_pay_item_setting(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayItemPath>,
    ApiQuery(query): ApiQuery<PayItemSettingQuery>,
    ApiJson(input): ApiJson<PayItemSettingInput>,
) -> Result<ApiJson<PayItemSetting>, ApiError> {
    let caller = caller(&state, principal);
    let item = (path.kind, path.code.as_str());
    let module = module(&state);
    Ok(ApiJson(
        item_settings::set(&module, &caller, &meta, item, query.pay_group_id, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/pay-items/{kind}/{code}/formula-variables",
    tag = "payroll",
    operation_id = "listFormulaVariables",
    params(PayItemPath),
    responses(
        (status = 200, description = "What a formula of this item may be made of. Needs payroll.run.read.", body = FormulaWords),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_formula_variables(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayItemPath>,
) -> Result<ApiJson<FormulaWords>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        item_settings::words(&module(&state), &caller, path.kind, &path.code).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/pay-items/{kind}/{code}/formula-check",
    tag = "payroll",
    operation_id = "checkPayItemFormula",
    params(PayItemPath),
    request_body = FormulaCheckInput,
    responses(
        (status = 200, description = "Every problem of the formula and the rule in words. Nothing is saved.", body = FormulaCheck),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn check_pay_item_formula(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayItemPath>,
    ApiJson(input): ApiJson<FormulaCheckInput>,
) -> Result<ApiJson<FormulaCheck>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        item_settings::check(&module(&state), &caller, path.kind, &path.code, &input).await?,
    ))
}
