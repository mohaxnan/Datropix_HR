//! The login round trip, our sessions, company switch, step-up, re-auth and logout
//! (ADR-0017 D2.4–D2.10, D5; spec platform-core §5 + §14).
//!
//! Browser side, for orientation (the SPA is T-0095):
//! 1. `POST /v1/auth/login` → [`Identity::start`]: a login state row (state hash, nonce, PKCE
//!    verifier, bound to the pre-session cookie) and the Keycloak authorize URL.
//! 2. Keycloak sends the browser to the web callback route; the SPA POSTs `code` + `state` with the
//!    pre-session CSRF token → [`Identity::callback`]: code exchange, ID-token checks, user by
//!    (issuer, `sub`), tenant choice, absolute bound from `auth_time`, MFA level from `acr`, then
//!    OUR session (`__Host-` cookie, hashed token, one tenant) — or ONE automatic redirect
//!    (restart with `prompt=login`, or step-up to LoA 2).
//!
//! Invitations (T-0093 part 3, [`invites`]): the company sends them (`/v1/access/invites`); the
//! person opens the link → `POST /v1/auth/invite` → [`Identity::start_invite`] (a round trip whose
//! login state carries the token hash) → the same callback, which accepts the invitation through
//! the accept door before it opens the session.

mod invites;
mod login;

pub use invites::{
    INVITE_ACCEPT, INVITE_CREATE, INVITE_LIFETIME, INVITE_RESEND, INVITE_REVOKE, InviteCreateInput,
    InviteKind, InvitePage, InviteStanding, InviteStart, InviteState, InviteView, MAX_INVITE_ROLES,
    PREHIRE_INVITE, invite_standings_in, normalized_email,
};

use std::net::IpAddr;
use std::sync::Arc;

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, TimeDelta, Utc};
use db::Database;
use kernel::{AppError, ClientKind, Clock, ErrorCode, TenantContext, TenantId, UserId};
use serde_json::json;
use uuid::Uuid;

use crate::config::IdentityConfig;
use crate::crypto::{self, csrf_matches, csrf_token_for, is_token_shape, sha256};
use crate::id_token::{self, Expected, Loa};
use crate::keycloak::{AuthorizeRequest, Keycloak, KeycloakError};
use crate::store::{CreateSession, MembershipRow, NewSession, SecurityEventKind, Store};

/// D2.8: a login that leaves less than this before the absolute bound gets no session.
pub const MIN_REMAINING: TimeDelta = TimeDelta::minutes(5);
/// D2.9 / AC-M5: a re-authentication counts when `auth_time` is at most this old.
pub const REAUTH_MAX_AGE: TimeDelta = TimeDelta::minutes(5);

pub const SESSION_CREATE: Action = Action::new("identity.session.create");
pub const SESSION_SWITCH: Action = Action::new("identity.session.switch");
pub const SESSION_REVOKE: Action = Action::new("identity.session.revoke");

/// Why the browser starts an authorize round trip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Sign in (or sign in again).
    Login,
    /// Raise the current session to LoA 2 (a company that needs MFA).
    StepUp,
    /// Fresh credentials for a sensitive action (D2.9): `prompt=login`, `max_age=0`.
    Reauth,
}

/// The resolved session of the request (built by the api's session middleware).
#[derive(Debug, Clone)]
pub struct CurrentSession {
    pub token_hash: [u8; 32],
    pub csrf_token: String,
    pub user_id: UserId,
    pub tenant_id: TenantId,
    pub membership_id: Uuid,
    pub expires_at: DateTime<Utc>,
    pub idle_expires_at: DateTime<Utc>,
    /// The client this session was opened through (T-0245): stored at sign-in from the checked
    /// OIDC client, read back from the session row. Never taken from the request.
    pub client_kind: ClientKind,
    /// What the membership is (T-0264): a pre-hire session reaches only the pre-hire routes (the
    /// api's session layer). Read from the membership row, never from the request.
    pub membership_kind: MembershipKind,
}

/// What a membership is (`user_memberships.kind`, migration 0090).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MembershipKind {
    /// A user of the company (his roles decide what he may do).
    #[default]
    Member,
    /// A person invited to fill his own file before he starts (T-0264): no role, only his own
    /// pre-hire space. Becomes `MEMBER` when he is hired.
    Prehire,
}

