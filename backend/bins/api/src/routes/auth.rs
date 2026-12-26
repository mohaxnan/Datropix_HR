//! `/v1/auth/*`: sign-in through Keycloak (ADR-0017 D2, T-0093 part 1) and the start of an
//! invite acceptance (D4.5, part 3). Thin HTTP layer: the cookies in and out, everything else in
//! the `identity` crate.
//!
//! Cookies (AC-S3): `__Host-` prefix, `Secure; HttpOnly; SameSite=Lax; Path=/`, no `Domain`. The
//! session cookie has no `Max-Age` (it ends with the browser; the server enforces idle and absolute
//! timeouts). Tokens never appear in a response body or a log: the body carries only the CSRF
//! token derived from them.

use std::sync::Arc;

use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use identity::{
    CallbackInput, CurrentSession, FORCE_LOGIN_COOKIE, Identity, LoginStart, Outcome,
    PRE_SESSION_COOKIE, Purpose, RequestInfo, SESSION_COOKIE, SessionView,
};
use kernel::{AppError, ErrorCode, TenantId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::auth::Meta;
use crate::error::{ApiError, ErrorResponse};
use crate::extract::ApiJson;
use crate::middleware::cookie_value;
use crate::routes::AppState;

/// Lifetime of the pre-session cookie: the login state lives at most 10 minutes (ADR-0016 D6.2).
const PRE_SESSION_MAX_AGE: u32 = 600;
/// How long a browser whose Keycloak session may still be alive is sent to `prompt=login`.
const FORCE_LOGIN_MAX_AGE: u32 = 86_400;

/// Why the browser starts a round trip to Keycloak.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoginPurpose {
    /// Sign in.
    Login,
    /// Raise the current session to MFA (needs a session).
    StepUp,
    /// Enter the credentials again for a sensitive action (needs a session).
    Reauth,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LoginRequest {
    pub purpose: LoginPurpose,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LoginStartResponse {
    /// Send the browser here (Keycloak). Never build or change it.
    pub authorize_url: String,
    /// Send it as `X-CSRF-Token` with the callback POST.
    pub csrf_token: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CallbackRequest {
    /// The `code` query parameter Keycloak returned to the web callback route.
    #[schema(min_length = 1, max_length = 2048)]
    pub code: String,
    /// The `state` query parameter Keycloak returned.
    #[schema(min_length = 1, max_length = 128)]
    pub state: String,
    /// The company to enter (must be one of the user's). Omitted: the server chooses.
    #[serde(default)]
    pub tenant_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct InviteAcceptRequest {
    /// The `token` query parameter of the invite link (the web page `/invite/accept`).
    #[schema(min_length = 1, max_length = 128)]
    pub token: String,
}

/// The invitation behind the link and the Keycloak round trip that accepts it.
#[derive(Debug, Serialize, ToSchema)]
pub struct InviteAcceptStart {
    /// The inviting company.
    pub tenant_name_ar: String,
    pub tenant_name_en: String,
    /// The invited address: sign in (or finish creating the account) with exactly this one.
    pub email: String,
    pub expires_at: kernel::Timestamp,
    /// Send the browser here (Keycloak). Never build or change it.
    pub authorize_url: String,
    /// Send it as `X-CSRF-Token` with the callback POST.
    pub csrf_token: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SwitchRequest {
    /// The company to switch to (one of the user's memberships).
    pub tenant_id: Uuid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AuthResultKind {
    /// A session was issued (`session` is set, the session cookie is set).
    SignedIn,
    /// Continue at Keycloak (`authorize_url` + `csrf_token` are set): a step-up to MFA or one
    /// restart with fresh credentials.
    Redirect,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthResult {
    pub result: AuthResultKind,
    #[schema(required = true)]
    pub session: Option<SessionView>,
    #[schema(required = true)]
    pub authorize_url: Option<String>,
    #[schema(required = true)]
    pub csrf_token: Option<String>,
}

/// The session the session layer resolved, if any (never from request input).
pub struct MaybeSession(pub Option<CurrentSession>);

impl<S: Send + Sync> FromRequestParts<S> for MaybeSession {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(MaybeSession(
            parts.extensions.get::<CurrentSession>().cloned(),
        ))
    }
}

fn identity(state: &AppState) -> Result<Arc<Identity>, ApiError> {
    state.identity.clone().ok_or_else(|| {
        ApiError(AppError::new(
            ErrorCode::ServiceUnavailable,
            "Sign-in is not configured.",
        ))
    })
}

fn unauthenticated() -> ApiError {
    ApiError(AppError::new(
        ErrorCode::Unauthenticated,
        "Authentication is required.",
    ))
}

fn info(meta: &Meta) -> RequestInfo {
    RequestInfo {
        request_id: meta.0.request_id,
        source: meta.0.ip,
    }
}

fn set_cookie(response: &mut Response, name: &str, value: &str, max_age: Option<u32>) {
    let mut cookie = format!("{name}={value}; Path=/; Secure; HttpOnly; SameSite=Lax");
    if let Some(seconds) = max_age {
        cookie.push_str(&format!("; Max-Age={seconds}"));
    }
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
}

fn clear_cookie(response: &mut Response, name: &str) {
    set_cookie(response, name, "", Some(0));
}

fn outcome_response(outcome: Outcome) -> Response {
    match outcome {
        Outcome::SignedIn(signed_in) => {
            let mut response = ApiJson(AuthResult {
                result: AuthResultKind::SignedIn,
                session: Some(signed_in.view),
                authorize_url: None,
                csrf_token: None,
            })
            .into_response();
            set_cookie(
                &mut response,
                SESSION_COOKIE,
                &signed_in.session_token,
                None,
            );
            clear_cookie(&mut response, PRE_SESSION_COOKIE);
            clear_cookie(&mut response, FORCE_LOGIN_COOKIE);
            response
        }
        Outcome::Redirect(start) => {
            let mut response = ApiJson(AuthResult {
                result: AuthResultKind::Redirect,
                session: None,
                authorize_url: Some(start.authorize_url),
                csrf_token: Some(start.csrf_token),
            })
            .into_response();
            set_pre_session(&mut response, &start.pre_session_token);
            response
        }
    }
}

fn set_pre_session(response: &mut Response, token: &str) {
    set_cookie(
        response,
        PRE_SESSION_COOKIE,
        token,
        Some(PRE_SESSION_MAX_AGE),
    );
}

#[utoipa::path(
    post,
    path = "/v1/auth/login",
    tag = "auth",
    operation_id = "startLogin",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Where to send the browser, plus the pre-session CSRF token. Sets the pre-session cookie.", body = LoginStartResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn start_login(
    State(state): State<AppState>,
    MaybeSession(session): MaybeSession,
    headers: HeaderMap,
    ApiJson(request): ApiJson<LoginRequest>,
) -> Result<Response, ApiError> {
    let identity = identity(&state)?;
    let purpose = match request.purpose {
        LoginPurpose::Login => Purpose::Login,
        LoginPurpose::StepUp => Purpose::StepUp,
        LoginPurpose::Reauth => Purpose::Reauth,
    };
    let force_login = cookie_value(&headers, FORCE_LOGIN_COOKIE).is_some();
    let LoginStart {
        authorize_url,
        pre_session_token,
        csrf_token,
    } = identity
        .start(purpose, session.as_ref(), force_login)
        .await?;
    let mut response = ApiJson(LoginStartResponse {
        authorize_url,
        csrf_token,
    })
    .into_response();
    set_pre_session(&mut response, &pre_session_token);
    Ok(response)
}

#[utoipa::path(
    post,
    path = "/v1/auth/callback",
    tag = "auth",
    operation_id = "completeLogin",
    request_body = CallbackRequest,
    responses(
        (status = 200, description = "Signed in (session cookie set) or continue at Keycloak.", body = AuthResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn complete_login(
    State(state): State<AppState>,
    MaybeSession(session): MaybeSession,
    meta: Meta,
    headers: HeaderMap,
    ApiJson(request): ApiJson<CallbackRequest>,
) -> Result<Response, ApiError> {
    let identity = identity(&state)?;
    let pre_session = cookie_value(&headers, PRE_SESSION_COOKIE);
    let csrf = headers
        .get(identity::CSRF_HEADER)
        .and_then(|value| value.to_str().ok());
    let outcome = identity
        .callback(
            CallbackInput {
                pre_session_token: pre_session.as_deref(),
                csrf_token: csrf,
                code: &request.code,
                state: &request.state,
                tenant_id: request.tenant_id.map(TenantId::from_uuid),
            },
            session.as_ref(),
            info(&meta),
        )
        .await?;
    let outcome = with_outcome_permissions(&state, outcome).await?;
    Ok(outcome_response(outcome))
}

#[utoipa::path(
    post,
    path = "/v1/auth/invite",
    tag = "auth",
    operation_id = "startInviteAccept",
    request_body = InviteAcceptRequest,
    responses(
        (status = 200, description = "The invitation's company and address, where to send the browser (fresh credentials) and the pre-session CSRF token. Sets the pre-session cookie; the callback then accepts the invitation and opens a session in that company. 404 when the link is not an open invitation (used, revoked, expired, unknown).", body = InviteAcceptStart),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn start_invite_accept(
    State(state): State<AppState>,
    meta: Meta,
    ApiJson(request): ApiJson<InviteAcceptRequest>,
) -> Result<Response, ApiError> {
    let identity = identity(&state)?;
    let started = identity.start_invite(&request.token, info(&meta)).await?;
    let mut response = ApiJson(InviteAcceptStart {
        tenant_name_ar: started.tenant_name_ar,
        tenant_name_en: started.tenant_name_en,
        email: started.email.into_inner(),
        expires_at: started.expires_at.into(),
        authorize_url: started.login.authorize_url,
        csrf_token: started.login.csrf_token,
    })
    .into_response();
    set_pre_session(&mut response, &started.login.pre_session_token);
    Ok(response)
}

#[utoipa::path(
    get,
    path = "/v1/auth/session",
    tag = "auth",
    operation_id = "getSession",
    responses(
        (status = 200, description = "The current session (401 when there is none).", body = SessionView),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_session(
    State(state): State<AppState>,
    MaybeSession(session): MaybeSession,
) -> Result<ApiJson<SessionView>, ApiError> {
    let identity = identity(&state)?;
    let session = session.ok_or_else(unauthenticated)?;
    let mut view = identity.session_view(&session).await?;
    with_permissions(&state, &mut view).await?;
    Ok(ApiJson(view))
}

/// T-0140 (UAT L6): the session's effective permission codes in its company, sorted — the same
/// source as `getEffectivePermissions` for the own membership (no second rule). Menu only.
async fn with_permissions(state: &AppState, view: &mut SessionView) -> Result<(), ApiError> {
    let caller = access::Caller {
        principal: access::Principal {
            tenant: kernel::TenantContext {
                tenant_id: view.tenant_id,
            },
            user_id: view.user_id,
            membership_id: view.membership_id,
        },
        access: state.access.as_ref(),
    };
    let effective =
        access::effective::effective_permissions(&state.database, &caller, view.membership_id)
            .await?;
    let mut codes: Vec<String> = effective.items.into_iter().map(|item| item.code).collect();
    codes.sort();
    codes.dedup();
    view.permissions = codes;
    Ok(())
}

/// [`with_permissions`] on a signed-in outcome.
async fn with_outcome_permissions(state: &AppState, outcome: Outcome) -> Result<Outcome, ApiError> {
    match outcome {
        Outcome::SignedIn(mut signed_in) => {
            with_permissions(state, &mut signed_in.view).await?;
            Ok(Outcome::SignedIn(signed_in))
        }
        other => Ok(other),
    }
}

#[utoipa::path(
    post,
    path = "/v1/auth/switch",
    tag = "auth",
    operation_id = "switchCompany",
    request_body = SwitchRequest,
    responses(
        (status = 200, description = "A new session in that company (the old one is ended), or a step-up to MFA first.", body = AuthResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn switch_company(
    State(state): State<AppState>,
    MaybeSession(session): MaybeSession,
    meta: Meta,
    ApiJson(request): ApiJson<SwitchRequest>,
) -> Result<Response, ApiError> {
    let identity = identity(&state)?;
    let session = session.ok_or_else(unauthenticated)?;
    let outcome = identity
        .switch(
            &session,
            TenantId::from_uuid(request.tenant_id),
            info(&meta),
        )
        .await?;
    let outcome = with_outcome_permissions(&state, outcome).await?;
    Ok(outcome_response(outcome))
}

#[utoipa::path(
    post,
    path = "/v1/auth/logout",
    tag = "auth",
    operation_id = "logout",
    responses(
        (status = 204, description = "Signed out: the session is ended and its cookie cleared. Also 204 when the session had already ended (idle, expired, revoked): the cookie is cleared and the next sign-in from this browser asks for credentials."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn logout(
    State(state): State<AppState>,
    MaybeSession(session): MaybeSession,
    meta: Meta,
) -> Result<Response, ApiError> {
    let identity = identity(&state)?;
    let keycloak_session_ended = match session {
        Some(session) => identity.logout(&session, info(&meta)).await?,
        // Nothing of ours to end; the Keycloak session may still be alive.
        None => false,
    };
    let mut response = StatusCode::NO_CONTENT.into_response();
    clear_cookie(&mut response, SESSION_COOKIE);
    if !keycloak_session_ended {
        set_cookie(
            &mut response,
            FORCE_LOGIN_COOKIE,
            "1",
            Some(FORCE_LOGIN_MAX_AGE),
        );
    }
    Ok(response)
}
