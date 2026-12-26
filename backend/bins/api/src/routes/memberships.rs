//! `/v1/access/invites*` and `/v1/access/users/{membership_id}/{deactivate,reactivate}`: the
//! company's invitations and membership deactivate (card T-0093 part 3). Thin HTTP layer: the
//! invitation rules (grant ≤ own, one open invitation per address, delivery through the Keycloak
//! provisioning client) live in the `identity` crate, the membership rules (grant ≤ own, last
//! owner, audit + security alert) in the `access` crate. Every endpoint needs an authenticated
//! caller (401) and a permission (403); the invitation endpoints need sign-in configured (503).

use std::sync::Arc;

use access::users::MembershipStatus;
use access::{Caller, Principal};
use audit::{AccessChangeLog, Actor};
use axum::extract::State;
use axum::http::StatusCode;
use identity::{Identity, InviteCreateInput, InvitePage, InviteView, RequestInfo};
use kernel::{AppError, ErrorCode, PageRequest};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::roles::MembershipPath;
use crate::routes::tenancy::PageQuery;

fn caller(state: &AppState, principal: Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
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

fn info(meta: &Meta) -> RequestInfo {
    RequestInfo {
        request_id: meta.0.request_id,
        source: meta.0.ip,
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct InvitePath {
    pub invite_id: Uuid,
}

/// The membership's status after the change.
#[derive(Debug, Serialize, ToSchema)]
pub struct MembershipStatusResponse {
    pub membership_id: Uuid,
    pub status: MembershipStatus,
}

#[utoipa::path(
    get,
    path = "/v1/access/invites",
    tag = "access",
    operation_id = "listInvites",
    params(PageQuery),
    responses(
        (status = 200, description = "A page of the company's invitations, newest first.", body = InvitePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_invites(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<InvitePage>, ApiError> {
    let identity = identity(&state)?;
    let page = PageRequest::new(query.limit, query.cursor)?;
    let invites = identity
        .list_invites(&caller(&state, principal), &page)
        .await?;
    Ok(ApiJson(invites))
}

#[utoipa::path(
    post,
    path = "/v1/access/invites",
    tag = "access",
    operation_id = "createInvite",
    request_body = InviteCreateInput,
    responses(
        (status = 201, description = "The invitation. Keycloak e-mails the person a link (valid 48 hours); the answer is the same whether the address already has an account or not. An open invitation to the same address is revoked.", body = InviteView),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_invite(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    meta: Meta,
    ApiJson(input): ApiJson<InviteCreateInput>,
) -> Result<(StatusCode, ApiJson<InviteView>), ApiError> {
    let identity = identity(&state)?;
    let invite = identity
        .create_invite(&caller(&state, principal), &input, info(&meta))
        .await?;
    Ok((StatusCode::CREATED, ApiJson(invite)))
}

#[utoipa::path(
    post,
    path = "/v1/access/invites/{invite_id}/resend",
    tag = "access",
    operation_id = "resendInvite",
    params(InvitePath),
    responses(
        (status = 201, description = "A new invitation with the same address, roles and kind (new link, new 48 hours); the old one is revoked. 409 when the invitation was accepted or revoked.", body = InviteView),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn resend_invite(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    meta: Meta,
    ApiPath(path): ApiPath<InvitePath>,
) -> Result<(StatusCode, ApiJson<InviteView>), ApiError> {
    let identity = identity(&state)?;
    let invite = identity
        .resend_invite(&caller(&state, principal), path.invite_id, info(&meta))
        .await?;
    Ok((StatusCode::CREATED, ApiJson(invite)))
}

#[utoipa::path(
    post,
    path = "/v1/access/invites/{invite_id}/revoke",
    tag = "access",
    operation_id = "revokeInvite",
    params(InvitePath),
    responses(
        (status = 200, description = "The invitation, revoked: its link no longer works. An already revoked one is answered as is; 409 when it was accepted.", body = InviteView),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn revoke_invite(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    meta: Meta,
    ApiPath(path): ApiPath<InvitePath>,
) -> Result<ApiJson<InviteView>, ApiError> {
    let identity = identity(&state)?;
    let invite = identity
        .revoke_invite(&caller(&state, principal), path.invite_id, info(&meta))
        .await?;
    Ok(ApiJson(invite))
}

#[utoipa::path(
    post,
    path = "/v1/access/users/{membership_id}/deactivate",
    tag = "access",
    operation_id = "deactivateUser",
    params(MembershipPath),
    responses(
        (status = 200, description = "The membership is deactivated: the person can no longer enter this company (sessions end at their next request). Only the membership changes; the person's account and other companies are untouched. Not your own (409 OWN_MEMBERSHIP), not the last owner (409 LAST_OWNER), only members whose roles you could hand out yourself (403).", body = MembershipStatusResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn deactivate_user(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    meta: Meta,
    ApiPath(path): ApiPath<MembershipPath>,
) -> Result<ApiJson<MembershipStatusResponse>, ApiError> {
    set_status(&state, principal, meta, path.membership_id, false).await
}

#[utoipa::path(
    post,
    path = "/v1/access/users/{membership_id}/reactivate",
    tag = "access",
    operation_id = "reactivateUser",
    params(MembershipPath),
    responses(
        (status = 200, description = "The membership is active again, with the roles it had. Same rules as deactivate.", body = MembershipStatusResponse),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn reactivate_user(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    meta: Meta,
    ApiPath(path): ApiPath<MembershipPath>,
) -> Result<ApiJson<MembershipStatusResponse>, ApiError> {
    set_status(&state, principal, meta, path.membership_id, true).await
}

async fn set_status(
    state: &AppState,
    principal: Principal,
    Meta(meta): Meta,
    membership_id: Uuid,
    active: bool,
) -> Result<ApiJson<MembershipStatusResponse>, ApiError> {
    let log = AccessChangeLog::new(Actor::from_principal(&principal), meta);
    let status = access::users::set_member_status(
        &state.database,
        &caller(state, principal),
        &log,
        membership_id,
        active,
    )
    .await?;
    Ok(ApiJson(MembershipStatusResponse {
        membership_id,
        status,
    }))
}