impl MembershipKind {
    /// The `user_memberships.kind` value.
    pub const fn db_value(self) -> &'static str {
        match self {
            MembershipKind::Member => "member",
            MembershipKind::Prehire => "prehire",
        }
    }

    /// `None` for a value this code does not know.
    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "member" => Some(MembershipKind::Member),
            "prehire" => Some(MembershipKind::Prehire),
            _ => None,
        }
    }
}

impl CurrentSession {
    /// The authenticated caller the access checks see (one user, one tenant, one membership).
    pub fn principal(&self) -> access::Principal {
        access::Principal {
            tenant: TenantContext {
                tenant_id: self.tenant_id,
            },
            user_id: self.user_id,
            membership_id: self.membership_id,
        }
    }
}

/// Request facts for events and audit rows.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestInfo {
    pub request_id: Option<Uuid>,
    pub source: Option<IpAddr>,
}

impl RequestInfo {
    fn meta(&self) -> RequestMeta {
        RequestMeta {
            request_id: self.request_id,
            ip: self.source,
        }
    }
}

/// A started round trip: the authorize URL plus the pre-session cookie value and its CSRF token.
#[derive(Debug, Clone)]
pub struct LoginStart {
    pub authorize_url: String,
    pub pre_session_token: String,
    pub csrf_token: String,
}

/// A new session of ours: the cookie token (never logged, never stored) and what the SPA sees.
#[derive(Debug, Clone)]
pub struct SignedIn {
    pub session_token: String,
    pub view: SessionView,
}

#[derive(Debug, Clone)]
pub enum Outcome {
    SignedIn(SignedIn),
    /// Continue at Keycloak (restart, step-up); the pre-session cookie must be (re)set.
    Redirect(LoginStart),
}

/// One company the user may enter.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MembershipView {
    #[cfg_attr(feature = "openapi", schema(value_type = uuid::Uuid))]
    pub tenant_id: TenantId,
    pub tenant_name_ar: String,
    pub tenant_name_en: String,
    /// The user's roles there (role codes).
    pub role_codes: Vec<String>,
    /// True when entering this company needs MFA (LoA 2) for this user.
    pub mfa_required: bool,
}

/// The signed-in session as the SPA sees it.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SessionView {
    #[cfg_attr(feature = "openapi", schema(value_type = uuid::Uuid))]
    pub user_id: UserId,
    /// The ONE company this session acts for.
    #[cfg_attr(feature = "openapi", schema(value_type = uuid::Uuid))]
    pub tenant_id: TenantId,
    pub membership_id: Uuid,
    /// `PREHIRE`: the person fills his own file before he starts and reaches only his pre-hire
    /// space (`/v1/prehire/*`, his uploads, sign-out); every other route answers 403.
    pub membership_kind: MembershipKind,
    /// Absolute end of the session (counted from the Keycloak `auth_time`).
    pub expires_at: kernel::Timestamp,
    /// End of the session if no request arrives before then (extended by every request).
    pub idle_expires_at: kernel::Timestamp,
    /// Send it as `X-CSRF-Token` on every state-changing request. Changes with the session.
    pub csrf_token: String,
    /// Every company the user may switch to (this one included).
    pub memberships: Vec<MembershipView>,
    /// The caller's effective permission codes in the current company, sorted (T-0140). The api
    /// fills it from the access crate (identity does not read grants); a menu convenience only.
    pub permissions: Vec<String>,
}

/// The facts of one callback POST.
pub struct CallbackInput<'a> {
    pub pre_session_token: Option<&'a str>,
    pub csrf_token: Option<&'a str>,
    pub code: &'a str,
    pub state: &'a str,
    pub tenant_id: Option<TenantId>,
}

/// The identity service of the api.
pub struct Identity {
    config: Arc<IdentityConfig>,
    keycloak: Keycloak,
    store: Store,
    clock: Arc<dyn Clock>,
}

fn sign_in_refused() -> AppError {
    AppError::new(
        ErrorCode::Unauthenticated,
        "Sign-in did not complete. Start again.",
    )
}

