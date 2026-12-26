//! Calls to the identity SECURITY DEFINER doors (migrations 0011/0012, T-0091) as `app_user`.
//!
//! Every door runs in a [`SystemTx`] (no tenant): the doors do their own tenant checks. Secrets
//! reach the database only as SHA-256 (the doors' Input rule); the nonce and PKCE verifier are the
//! documented exception (ADR-0016 D6.2). A refusal from a door is an empty answer, never an error.

use std::net::IpAddr;

use chrono::{DateTime, Utc};
use db::{Database, DbError, TenantTx};
use kernel::{AppError, ClientKind, Pii, TenantContext, TenantId, UserId};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::service::MembershipKind;

/// A tenant's session timeouts in seconds, inside the platform bounds (T-0040 G4: idle 5–60 min,
/// absolute 1–24 h). The doors clamp to the same bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    pub idle_seconds: i32,
    pub absolute_seconds: i32,
}

impl Timeouts {
    pub const IDLE_MINUTES: (u32, u32) = (5, 60);
    pub const ABSOLUTE_MINUTES: (u32, u32) = (60, 1440);

    pub fn from_minutes(idle: u32, absolute: u32) -> Self {
        let idle = idle.clamp(Self::IDLE_MINUTES.0, Self::IDLE_MINUTES.1);
        let absolute = absolute.clamp(Self::ABSOLUTE_MINUTES.0, Self::ABSOLUTE_MINUTES.1);
        Timeouts {
            // At most 1440 × 60 = 86400: always fits.
            idle_seconds: i32::try_from(idle * 60).unwrap_or(1800),
            absolute_seconds: i32::try_from(absolute * 60).unwrap_or(43200),
        }
    }
}

/// A login state taken back at the callback.
#[derive(Debug)]
pub struct LoginState {
    pub nonce: String,
    pub code_verifier: String,
    pub flow: String,
    /// `invite_accept` round trips only: SHA-256 of the invite token.
    pub invite_token_hash: Option<[u8; 32]>,
}

/// An open, unexpired invite of an active company (`auth_invite_lookup`).
#[derive(Debug, Clone)]
pub struct InviteLookup {
    pub invite_id: Uuid,
    pub tenant_id: TenantId,
    pub tenant_name_ar: String,
    pub tenant_name_en: String,
    pub email: Pii<String>,
    pub expires_at: DateTime<Utc>,
}

/// What the accept door wrote (`auth_invite_accept`).
#[derive(Debug, Clone, Copy)]
pub struct AcceptedInvite {
    pub user_id: UserId,
    pub membership_id: Uuid,
}

#[derive(Debug)]
pub struct UserRow {
    pub user_id: UserId,
    pub email: Pii<String>,
    pub active: bool,
}

/// One active membership of the user (from `auth_list_memberships`).
#[derive(Debug, Clone)]
pub struct MembershipRow {
    pub tenant_id: TenantId,
    pub tenant_name_ar: String,
    pub tenant_name_en: String,
    pub role_codes: Vec<String>,
    /// The MFA rule for this user in this tenant (ADR-0017 D5).
    pub mfa_required: bool,
}

/// A session as `auth_resolve_session` answers it (live, user / tenant / membership active).
#[derive(Debug, Clone, Copy)]
pub struct ResolvedSession {
    pub user_id: UserId,
    pub tenant_id: TenantId,
    pub expires_at: DateTime<Utc>,
    /// The client the session was opened through (T-0245), as stored at sign-in.
    pub client_kind: ClientKind,
}

#[derive(Debug, Clone, Copy)]
pub struct NewSession {
    pub session_id: Uuid,
    pub user_id: UserId,
    pub tenant_id: TenantId,
    pub expires_at: DateTime<Utc>,
    pub idle_expires_at: DateTime<Utc>,
}

