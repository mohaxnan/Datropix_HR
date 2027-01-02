//! `/v1/me/notifications/*`, `/v1/alerts/settings` (T-0130) and the notice e-mails (T-0173):
//! `/v1/alerts/email/settings`, `/v1/alerts/email/test`, the log, its summary and the suppressed members
//! (`alerts.email.manage`), and `/v1/me/email-preferences` (own choices, `alerts.notification.read_own`).
//! Thin HTTP layer: every rule lives in the `alerts` crate. Every endpoint needs an authenticated caller.

use std::sync::Arc;

use access::Caller;
use alerts::Alerts;
use alerts::email::MailPolicy;
use alerts::email::log::{
    EmailLogFilter, EmailLogPage, EmailResent, EmailSummary, EmailSuppressionInput,
    EmailSuppressionList, MemberNames, MemberNamesFuture,
};
use alerts::email::outbox::{EmailPurpose, EmailStatus};
use alerts::email::preferences::{MyEmailPreferences, MyEmailPreferencesUpdate};
use alerts::email::settings::{EmailSettings, EmailSettingsUpdate};
use alerts::email::test_mail::EmailTestQueued;
use alerts::inbox::{NotificationFilter, NotificationPage, NotificationUnreadCount};
use alerts::settings::AlertSettings;
use axum::Extension;
use axum::extract::State;
use axum::http::StatusCode;
use kernel::{CivilDate, PageRequest, SystemClock};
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
    .with_texts(Arc::new(approvals::after_actions::PathTexts))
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

// --- notice e-mails (T-0173 S1) ------------------------------------------------------------------

/// The E9 policy set by `main` (`MAIL_ALLOW_PLAINTEXT`); strict when the layer is missing (tests).
fn mail_policy(policy: Option<Extension<MailPolicy>>) -> MailPolicy {
    policy.map(|Extension(policy)| policy).unwrap_or_default()
}

