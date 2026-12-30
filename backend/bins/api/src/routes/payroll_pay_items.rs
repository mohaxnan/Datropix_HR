//! The pay items of the company (T-0280 S2, migration 0129): `/v1/payroll/pay-items`. Thin HTTP layer over
//! `payroll::pay_items`.

use axum::extract::State;
use axum::http::StatusCode;
use payroll::pay_items::{self, PayItem, PayItemInput, PayItemKind, PayItemList, PayItemPatch};
use serde::Deserialize;
use utoipa::IntoParams;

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
        pay_items::list(&module(&state), &caller, query.kind).await?,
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
        (status = 200, description = "The item after the change.", body = PayItem),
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
        (status = 204, description = "Deleted."),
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