fn request_refused() -> AppError {
    AppError::new(ErrorCode::Forbidden, "The request was refused.")
}

fn keycloak_unavailable(error: KeycloakError) -> AppError {
    tracing::error!(error = %error, "keycloak call failed");
    AppError::new(
        ErrorCode::ServiceUnavailable,
        "Sign-in is unavailable. Retry later.",
    )
}

impl Identity {
    pub fn new(
        config: IdentityConfig,
        database: Database,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, KeycloakError> {
        let config = Arc::new(config);
        Ok(Identity {
            keycloak: Keycloak::new(Arc::clone(&config))?,
            config,
            store: Store::new(database),
            clock,
        })
    }

    /// The only `Origin` accepted on state-changing requests that carry our cookies.
    pub fn web_origin(&self) -> &str {
        &self.config.web_origin
    }

    /// The session of a cookie token, with the idle timeout extended (AC-S4, QA N5); `None` for
    /// anything that is not a live session (unknown, revoked, expired, idle, user / tenant /
    /// membership inactive, MFA now required but missing).
    pub async fn authenticate(&self, token: &str) -> Result<Option<CurrentSession>, AppError> {
        if !is_token_shape(token) {
            return Ok(None);
        }
        let token_hash = sha256(token.as_bytes());
        let Some((resolved, idle_expires_at)) = self.store.resolve_and_touch(&token_hash).await?
        else {
            return Ok(None);
        };
        let tenant = TenantContext {
            tenant_id: resolved.tenant_id,
        };
        let Some((membership_id, membership_kind)) =
            self.store.membership(tenant, resolved.user_id).await?
        else {
            return Ok(None);
        };
        Ok(Some(CurrentSession {
            token_hash,
            csrf_token: csrf_token_for(token),
            user_id: resolved.user_id,
            tenant_id: resolved.tenant_id,
            membership_id,
            expires_at: resolved.expires_at,
            idle_expires_at,
            client_kind: resolved.client_kind,
            membership_kind,
        }))
    }

    /// Company switch (ADR-0002 A1.4): a new session in the target company, or a step-up round
    /// trip when the target needs MFA and this session has not got it.
    pub async fn switch(
        &self,
        session: &CurrentSession,
        target: TenantId,
        info: RequestInfo,
    ) -> Result<Outcome, AppError> {
        let memberships = self.store.list_memberships(session.user_id).await?;
        let Some(membership) = memberships.iter().find(|m| m.tenant_id == target).cloned() else {
            return Err(AppError::not_found());
        };
        let tenant = TenantContext { tenant_id: target };
        let mut tx = self.store.database().begin_tenant(&tenant).await?;
        let timeouts = Store::timeouts_in(&mut tx).await?;
        let session_token = crypto::random_token().map_err(|_| AppError::internal())?;
        let token_hash = sha256(session_token.as_bytes());
        let switched = Store::switch_session(
            &mut tx,
            &session.token_hash,
            target,
            &token_hash,
            timeouts,
            session.user_id,
        )
        .await?;
        let Some(created) = switched else {
            drop(tx);
            if membership.mfa_required {
                let start = self.start(Purpose::StepUp, Some(session), false).await?;
                return Ok(Outcome::Redirect(start));
            }
            return Err(AppError::not_found());
        };
        let (membership_id, membership_kind) = Store::membership_in(&mut tx, session.user_id)
            .await?
            .ok_or_else(AppError::internal)?;
        audit::record(
            &mut tx,
            &Actor::User {
                user_id: session.user_id,
                membership_id: Some(membership_id),
            },
            &info.meta(),
            AuditEvent {
                action: SESSION_SWITCH,
                entity_type: "session",
                entity_id: Some(created.session_id),
                before: Some(json!({ "tenant_id": session.tenant_id.as_uuid() })),
                after: Some(json!({ "tenant_id": target.as_uuid() })),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(Outcome::SignedIn(SignedIn {
            view: session_view(
                &created,
                (membership_id, membership_kind),
                &session_token,
                memberships,
            ),
            session_token,
        }))
    }

    /// The current session for the SPA.
    pub async fn session_view(&self, session: &CurrentSession) -> Result<SessionView, AppError> {
        let memberships = self.store.list_memberships(session.user_id).await?;
        Ok(SessionView {
            user_id: session.user_id,
            tenant_id: session.tenant_id,
            membership_id: session.membership_id,
            membership_kind: session.membership_kind,
            expires_at: session.expires_at.into(),
            idle_expires_at: session.idle_expires_at.into(),
            csrf_token: session.csrf_token.clone(),
            memberships: memberships.into_iter().map(membership_view).collect(),
            permissions: Vec::new(),
        })
    }

    /// Logout (D2.10): (a) our session is revoked; (b) the Keycloak user session is deleted through
    /// the Admin API when its `sid` is known. Returns whether (b) succeeded; when it did not, the
    /// caller makes the next authorize from this browser use `prompt=login`.
    pub async fn logout(
        &self,
        session: &CurrentSession,
        info: RequestInfo,
    ) -> Result<bool, AppError> {
        let tenant = TenantContext {
            tenant_id: session.tenant_id,
        };
        // The revoke first, then its audit row, in ONE transaction: the row exists only when the
        // session really ended (QA m2, security m4).
        let mut tx = self.store.database().begin_tenant(&tenant).await?;
        let kc_sid = Store::revoke_session_in(&mut tx, &session.token_hash).await?;
        audit::record(
            &mut tx,
            &Actor::User {
                user_id: session.user_id,
                membership_id: Some(session.membership_id),
            },
            &info.meta(),
            AuditEvent {
                action: SESSION_REVOKE,
                entity_type: "session",
                entity_id: None,
                before: None,
                after: Some(json!({ "reason": "logout" })),
            },
        )
        .await?;
        tx.commit().await?;
        let Some(kc_sid) = kc_sid else {
            tracing::warn!(
                "keycloak session not ended at logout: its sid is not readable (issue 2026-12-11_T-0093-logout-sid-door)"
            );
            return Ok(false);
        };
        match self.keycloak.delete_user_session(&kc_sid).await {
            Ok(()) => Ok(true),
            Err(error) => {
                tracing::warn!(error = %error, "keycloak session not ended at logout");
                Ok(false)
            }
        }
    }

    /// The MFA rule for this user in this tenant (`auth_list_memberships.mfa_required`).
    async fn mfa_required(&self, user_id: UserId, tenant_id: TenantId) -> Result<bool, AppError> {
        Ok(self
            .store
            .list_memberships(user_id)
            .await?
            .iter()
            .any(|m| m.tenant_id == tenant_id && m.mfa_required))
    }

    #[cfg(feature = "test-util")]
    pub fn keycloak(&self) -> &Keycloak {
        &self.keycloak
    }
}

fn membership_view(row: MembershipRow) -> MembershipView {
    MembershipView {
        tenant_id: row.tenant_id,
        tenant_name_ar: row.tenant_name_ar,
        tenant_name_en: row.tenant_name_en,
        role_codes: row.role_codes,
        mfa_required: row.mfa_required,
    }
}

fn session_view(
    created: &NewSession,
    (membership_id, membership_kind): (Uuid, MembershipKind),
    session_token: &str,
    memberships: Vec<MembershipRow>,
) -> SessionView {
    SessionView {
        user_id: created.user_id,
        tenant_id: created.tenant_id,
        membership_id,
        membership_kind,
        expires_at: created.expires_at.into(),
        idle_expires_at: created.idle_expires_at.into(),
        csrf_token: csrf_token_for(session_token),
        memberships: memberships.into_iter().map(membership_view).collect(),
        permissions: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use crate::store::Timeouts;

    #[test]
    fn timeouts_are_clamped_to_g4() {
        assert_eq!(
            Timeouts::from_minutes(30, 720),
            Timeouts {
                idle_seconds: 1800,
                absolute_seconds: 43200
            }
        );
        assert_eq!(
            Timeouts::from_minutes(1, 10),
            Timeouts {
                idle_seconds: 300,
                absolute_seconds: 3600
            }
        );
        assert_eq!(
            Timeouts::from_minutes(999, 99_999),
            Timeouts {
                idle_seconds: 3600,
                absolute_seconds: 86400
            }
        );
    }
}
