//! `/v1/me/notifications/*` and `/v1/alerts/settings` (T-0130). Thin HTTP layer: every rule lives
//! in the `alerts` crate. Notifications are the caller's own (`alerts.notification.read_own`, own rows only); the
//! settings need `platform.settings.read` / `platform.settings.update`. Every endpoint needs an
//! authenticated caller.

use std::sync::Arc;

use access::Caller;
use alerts::Alerts;
use alerts::inbox::{NotificationFilter, NotificationPage, NotificationUnreadCount};
use alerts::settings::AlertSettings;
use axum::extract::State;
use axum::http::StatusCode;
use kernel::{PageRequest, SystemClock};
use serde::Deserialize;
use utoipa::IntoParams;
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

fn module(state: &AppState) -> Alerts {
    Alerts::new(
        state.database.clone(),
        Arc::new(SystemClock),
        Arc::new(people::directory::PeopleDirectory),
    )
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct NotificationPath {
    pub notification_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct NotificationQuery {
    /// Only notifications you have not read yet (default false).
    pub unread_only: Option<bool>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/me/notifications",
    tag = "alerts",
    operation_id = "listMyNotifications",
    params(NotificationQuery),
    responses(
        (status = 200, description = "A page of your notifications, unread first, newest first.", body = NotificationPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_my_notifications(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<NotificationQuery>,
) -> Result<ApiJson<NotificationPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = NotificationFilter {
        unread_only: query.unread_only.unwrap_or(false),
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        alerts::inbox::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/me/notifications/unread-count",
    tag = "alerts",
    operation_id = "getMyUnreadNotificationCount",
    responses(
        (status = 200, description = "Your unread count.", body = NotificationUnreadCount),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_my_unread_notification_count(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<NotificationUnreadCount>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        alerts::inbox::unread_count(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/me/notifications/{notification_id}/read",
    tag = "alerts",
    operation_id = "markMyNotificationRead",
    params(NotificationPath),
    responses(
        (status = 204, description = "Marked as read."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn mark_my_notification_read(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<NotificationPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    alerts::inbox::mark_read(&module(&state), &caller, path.notification_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/v1/me/notifications/read-all",
    tag = "alerts",
    operation_id = "markAllMyNotificationsRead",
    responses(
        (status = 204, description = "All your notifications are read."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn mark_all_my_notifications_read(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    alerts::inbox::mark_all_read(&module(&state), &caller).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/alerts/settings",
    tag = "alerts",
    operation_id = "getAlertSettings",
    responses(
        (status = 200, description = "The alert settings (defaults filled in).", body = AlertSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_alert_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<AlertSettings>, ApiError> {
    let caller = caller(&state, principal);
    let settings = alerts::settings::get(&state.database, &caller).await?;
    register_daily_scan(&state, &principal).await?;
    Ok(ApiJson(settings))
}

#[utoipa::path(
    put,
    path = "/v1/alerts/settings",
    tag = "alerts",
    operation_id = "updateAlertSettings",
    request_body = AlertSettings,
    responses(
        (status = 200, description = "The alert settings after the change.", body = AlertSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_alert_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<AlertSettings>,
) -> Result<ApiJson<AlertSettings>, ApiError> {
    let caller = caller(&state, principal);
    let settings = alerts::settings::update(&state.database, &caller, &meta, &input).await?;
    register_daily_scan(&state, &principal).await?;
    Ok(ApiJson(settings))
}

/// The scan runs in the daily Today job: make sure the company has its schedule (card T-0130 D8).
/// Only after the permission check of the settings call passed.
async fn register_daily_scan(
    state: &AppState,
    principal: &access::Principal,
) -> Result<(), ApiError> {
    today::Today::new(state.database.clone(), Arc::new(SystemClock))
        .register_schedule(&principal.tenant)
        .await?;
    Ok(())
}
