//! `/v1/tenancy/*`: company profile, legal entities, company settings, feature flags (T-0092).
//! Thin HTTP layer: every rule (permission first, validation, audit in the same transaction)
//! lives in the `tenancy` crate. Every endpoint needs an authenticated caller (401 otherwise) and a
//! permission (403 otherwise).

use access::Caller;
use axum::extract::State;
use axum::http::StatusCode;
use kernel::PageRequest;
use serde::{Deserialize, Serialize};
use tenancy::flags::FeatureFlagView;
use tenancy::legal_entities::{LegalEntity, LegalEntityInput, LegalEntityPage, PayrollIbanInput};
use tenancy::profile::{CompanyProfile, CompanyProfileUpdate};
use tenancy::settings::{SettingChange, SettingView};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

/// The `limit` / `cursor` query parameters of a list endpoint (ADR-0005 rule 2).
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PageQuery {
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct LegalEntityPath {
    pub legal_entity_id: Uuid,
}

/// The company settings (spec §7), each with its default.
#[derive(Debug, Serialize, ToSchema)]
pub struct CompanySettingsResponse {
    pub settings: Vec<SettingView>,
}

/// Changes to apply atomically (all or none). `value: null` restores the default.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CompanySettingsUpdate {
    pub changes: Vec<SettingChange>,
}

/// The tenant's feature flags with their effective values.
#[derive(Debug, Serialize, ToSchema)]
pub struct FeatureFlagsResponse {
    pub flags: Vec<FeatureFlagView>,
}