/// Input of `auth_create_session` (ADR-0017 D7 "changed").
pub struct CreateSession<'a> {
    pub issuer: &'a str,
    pub subject: &'a str,
    pub tenant_id: TenantId,
    pub token_hash: &'a [u8; 32],
    pub authenticated_at: DateTime<Utc>,
    pub mfa_verified: bool,
    pub kc_sid: &'a str,
    pub timeouts: Timeouts,
    pub replace_token_hash: Option<&'a [u8; 32]>,
    /// From the OIDC client the ID token was checked against (T-0245), never from the request.
    pub client_kind: ClientKind,
}

/// `auth_security_events.kind` values this crate writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityEventKind {
    LoginSucceeded,
    LoginRefused,
    CallbackRefused,
    ReauthSucceeded,
    ReauthRefused,
    EmailMismatch,
    SessionsRevoked,
    InviteAccepted,
    InviteAcceptRefused,
}

impl SecurityEventKind {
    fn code(self) -> &'static str {
        match self {
            SecurityEventKind::LoginSucceeded => "login_succeeded",
            SecurityEventKind::LoginRefused => "login_refused",
            SecurityEventKind::CallbackRefused => "callback_refused",
            SecurityEventKind::ReauthSucceeded => "reauth_succeeded",
            SecurityEventKind::ReauthRefused => "reauth_refused",
            SecurityEventKind::EmailMismatch => "email_mismatch",
            SecurityEventKind::SessionsRevoked => "sessions_revoked",
            SecurityEventKind::InviteAccepted => "invite_accepted",
            SecurityEventKind::InviteAcceptRefused => "invite_accept_refused",
        }
    }
}

/// The identity doors over one pool.
#[derive(Clone)]
pub struct Store {
    database: Database,
}

fn db_error(door: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(door, error = %error, "identity door failed");
        AppError::from(error)
    }
}

fn begin_error(error: DbError) -> AppError {
    tracing::error!(error = %error, "identity transaction failed");
    AppError::from(error)
}

impl Store {
    pub fn new(database: Database) -> Self {
        Store { database }
    }

    pub fn database(&self) -> &Database {
        &self.database
    }

    pub async fn put_login_state(
        &self,
        state_hash: &[u8; 32],
        binding_hash: &[u8; 32],
        nonce: &str,
        code_verifier: &str,
        flow: &str,
        invite_token_hash: Option<&[u8; 32]>,
    ) -> Result<(), AppError> {
        let mut tx = self
            .database
            .begin_without_tenant()
            .await
            .map_err(begin_error)?;
        sqlx::query("SELECT auth_login_state_put($1, $2, $3, $4, $5, $6)")
            .bind(state_hash.as_slice())
            .bind(binding_hash.as_slice())
            .bind(nonce)
            .bind(code_verifier)
            .bind(flow)
            .bind(invite_token_hash.map(<[u8; 32]>::as_slice))
            .execute(&mut *tx)
            .await
            .map_err(db_error("auth_login_state_put"))?;
        tx.commit().await.map_err(begin_error)
    }

