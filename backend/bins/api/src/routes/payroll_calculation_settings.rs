//! Payroll calculation settings (T-0251 S1, migration 0114): the company default at
//! `/v1/payroll/calculation-settings` and the value of one pay group at
//! `/v1/payroll/pay-groups/{pay_group_id}/calculation-settings`. Thin HTTP layer over
//! `payroll::calculation_settings`.

use axum::extract::State;
use payroll::calculation_settings::{
    self, CalculationPreview, CalculationPreviewInput, CalculationSettings,
    CalculationSettingsInput,
};

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath};
use crate::routes::AppState;
use crate::routes::payroll::module;
use crate::routes::payroll_pay_groups::PayGroupPath;

fn caller(state: &AppState, principal: access::Principal) -> access::Caller<'_> {
    access::Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[utoipa::path(
    get,
    path = "/v1/payroll/calculation-settings",
    tag = "payroll",
    operation_id = "getPayrollCalculationSettings",
    responses(
        (status = 200, description = "The payroll calculation settings of the company (the default of every pay group that states nothing): the day basis and the proration the next run opened will take, whether each is stated or the built-in value, and the values that can be chosen. Needs payroll.run.read.", body = CalculationSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_calculation_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<CalculationSettings>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        calculation_settings::get(&module(&state), &caller, None).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/payroll/calculation-settings",
    tag = "payroll",
    operation_id = "setPayrollCalculationSettings",
    request_body = CalculationSettingsInput,
    responses(
        (status = 200, description = "The settings after the change. What the company states replaces what it stated; a value that is null or left out is not stated (the built-in value holds). The runs opened after the change take it. A run that is open (DRAFT or CALCULATED) and was never locked takes the new `day_basis` and `proration` too (T-0286): one not calculated yet has them at once, a calculated one is marked `needs_recalculation` and takes them when it is calculated again; `open_runs` names them, so say them before saving. Every other run keeps the values of its own (`PayrollRun.day_rules`), and so does every run for the other settings. 400 `day_basis` / `proration` NOT_OFFERED for a value outside `offered_day_bases` / `offered_prorations`. 400 `worked_days` NOT_OFFERED for one that is not offered or stated without BY_PARTS, and `proration` PAIR_NOT_OFFERED for BY_PARTS with a day basis of 24 or 26 days, also of a pay group that follows this scope (T-0287). 409 `expected_version` STALE_VERSION when somebody changed the settings since they were read: read them again. Needs payroll.component.manage. Audited with the old and the new value.", body = CalculationSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_payroll_calculation_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<CalculationSettingsInput>,
) -> Result<ApiJson<CalculationSettings>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        calculation_settings::set(&module(&state), &caller, &meta, None, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/pay-groups/{pay_group_id}/calculation-settings",
    tag = "payroll",
    operation_id = "getPayGroupCalculationSettings",
    params(PayGroupPath),
    responses(
        (status = 200, description = "The payroll calculation settings of one pay group: the values its next run will take, each marked as inherited when the group states nothing (it then follows the company default), and the values that can be chosen. 404 unknown group. Needs payroll.run.read.", body = CalculationSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_pay_group_calculation_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayGroupPath>,
) -> Result<ApiJson<CalculationSettings>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        calculation_settings::get(&module(&state), &caller, Some(path.pay_group_id)).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/payroll/pay-groups/{pay_group_id}/calculation-settings",
    tag = "payroll",
    operation_id = "setPayGroupCalculationSettings",
    params(PayGroupPath),
    request_body = CalculationSettingsInput,
    responses(
        (status = 200, description = "The settings of the group after the change. What the group states replaces what it stated; a value that is null or left out is inherited from the company default. The runs of the group opened after the change take it, and the open ones never locked take the new `day_basis` and `proration` as in `/v1/payroll/calculation-settings` (T-0286); every other run keeps the values of its own, and no other group changes. 404 unknown group; 400 `day_basis` / `proration` NOT_OFFERED. 400 `worked_days` NOT_OFFERED for one that is not offered or stated without BY_PARTS, and `proration` PAIR_NOT_OFFERED for BY_PARTS with a day basis of 24 or 26 days, also of a pay group that follows this scope (T-0287). 409 `expected_version` STALE_VERSION when somebody changed the settings since they were read: read them again. Needs payroll.component.manage. Audited with the old and the new value.", body = CalculationSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_pay_group_calculation_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayGroupPath>,
    ApiJson(input): ApiJson<CalculationSettingsInput>,
) -> Result<ApiJson<CalculationSettings>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        calculation_settings::set(
            &module(&state),
            &caller,
            &meta,
            Some(path.pay_group_id),
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/calculation-settings/preview",
    tag = "payroll",
    operation_id = "previewPayrollCalculationSettings",
    request_body = CalculationPreviewInput,
    responses(
        (status = 200, description = "Examples of what a day basis, a part month and a way to count the worked days pay (T-0287): who joins on the 2nd, the 16th or the last day, who leaves on the 1st, the 15th or the last day but one, a day of unpaid leave and a full month, in months of 28, 30 and 31 days, worked out by the calculation of a run without social insurance. It saves nothing. 400 `day_basis` / `proration` / `worked_days` NOT_OFFERED, `proration` PAIR_NOT_OFFERED (BY_PARTS with 24 or 26 days), `monthly_wage` RANGE; 404 unknown group. Needs payroll.run.read, or with `pay_group_id` a role in that group.", body = CalculationPreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_payroll_calculation_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiJson(input): ApiJson<CalculationPreviewInput>,
) -> Result<ApiJson<CalculationPreview>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        calculation_settings::preview(&module(&state), &caller, &input).await?,
    ))
}