#[utoipa::path(
    get,
    path = "/v1/tenancy/company-profile",
    tag = "tenancy",
    operation_id = "getCompanyProfile",
    responses(
        (status = 200, description = "The company profile.", body = CompanyProfile),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_company_profile(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<CompanyProfile>, ApiError> {
    let profile =
        tenancy::profile::get_profile(&state.database, &caller(&state, principal)).await?;
    Ok(ApiJson(profile))
}

#[utoipa::path(
    put,
    path = "/v1/tenancy/company-profile",
    tag = "tenancy",
    operation_id = "updateCompanyProfile",
    request_body = CompanyProfileUpdate,
    responses(
        (status = 200, description = "The updated company profile.", body = CompanyProfile),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_company_profile(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(update): ApiJson<CompanyProfileUpdate>,
) -> Result<ApiJson<CompanyProfile>, ApiError> {
    let profile = tenancy::profile::update_profile(
        &state.database,
        &caller(&state, principal),
        &meta,
        &update,
    )
    .await?;
    Ok(ApiJson(profile))
}

#[utoipa::path(
    get,
    path = "/v1/tenancy/legal-entities",
    tag = "tenancy",
    operation_id = "listLegalEntities",
    params(PageQuery),
    responses(
        (status = 200, description = "A page of legal entities, oldest first.", body = LegalEntityPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_legal_entities(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<LegalEntityPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let entities =
        tenancy::legal_entities::list(&state.database, &caller(&state, principal), &page).await?;
    Ok(ApiJson(entities))
}

#[utoipa::path(
    post,
    path = "/v1/tenancy/legal-entities",
    tag = "tenancy",
    operation_id = "createLegalEntity",
    request_body = LegalEntityInput,
    responses(
        (status = 201, description = "The created legal entity.", body = LegalEntity),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_legal_entity(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<LegalEntityInput>,
) -> Result<(StatusCode, ApiJson<LegalEntity>), ApiError> {
    let entity =
        tenancy::legal_entities::create(&state.database, &caller(&state, principal), &meta, &input)
            .await?;
    Ok((StatusCode::CREATED, ApiJson(entity)))
}

#[utoipa::path(
    get,
    path = "/v1/tenancy/legal-entities/{legal_entity_id}",
    tag = "tenancy",
    operation_id = "getLegalEntity",
    params(LegalEntityPath),
    responses(
        (status = 200, description = "The legal entity.", body = LegalEntity),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_legal_entity(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LegalEntityPath>,
) -> Result<ApiJson<LegalEntity>, ApiError> {
    let entity = tenancy::legal_entities::get(
        &state.database,
        &caller(&state, principal),
        path.legal_entity_id,
    )
    .await?;
    Ok(ApiJson(entity))
}

#[utoipa::path(
    put,
    path = "/v1/tenancy/legal-entities/{legal_entity_id}",
    tag = "tenancy",
    operation_id = "updateLegalEntity",
    params(LegalEntityPath),
    request_body = LegalEntityInput,
    responses(
        (status = 200, description = "The updated legal entity.", body = LegalEntity),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_legal_entity(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LegalEntityPath>,
    ApiJson(input): ApiJson<LegalEntityInput>,
) -> Result<ApiJson<LegalEntity>, ApiError> {
    let entity = tenancy::legal_entities::update(
        &state.database,
        &caller(&state, principal),
        &meta,
        path.legal_entity_id,
        &input,
    )
    .await?;
    Ok(ApiJson(entity))
}

#[utoipa::path(
    put,
    path = "/v1/tenancy/legal-entities/{legal_entity_id}/payroll-iban",
    tag = "tenancy",
    operation_id = "setLegalEntityPayrollIban",
    params(LegalEntityPath),
    request_body = PayrollIbanInput,
    responses(
        (status = 200, description = "The legal entity with its payroll IBAN recorded (or cleared with null): the account the Saudi WPS bank file debits (`[BANK-ACC]`). Sealed with the tenant keyring; every read shows only `payroll_iban_last4`. Needs platform.company.update; 404 unknown entity; 400 `payroll_iban` INVALID_FORMAT (a Saudi IBAN: SA + 22 digits with valid check digits). Audited (tenancy.legal_entity.payroll_iban.update: recorded before / after, never the number).", body = LegalEntity),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_legal_entity_payroll_iban(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LegalEntityPath>,
    ApiJson(input): ApiJson<PayrollIbanInput>,
) -> Result<ApiJson<LegalEntity>, ApiError> {
    let entity = tenancy::legal_entities::set_payroll_iban(
        &state.database,
        &caller(&state, principal),
        state.keyring.as_deref(),
        &meta,
        path.legal_entity_id,
        &input,
    )
    .await?;
    Ok(ApiJson(entity))
}

#[utoipa::path(
    get,
    path = "/v1/tenancy/settings",
    tag = "tenancy",
    operation_id = "getCompanySettings",
    responses(
        (status = 200, description = "Every company setting with its default.", body = CompanySettingsResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<CompanySettingsResponse>, ApiError> {
    let settings = settingshub::settings(
        &crate::routes::settings::hub_module(&state),
        &caller(&state, principal),
    )
    .await?;
    Ok(ApiJson(CompanySettingsResponse { settings }))
}

#[utoipa::path(
    patch,
    path = "/v1/tenancy/settings",
    tag = "tenancy",
    operation_id = "updateCompanySettings",
    request_body = CompanySettingsUpdate,
    responses(
        (status = 200, description = "Every company setting after the change.", body = CompanySettingsResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(update): ApiJson<CompanySettingsUpdate>,
) -> Result<ApiJson<CompanySettingsResponse>, ApiError> {
    let caller = caller(&state, principal);
    tenancy::settings::update_settings(&state.database, &caller, &meta, &update.changes).await?;
    // A leave setting changed: the leave year-end job writes the year ends from now on (T-0116 q669-2).
    leave::years::settings_changed(
        &crate::routes::leave::module(&state),
        &caller.principal.tenant,
        update.changes.iter().map(|change| change.key.as_str()),
    )
    .await;
    // A punch reminder was switched on or off: its per-minute job follows (T-0265).
    attendance::punch_reminders::settings_changed(
        &crate::routes::time::module(&state),
        &caller.principal.tenant,
        update.changes.iter().map(|change| change.key.as_str()),
    )
    .await;
    // The answer lists only the groups the caller may read, like the GET (T-0146).
    let settings =
        settingshub::settings(&crate::routes::settings::hub_module(&state), &caller).await?;
    Ok(ApiJson(CompanySettingsResponse { settings }))
}

#[utoipa::path(
    get,
    path = "/v1/tenancy/feature-flags",
    tag = "tenancy",
    operation_id = "listFeatureFlags",
    responses(
        (status = 200, description = "The tenant's feature flags.", body = FeatureFlagsResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_feature_flags(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<FeatureFlagsResponse>, ApiError> {
    let flags = tenancy::flags::list_flags(&state.database, &caller(&state, principal)).await?;
    Ok(ApiJson(FeatureFlagsResponse { flags }))
}