    /// Single use: the row is deleted whatever the outcome (the door does it).
    pub async fn take_login_state(
        &self,
        state_hash: &[u8; 32],
        binding_hash: &[u8; 32],
    ) -> Result<Option<LoginState>, AppError> {
        let mut tx = self
            .database
            .begin_without_tenant()
            .await
            .map_err(begin_error)?;
        let row: Option<(String, String, String, Option<Vec<u8>>)> = sqlx::query_as(
            "SELECT nonce, code_verifier, flow, invite_token_hash FROM auth_login_state_take($1, $2)",
        )
        .bind(state_hash.as_slice())
        .bind(binding_hash.as_slice())
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error("auth_login_state_take"))?;
        tx.commit().await.map_err(begin_error)?;
        let Some((nonce, code_verifier, flow, invite_token_hash)) = row else {
            return Ok(None);
        };
        let invite_token_hash = match invite_token_hash {
            None => None,
            Some(bytes) => Some(<[u8; 32]>::try_from(bytes.as_slice()).map_err(|_| {
                tracing::error!("login state holds a malformed invite hash");
                AppError::internal()
            })?),
        };
        Ok(Some(LoginState {
            nonce,
            code_verifier,
            flow,
            invite_token_hash,
        }))
    }

    /// The open invite behind a token hash, before any tenant is known (`auth_invite_lookup`:
    /// unexpired, unrevoked, unaccepted, active company; nothing about the inviter).
    pub async fn invite_lookup(
        &self,
        token_hash: &[u8; 32],
    ) -> Result<Option<InviteLookup>, AppError> {
        let mut tx = self
            .database
            .begin_without_tenant()
            .await
            .map_err(begin_error)?;
        let row: Option<(Uuid, Uuid, String, String, String, DateTime<Utc>)> = sqlx::query_as(
            "SELECT invite_id, tenant_id, tenant_name_ar, tenant_name_en, email, expires_at \
             FROM auth_invite_lookup($1)",
        )
        .bind(token_hash.as_slice())
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error("auth_invite_lookup"))?;
        tx.commit().await.map_err(begin_error)?;
        Ok(row.map(
            |(invite_id, tenant_id, tenant_name_ar, tenant_name_en, email, expires_at)| {
                InviteLookup {
                    invite_id,
                    tenant_id: TenantId::from_uuid(tenant_id),
                    tenant_name_ar,
                    tenant_name_en,
                    email: Pii::new(email),
                    expires_at,
                }
            },
        ))
    }

    /// The accept door (`auth_invite_accept`) inside the caller's transaction (the invite
    /// company's, which also writes the audit row). `None` = refused (closed, expired, other
    /// e-mail, account linked elsewhere, already a member, unknown role).
    pub async fn accept_invite_in(
        tx: &mut TenantTx,
        token_hash: &[u8; 32],
        issuer: &str,
        subject: &str,
        verified_email: &str,
    ) -> Result<Option<AcceptedInvite>, AppError> {
        let row: Option<(Uuid, Uuid, Uuid)> = sqlx::query_as(
            "SELECT user_id, tenant_id, membership_id FROM auth_invite_accept($1, $2, $3, $4)",
        )
        .bind(token_hash.as_slice())
        .bind(issuer)
        .bind(subject)
        .bind(verified_email)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error("auth_invite_accept"))?;
        let tenant_id = *tx.tenant().tenant_id.as_uuid();
        Ok(row
            .filter(|(_, accepted_tenant, _)| *accepted_tenant == tenant_id)
            .map(|(user_id, _, membership_id)| AcceptedInvite {
                user_id: UserId::from_uuid(user_id),
                membership_id,
            }))
    }

    pub async fn find_user_by_subject(
        &self,
        issuer: &str,
        subject: &str,
    ) -> Result<Option<UserRow>, AppError> {
        let mut tx = self
            .database
            .begin_without_tenant()
            .await
            .map_err(begin_error)?;
        let row: Option<(Uuid, String, String)> =
            sqlx::query_as("SELECT user_id, email, status FROM auth_find_user_by_subject($1, $2)")
                .bind(issuer)
                .bind(subject)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error("auth_find_user_by_subject"))?;
        tx.commit().await.map_err(begin_error)?;
        Ok(row.map(|(id, email, status)| UserRow {
            user_id: UserId::from_uuid(id),
            email: Pii::new(email),
            active: status == "active",
        }))
    }

    pub async fn list_memberships(&self, user_id: UserId) -> Result<Vec<MembershipRow>, AppError> {
        let mut tx = self
            .database
            .begin_without_tenant()
            .await
            .map_err(begin_error)?;
        let rows: Vec<(Uuid, String, String, Vec<String>, bool)> = sqlx::query_as(
            "SELECT tenant_id, tenant_name_ar, tenant_name_en, role_codes, mfa_required \
             FROM auth_list_memberships($1)",
        )
        .bind(user_id.as_uuid())
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error("auth_list_memberships"))?;
        tx.commit().await.map_err(begin_error)?;
        Ok(rows
            .into_iter()
            .map(
                |(tenant_id, tenant_name_ar, tenant_name_en, role_codes, mfa_required)| {
                    MembershipRow {
                        tenant_id: TenantId::from_uuid(tenant_id),
                        tenant_name_ar,
                        tenant_name_en,
                        role_codes,
                        mfa_required,
                    }
                },
            )
            .collect())
    }

    /// Runs inside the caller's transaction (the tenant transaction that also writes the audit row).
    pub async fn create_session(
        conn: &mut PgConnection,
        input: &CreateSession<'_>,
    ) -> Result<Option<NewSession>, AppError> {
        let row: Option<(Uuid, Uuid, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
            "SELECT session_id, user_id, expires_at, idle_expires_at \
             FROM auth_create_session($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(input.issuer)
        .bind(input.subject)
        .bind(input.tenant_id.as_uuid())
        .bind(input.token_hash.as_slice())
        .bind(input.authenticated_at)
        .bind(input.mfa_verified)
        .bind(input.kc_sid)
        .bind(input.timeouts.idle_seconds)
        .bind(input.timeouts.absolute_seconds)
        .bind(input.replace_token_hash.map(<[u8; 32]>::as_slice))
        .bind(input.client_kind.code())
        .fetch_optional(conn)
        .await
        .map_err(db_error("auth_create_session"))?;
        Ok(row.map(
            |(session_id, user_id, expires_at, idle_expires_at)| NewSession {
                session_id,
                user_id: UserId::from_uuid(user_id),
                tenant_id: input.tenant_id,
                expires_at,
                idle_expires_at,
            },
        ))
    }

    /// Company switch (ADR-0002 A1.4): a new session in `tenant_id`, the old one revoked.
    /// Runs inside the caller's transaction (the target tenant's, with the audit row).
    pub async fn switch_session(
        conn: &mut PgConnection,
        old_token_hash: &[u8; 32],
        tenant_id: TenantId,
        new_token_hash: &[u8; 32],
        timeouts: Timeouts,
        user_id: UserId,
    ) -> Result<Option<NewSession>, AppError> {
        let row: Option<(Uuid, Uuid, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
            "SELECT session_id, tenant_id, expires_at, idle_expires_at \
             FROM auth_switch_session($1, $2, $3, $4, $5)",
        )
        .bind(old_token_hash.as_slice())
        .bind(tenant_id.as_uuid())
        .bind(new_token_hash.as_slice())
        .bind(timeouts.idle_seconds)
        .bind(timeouts.absolute_seconds)
        .fetch_optional(conn)
        .await
        .map_err(db_error("auth_switch_session"))?;
        Ok(row.map(
            |(session_id, tenant, expires_at, idle_expires_at)| NewSession {
                session_id,
                user_id,
                tenant_id: TenantId::from_uuid(tenant),
                expires_at,
                idle_expires_at,
            },
        ))
    }

    /// A live session, then the idle timeout extended (`auth_session_touch`, at most one write per
    /// 60 s). `None` = no valid session.
    pub async fn resolve_and_touch(
        &self,
        token_hash: &[u8; 32],
    ) -> Result<Option<(ResolvedSession, DateTime<Utc>)>, AppError> {
        let mut tx = self
            .database
            .begin_without_tenant()
            .await
            .map_err(begin_error)?;
        let resolved: Option<(Uuid, Uuid, DateTime<Utc>, String)> = sqlx::query_as(
            "SELECT user_id, tenant_id, expires_at, client_kind FROM auth_resolve_session($1)",
        )
        .bind(token_hash.as_slice())
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error("auth_resolve_session"))?;
        let Some((user_id, tenant_id, expires_at, client_kind)) = resolved else {
            return Ok(None);
        };
        // The CHECK allows only known codes; anything else is a broken database, not a session.
        let Some(client_kind) = ClientKind::from_code(&client_kind) else {
            tracing::error!("identity door answered an unknown client kind");
            return Err(AppError::internal());
        };
        let idle: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT idle_expires_at FROM auth_session_touch($1)")
                .bind(token_hash.as_slice())
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error("auth_session_touch"))?;
        tx.commit().await.map_err(begin_error)?;
        Ok(idle.map(|idle_expires_at| {
            (
                ResolvedSession {
                    user_id: UserId::from_uuid(user_id),
                    tenant_id: TenantId::from_uuid(tenant_id),
                    expires_at,
                    client_kind,
                },
                idle_expires_at,
            )
        }))
    }

    /// The user's active membership (id and kind) in the tenant (RLS: read inside that tenant's
    /// transaction).
    pub async fn membership(
        &self,
        tenant: TenantContext,
        user_id: UserId,
    ) -> Result<Option<(Uuid, MembershipKind)>, AppError> {
        let mut tx = self
            .database
            .begin_tenant(&tenant)
            .await
            .map_err(begin_error)?;
        let found = Self::membership_in(&mut tx, user_id).await?;
        tx.commit().await.map_err(begin_error)?;
        Ok(found)
    }

    /// The user's active membership id in the transaction's tenant.
    pub async fn membership_id_in(
        tx: &mut TenantTx,
        user_id: UserId,
    ) -> Result<Option<Uuid>, AppError> {
        Ok(Self::membership_in(tx, user_id).await?.map(|(id, _)| id))
    }

    /// The user's active membership (id and kind) in the transaction's tenant. A kind this code
    /// does not know is no membership (refused).
    pub async fn membership_in(
        tx: &mut TenantTx,
        user_id: UserId,
    ) -> Result<Option<(Uuid, MembershipKind)>, AppError> {
        let tenant_id = *tx.tenant().tenant_id.as_uuid();
        let row: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT id, kind FROM user_memberships WHERE tenant_id = $1 AND user_id = $2 AND status = 'active'",
        )
        .bind(tenant_id)
        .bind(user_id.as_uuid())
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error("membership lookup"))?;
        Ok(row.and_then(|(id, kind)| MembershipKind::from_db(&kind).map(|kind| (id, kind))))
    }

    /// The session timeouts of the transaction's tenant (tenant settings, spec §7, G4 bounds).
    pub async fn timeouts_in(tx: &mut TenantTx) -> Result<Timeouts, AppError> {
        let settings = tenancy::current_settings(tx).await?;
        Ok(Timeouts::from_minutes(
            settings.session_idle_minutes,
            settings.session_absolute_minutes,
        ))
    }

    /// Revokes one session. Answers the Keycloak `sid` of that session for the Admin API logout
    /// (ADR-0017 D2.10) — always `None` today: `auth_revoke_session` returns nothing and no door
    /// reads `sessions.kc_sid` (claude-db issue 2026-12-11_T-0093-logout-sid-door).
    pub async fn revoke_session(&self, token_hash: &[u8; 32]) -> Result<Option<String>, AppError> {
        let mut tx = self
            .database
            .begin_without_tenant()
            .await
            .map_err(begin_error)?;
        sqlx::query("SELECT auth_revoke_session($1)")
            .bind(token_hash.as_slice())
            .execute(&mut *tx)
            .await
            .map_err(db_error("auth_revoke_session"))?;
        tx.commit().await.map_err(begin_error)?;
        Ok(None)
    }

    /// [`Self::revoke_session`] inside a tenant transaction, so the revoke and its audit row
    /// commit together (logout).
    pub async fn revoke_session_in(
        tx: &mut TenantTx,
        token_hash: &[u8; 32],
    ) -> Result<Option<String>, AppError> {
        sqlx::query("SELECT auth_revoke_session($1)")
            .bind(token_hash.as_slice())
            .execute(&mut **tx)
            .await
            .map_err(db_error("auth_revoke_session"))?;
        Ok(None)
    }

    /// Writes one pre-tenant security event. Failure is logged, never fatal for the request: the
    /// event is evidence, not a gate.
    pub async fn security_event(
        &self,
        kind: SecurityEventKind,
        user_id: Option<UserId>,
        source: Option<IpAddr>,
        request_id: Option<Uuid>,
    ) {
        let result = async {
            let mut tx = self.database.begin_without_tenant().await?;
            sqlx::query("SELECT auth_security_event_record($1, $2, $3::inet, $4)")
                .bind(kind.code())
                .bind(user_id.map(|id| *id.as_uuid()))
                .bind(source.map(|ip| ip.to_string()))
                .bind(request_id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await
        }
        .await;
        if let Err(error) = result {
            tracing::error!(kind = kind.code(), error = %error, "security event not recorded");
        }
    }
}