#[utoipa::path(
    get,
    path = "/v1/alerts/email/settings",
    tag = "alerts",
    operation_id = "getEmailSettings",
    responses(
        (status = 200, description = "The company's e-mail settings. The SMTP password is never returned (`smtp.password_set` only).", body = EmailSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_email_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<EmailSettings>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        alerts::email::settings::get(&state.database, &caller).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/alerts/email/settings",
    tag = "alerts",
    operation_id = "updateEmailSettings",
    request_body = EmailSettingsUpdate,
    responses(
        (status = 200, description = "The e-mail settings after the change. 400 field errors: `smtp.host` FORBIDDEN_ADDRESS / UNRESOLVABLE / INVALID / REQUIRED, `smtp.port` NOT_ALLOWED, `smtp.from_address` / `smtp.reply_to` INVALID, `smtp.password` INVALID / REQUIRED (no new password while host, port, security or username changes), `smtp.username` REQUIRED / INVALID, `kinds[i].kind` UNKNOWN_KIND / DUPLICATE, `transport` NOT_AVAILABLE, `digest_hour` / `weekly_day` OUT_OF_RANGE, `smtp` REQUIRED (sending on without a server).", body = EmailSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_email_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    policy: Option<Extension<MailPolicy>>,
    ApiJson(input): ApiJson<EmailSettingsUpdate>,
) -> Result<ApiJson<EmailSettings>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        alerts::email::settings::update(
            &state.database,
            state.keyring.as_deref(),
            mail_policy(policy),
            &caller,
            &meta,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/alerts/email/test",
    tag = "alerts",
    operation_id = "sendEmailTest",
    responses(
        (status = 202, description = "A test mail to your own sign-in address is queued; the worker sends it with the SAVED settings and writes the result into `smtp.transport_state`. 409 `smtp` NOT_CONFIGURED without a saved server; 429 after 5 tests in an hour.", body = EmailTestQueued),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn send_email_test(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
) -> Result<(StatusCode, ApiJson<EmailTestQueued>), ApiError> {
    let caller = caller(&state, principal);
    let queued = alerts::email::test_mail::request(&state.database, &caller, &meta).await?;
    Ok((StatusCode::ACCEPTED, ApiJson(queued)))
}

#[utoipa::path(
    get,
    path = "/v1/me/email-preferences",
    tag = "alerts",
    operation_id = "getMyEmailPreferences",
    responses(
        (status = 200, description = "Your own e-mail choices and the kinds the company sends by e-mail.", body = MyEmailPreferences),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_my_email_preferences(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<MyEmailPreferences>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        alerts::email::preferences::get(&state.database, &caller).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/me/email-preferences",
    tag = "alerts",
    operation_id = "updateMyEmailPreferences",
    request_body = MyEmailPreferencesUpdate,
    responses(
        (status = 200, description = "Your e-mail choices after the change. 400 `muted_kinds[i]` MANDATORY_KIND / UNKNOWN_KIND / DUPLICATE. The in-app notices are never affected.", body = MyEmailPreferences),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_my_email_preferences(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiJson(input): ApiJson<MyEmailPreferencesUpdate>,
) -> Result<ApiJson<MyEmailPreferences>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        alerts::email::preferences::update(&state.database, &caller, &input).await?,
    ))
}

// --- the e-mail log (T-0173 S2) -------------------------------------------------------------------

/// The log's names: the employee of each membership, through the people module (bins compose modules).
struct PeopleMemberNames;

impl MemberNames for PeopleMemberNames {
    fn names<'a>(
        &'a self,
        tx: &'a mut db::TenantTx,
        memberships: &'a [Uuid],
    ) -> MemberNamesFuture<'a> {
        Box::pin(async move {
            let mut employees = Vec::new();
            for membership in memberships {
                if let Some(employee) =
                    people::directory::employee_of_membership(tx, *membership).await?
                {
                    employees.push((*membership, employee));
                }
            }
            let ids: Vec<Uuid> = employees.iter().map(|(_, employee)| *employee).collect();
            let named =
                alerts::EmployeeNames::names(&people::directory::PeopleDirectory, tx, &ids).await?;
            Ok(employees
                .into_iter()
                .filter_map(|(membership, employee)| {
                    named
                        .iter()
                        .find(|one| one.id == employee)
                        .map(|one| (membership, one.clone()))
                })
                .collect())
        })
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct EmailLogQuery {
    #[param(inline)]
    pub status: Option<EmailStatus>,
    #[param(inline)]
    pub purpose: Option<EmailPurpose>,
    /// Queued on or after this day (`YYYY-MM-DD`, Saudi time).
    #[param(value_type = Option<String>, format = Date)]
    pub from: Option<CivilDate>,
    /// Queued on or before this day (`YYYY-MM-DD`, Saudi time).
    #[param(value_type = Option<String>, format = Date)]
    pub to: Option<CivilDate>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct EmailOutboxPath {
    pub outbox_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct EmailMemberPath {
    pub membership_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/alerts/email/log",
    tag = "alerts",
    operation_id = "listEmailLog",
    params(EmailLogQuery),
    responses(
        (status = 200, description = "The company's e-mails, newest first, with their delivery state as codes (never an address, a subject or the mail server's reply text). Needs `alerts.email.manage`. 400 `from` AFTER_TO.", body = EmailLogPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_email_log(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<EmailLogQuery>,
) -> Result<ApiJson<EmailLogPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = EmailLogFilter {
        status: query.status,
        purpose: query.purpose,
        from: query.from,
        to: query.to,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        alerts::email::log::list(&state.database, &PeopleMemberNames, &caller, filter, &page)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/alerts/email/log/{outbox_id}/resend",
    tag = "alerts",
    operation_id = "resendEmail",
    params(EmailOutboxPath),
    responses(
        (status = 202, description = "A new mail with the same content is queued (`resent_from` = this mail). Only a FAILED or OUTCOME_UNKNOWN mail, not a test mail: else 409 `status` NOT_RESENDABLE; once per mail: 409 `status` ALREADY_RESENT. Needs `alerts.email.manage`. Audited.", body = EmailResent),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn resend_email(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmailOutboxPath>,
) -> Result<(StatusCode, ApiJson<EmailResent>), ApiError> {
    let caller = caller(&state, principal);
    let resent =
        alerts::email::log::resend(&state.database, &caller, &meta, path.outbox_id).await?;
    Ok((StatusCode::ACCEPTED, ApiJson(resent)))
}

#[utoipa::path(
    get,
    path = "/v1/alerts/email/summary",
    tag = "alerts",
    operation_id = "getEmailSummary",
    responses(
        (status = 200, description = "How many members get e-mail and why some do not, and the mails of the last 24 hours. Needs `alerts.email.manage`.", body = EmailSummary),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_email_summary(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<EmailSummary>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        alerts::email::log::summary(&state.database, &caller).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/alerts/email/suppressions",
    tag = "alerts",
    operation_id = "listEmailSuppressions",
    responses(
        (status = 200, description = "Members the system does not mail (a permanent refusal of the address, or marked by HR), newest first. Needs `alerts.email.manage`.", body = EmailSuppressionList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_email_suppressions(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<EmailSuppressionList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        alerts::email::log::suppressions(&state.database, &PeopleMemberNames, &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/alerts/email/suppressions",
    tag = "alerts",
    operation_id = "suppressEmailMember",
    request_body = EmailSuppressionInput,
    responses(
        (status = 200, description = "The member is not mailed any more (HR_MARKED; marking him again changes nothing): his open suppressions. 404 when he is not a member of the company. Needs `alerts.email.manage`. Audited.", body = EmailSuppressionList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn suppress_email_member(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<EmailSuppressionInput>,
) -> Result<ApiJson<EmailSuppressionList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        alerts::email::log::suppress(&state.database, &PeopleMemberNames, &caller, &meta, input)
            .await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/alerts/email/suppressions/{membership_id}",
    tag = "alerts",
    operation_id = "clearEmailSuppression",
    params(EmailMemberPath),
    responses(
        (status = 204, description = "The member is mailed again. 404 when he has no open suppression. Needs `alerts.email.manage`. Audited."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn clear_email_suppression(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<EmailMemberPath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    alerts::email::log::unsuppress(&state.database, &caller, &meta, path.membership_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
