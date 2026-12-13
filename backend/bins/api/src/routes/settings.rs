//! `/v1/settings/*`: the settings hub and the company setup checklist (T-0146, UX spec 08).
//! The company settings themselves stay under `/v1/tenancy/settings`.

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use kernel::SystemClock;
use settingshub::{SettingsHub, SettingsHubModule, SettingsSetup};

use crate::auth::Authenticated;
use crate::error::{ApiError, ErrorResponse};
use crate::extract::ApiJson;
use crate::routes::AppState;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

/// The hub's module handles over the api database.
pub(crate) fn hub_module(state: &AppState) -> SettingsHubModule {
    SettingsHubModule::new(state.database.clone(), Arc::new(SystemClock))
}

#[utoipa::path(
    get,
    path = "/v1/settings/hub",
    tag = "settings",
    operation_id = "getSettingsHub",
    responses(
        (status = 200, description = "The visible sections with their status.", body = SettingsHub),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_settings_hub(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<SettingsHub>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        settingshub::hub(&hub_module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/settings/setup",
    tag = "settings",
    operation_id = "getSettingsSetup",
    responses(
        (status = 200, description = "The checklist.", body = SettingsSetup),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_settings_setup(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<SettingsSetup>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        settingshub::setup(&hub_module(&state), &caller).await?,
    ))
}
