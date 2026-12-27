//! Invitations (ADR-0017 D4.5, spec platform-core §14; card T-0093 part 3). A child module of
//! [`super`] so it shares the private parts of [`Identity`].
//!
//! The company side (`platform.role.assign` to send, resend and revoke; `platform.user.read` to
//! list) writes only the invitation (`user_invites`, tenant-owned, RLS). The person's account and
//! membership appear only when the invitation is accepted, by the accept door after a Keycloak
//! login (`super::login`, flow `invite_accept`):
//! - **grant ≤ own** (T-0040 AC-I1): every invited role must be one the inviter may hand out
//!   (`access::roles::ensure_can_grant` over the whole company); the owner role is never invited
//!   (it exists only at scope ALL, and the accept door writes default-scope assignments);
//! - **delivery**: our only mail channel is Keycloak. The provisioning client finds the account
//!   by e-mail or creates it (required actions verify e-mail, set password, configure OTP) and has
//!   Keycloak send the actions e-mail, whose link ends at our invite page with the token. The
//!   answer to the inviter is the same for a new and an existing address (AC-I3). The invitation
//!   row commits only after Keycloak accepted the e-mail order;
//! - one open invitation per address and company: a new one (or a resend) revokes the open one;
//! - the token (256 bits) is stored only as SHA-256; e-mail addresses and tokens are never logged
//!   or audited (the audit rows carry ids, role codes and dates).
//!
//! **Pre-hire invitations** (card T-0264 S1, kind `PREHIRE`): sent from an employee draft by
//! whoever may enter employees. The people module checks that right and holds the pre-hire space
//! in the same transaction, then calls [`Identity::prehire_invite_in`] /
//! [`Identity::prehire_resend_in`] / [`Identity::prehire_revoke_in`]. Such an invitation hands
//! out no role; accepting it makes a pre-hire membership linked to the space (accept door, 0090).
//! The company invitation routes neither send nor resend one (400 / 409 `PREHIRE_INVITE`).

use access::roles::{ensure_can_grant, find_role};
use access::{Caller, DataScope, DefaultRole, Principal, ROLE_ASSIGN, USER_READ};
use chrono::TimeZone;
use kernel::{FieldError, PageInfo, PageRequest, Pii, Timestamp};
use sqlx::Row;

use super::*;
use crate::store::InviteLookup;

pub const INVITE_CREATE: Action = Action::new("identity.invite.create");
pub const INVITE_RESEND: Action = Action::new("identity.invite.resend");
pub const INVITE_REVOKE: Action = Action::new("identity.invite.revoke");
pub const INVITE_ACCEPT: Action = Action::new("identity.invite.accept");
/// Spec §9: handing out roles raises a security alert (like a role assignment).
const ALERT_INVITE_CREATE: Action = Action::new("security_alert.user_invite.create");
const ALERT_INVITE_RESEND: Action = Action::new("security_alert.user_invite.resend");

/// An invitation is valid this long (spec §5; the `user_invites` CHECK allows at most 48 h).
pub const INVITE_LIFETIME: TimeDelta = TimeDelta::hours(48);
/// At most this many roles per invitation (the `user_invites.role_codes` CHECK).
pub const MAX_INVITE_ROLES: usize = 20;

/// What accepting the invitation does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InviteKind {
    /// The person becomes a user of the company with the invitation's roles.
    #[default]
    Member,
    /// The person fills his own file before he starts (T-0264): no role, only his pre-hire space.
    /// Sent from an employee draft (`/v1/people/employee-drafts/{draft_id}/prehire/*`), never from
    /// the company invitation routes.
    Prehire,
}

impl InviteKind {
    fn db_value(self) -> &'static str {
        match self {
            InviteKind::Member => "member",
            InviteKind::Prehire => "prehire",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "member" => Some(InviteKind::Member),
            "prehire" => Some(InviteKind::Prehire),
            _ => None,
        }
    }
}

/// Where an invitation stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InviteState {
    /// Sent, not used yet, still valid.
    Pending,
    /// Not used within 48 hours: it can be sent again.
    Expired,
    /// Used: the person is a user of the company.
    Accepted,
    /// Cancelled (by hand, or replaced by a newer invitation to the same address).
    Revoked,
}

/// One invitation of the company.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct InviteView {
    pub id: Uuid,
    pub kind: InviteKind,
    /// The invited address (lower case).
    pub email: String,
    /// The roles the person gets on acceptance, sorted.
    pub role_codes: Vec<String>,
    pub state: InviteState,
    pub created_at: kernel::Timestamp,
    pub expires_at: kernel::Timestamp,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub accepted_at: Option<kernel::Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub revoked_at: Option<kernel::Timestamp>,
    /// The membership that sent it; null once that membership is gone.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub invited_by_membership_id: Option<Uuid>,
}

/// A page of invitations, newest first.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct InvitePage {
    pub items: Vec<InviteView>,
    pub page: PageInfo,
}

/// Invite a person by e-mail.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct InviteCreateInput {
    /// The person's e-mail address (ASCII; compared in lower case).
    #[cfg_attr(feature = "openapi", schema(min_length = 3, max_length = 254))]
    pub email: String,
    /// 1 to 20 role codes of the company; each must be one the caller may hand out, never `owner`.
    pub role_codes: Vec<String>,
    /// Omitted: MEMBER. PREHIRE is refused here (400 `PREHIRE_INVITE`): it is sent from an employee
    /// draft.
    #[serde(default)]
    pub kind: Option<InviteKind>,
}

/// 409 / 400 detail code: a pre-hire invitation is sent and resent from its employee draft.
pub const PREHIRE_INVITE: &str = "PREHIRE_INVITE";

/// The invitation behind a token, for the person who opened the link, plus the Keycloak round
/// trip that accepts it.
#[derive(Debug, Clone)]
pub struct InviteStart {
    pub login: LoginStart,
    pub tenant_name_ar: String,
    pub tenant_name_en: String,
    pub email: Pii<String>,
    pub expires_at: DateTime<Utc>,
}

fn field(name: &str, code: &str) -> FieldError {
    FieldError {
        field: name.to_owned(),
        code: code.to_owned(),
    }
}

fn invite_unusable() -> AppError {
    AppError::new(
        ErrorCode::NotFound,
        "This invitation cannot be used. Ask the company for a new one.",
    )
}

fn delivery_failed(error: KeycloakError) -> AppError {
    tracing::error!(error = %error, "invite e-mail not ordered from keycloak");
    AppError::new(
        ErrorCode::ServiceUnavailable,
        "The invitation could not be sent. Retry later.",
    )
}

fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = db::DbError::from(error);
        tracing::error!(what, error = %error, "invite query failed");
        AppError::from(error)
    }
}

/// The address as stored: trimmed, lower case, ASCII only (so Rust and PostgreSQL `lower()`
/// agree), 3–254 characters, one `@` with a dotted domain, no spaces or control characters.
pub fn normalized_email(raw: &str) -> Option<String> {
    let email = raw.trim().to_ascii_lowercase();
    if !email.is_ascii() || !(3..=254).contains(&email.len()) {
        return None;
    }
    let (local, domain) = email.split_once('@')?;
    let valid = !local.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && email.bytes().all(|b| b.is_ascii_graphic());
    valid.then_some(email)
}

fn is_role_code(code: &str) -> bool {
    let mut bytes = code.bytes();
    code.len() <= 63
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
}

/// Shape checks of a new invitation (400). Answers (e-mail, sorted unique role codes, kind).
fn validate(input: &InviteCreateInput) -> Result<(String, Vec<String>, InviteKind), AppError> {
    let mut problems = Vec::new();
    let email = normalized_email(&input.email);
    if email.is_none() {
        problems.push(field("email", "INVALID_EMAIL"));
    }
    let mut codes = input.role_codes.clone();
    codes.sort();
    codes.dedup();
    if codes.is_empty() || codes.len() > MAX_INVITE_ROLES {
        problems.push(field("role_codes", "COUNT_OUT_OF_RANGE"));
    } else if codes.iter().any(|code| !is_role_code(code)) {
        problems.push(field("role_codes", "INVALID_VALUE"));
    } else if codes.iter().any(|code| code == DefaultRole::Owner.code()) {
        problems.push(field("role_codes", "OWNER_NOT_INVITABLE"));
    }
    if input.kind == Some(InviteKind::Prehire) {
        problems.push(field("kind", PREHIRE_INVITE));
    }
    match email {
        Some(email) if problems.is_empty() => Ok((email, codes, input.kind.unwrap_or_default())),
        _ => Err(AppError::validation(problems)),
    }
}

/// T-0040 AC-I1 for every invited role: it exists (400 `UNKNOWN_ROLE`) and the caller may hand
/// it out over the whole company (403).
async fn ensure_can_invite(
    tx: &mut db::TenantTx,
    caller: &Caller<'_>,
    codes: &[String],
) -> Result<(), AppError> {
    for code in codes {
        let role = find_role(tx, code)
            .await?
            .ok_or_else(|| AppError::validation(vec![field("role_codes", "UNKNOWN_ROLE")]))?;
        ensure_can_grant(tx, &caller.principal, &role, DataScope::All).await?;
    }
    Ok(())
}

/// One `user_invites` row as the API shows it, its state read against `now` (the database clock).
fn view_of(row: &sqlx::postgres::PgRow) -> Result<InviteView, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    let now: DateTime<Utc> = row.try_get("now")?;
    let expires_at: DateTime<Utc> = row.try_get("expires_at")?;
    let accepted_at: Option<DateTime<Utc>> = row.try_get("accepted_at")?;
    let revoked_at: Option<DateTime<Utc>> = row.try_get("revoked_at")?;
    let state = if accepted_at.is_some() {
        InviteState::Accepted
    } else if revoked_at.is_some() {
        InviteState::Revoked
    } else if expires_at <= now {
        InviteState::Expired
    } else {
        InviteState::Pending
    };
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    let mut role_codes: Vec<String> = row.try_get("role_codes")?;
    role_codes.sort();
    Ok(InviteView {
        id: row.try_get("id")?,
        kind: InviteKind::from_db(&kind)
            .ok_or_else(|| sqlx::Error::Decode("unknown invite kind".into()))?,
        email: row.try_get("email")?,
        role_codes,
        state,
        created_at: Timestamp::from(created_at),
        expires_at: Timestamp::from(expires_at),
        accepted_at: accepted_at.map(Timestamp::from),
        revoked_at: revoked_at.map(Timestamp::from),
        invited_by_membership_id: row.try_get("invited_by_membership_id")?,
    })
}

/// The invitation `invite_id` of the transaction's company, locked for a change.
async fn lock_invite(tx: &mut db::TenantTx, invite_id: Uuid) -> Result<InviteView, AppError> {
    let row = sqlx::query(
        "SELECT id, kind, email, role_codes, created_at, expires_at, accepted_at, revoked_at, \
                invited_by_membership_id, clock_timestamp() AS now \
         FROM user_invites WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(invite_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock invite"))?
    .ok_or_else(AppError::not_found)?;
    view_of(&row).map_err(query_failed("read invite"))
}

/// Revokes the open invitations of `email` in the transaction's company; answers their ids.
async fn revoke_open(tx: &mut db::TenantTx, email: &str) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "UPDATE user_invites SET revoked_at = clock_timestamp() \
         WHERE tenant_id = $1 AND email = $2 AND accepted_at IS NULL AND revoked_at IS NULL \
         RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(email)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("revoke open invites"))
}

/// A new open invitation (valid [`INVITE_LIFETIME`] from the transaction start, so never longer
/// than the CHECK allows after the row's own `created_at`). Answers the row and its token.
async fn insert_invite(
    tx: &mut db::TenantTx,
    inviter: &Principal,
    email: &str,
    codes: &[String],
    kind: InviteKind,
    prehire_space_id: Option<Uuid>,
) -> Result<(InviteView, String), AppError> {
    let token = crypto::random_token().map_err(|_| AppError::internal())?;
    let token_hash = sha256(token.as_bytes());
    let row = sqlx::query(
        "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, expires_at, \
                                   invited_by_membership_id, kind, prehire_space_id) \
         VALUES ($1, $2, $3, $4, now() + interval '48 hours', $5, $6, $7) \
         RETURNING id, kind, email, role_codes, created_at, expires_at, accepted_at, revoked_at, \
                   invited_by_membership_id, clock_timestamp() AS now",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(email)
    .bind(codes)
    .bind(token_hash.as_slice())
    .bind(inviter.membership_id)
    .bind(kind.db_value())
    .bind(prehire_space_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        let error = db::DbError::from(error);
        if error.sqlstate().as_deref() == Some("23505") {
            // A parallel invitation to the same address won (one open invitation per address).
            return AppError {
                code: ErrorCode::Conflict,
                message: "An invitation to this address was just sent.".to_owned(),
                details: vec![field("email", "INVITE_OPEN")],
            };
        }
        tracing::error!(error = %error, "invite insert failed");
        AppError::from(error)
    })?;
    let view = view_of(&row).map_err(query_failed("read new invite"))?;
    Ok((view, token))
}

/// The audited values of an invitation: ids, kind, role codes and dates, never the address.
fn audited(view: &InviteView) -> serde_json::Value {
    json!({
        "kind": view.kind.db_value(),
        "role_codes": view.role_codes,
        "expires_at": view.expires_at,
    })
}

impl Identity {
    /// The company's invitations, newest first. Needs `platform.user.read`.
    pub async fn list_invites(
        &self,
        caller: &Caller<'_>,
        page: &PageRequest,
    ) -> Result<InvitePage, AppError> {
        let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
        let mut tx = self
            .store
            .database()
            .begin_tenant(&caller.principal.tenant)
            .await?;
        caller.require(&mut tx, USER_READ).await?;
        let rows = sqlx::query(
            "SELECT id, kind, email, role_codes, created_at, expires_at, accepted_at, revoked_at, \
                    invited_by_membership_id, clock_timestamp() AS now \
             FROM user_invites WHERE tenant_id = $1 \
               AND ($2::timestamptz IS NULL OR (created_at, id) < ($2, $3)) \
             ORDER BY created_at DESC, id DESC LIMIT $4",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(after.map(|(at, _)| at))
        .bind(after.map(|(_, id)| id))
        .bind(i64::from(page.limit) + 1)
        .fetch_all(&mut *tx)
        .await
        .map_err(query_failed("list invites"))?;
        tx.commit().await?;
        let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
        let has_more = rows.len() > limit;
        let items = rows
            .iter()
            .take(limit)
            .map(view_of)
            .collect::<Result<Vec<_>, _>>()
            .map_err(query_failed("read invite"))?;
        let page = match items.last() {
            Some(last) if has_more => {
                PageInfo::more(encode_cursor(last.created_at.as_datetime(), last.id)).map_err(
                    |_| {
                        tracing::error!("invite cursor is not URL-safe");
                        AppError::internal()
                    },
                )?
            }
            _ => PageInfo::last(),
        };
        Ok(InvitePage { items, page })
    }

    /// Sends an invitation (see the module doc). Needs `platform.role.assign` and grant ≤ own.
    /// An open invitation to the same address is revoked first.
    pub async fn create_invite(
        &self,
        caller: &Caller<'_>,
        input: &InviteCreateInput,
        info: RequestInfo,
    ) -> Result<InviteView, AppError> {
        let mut tx = self
            .store
            .database()
            .begin_tenant(&caller.principal.tenant)
            .await?;
        caller.require(&mut tx, ROLE_ASSIGN).await?;
        let (email, codes, kind) = validate(input)?;
        ensure_can_invite(&mut tx, caller, &codes).await?;
        let replaced = revoke_open(&mut tx, &email).await?;
        let (view, token) =
            insert_invite(&mut tx, &caller.principal, &email, &codes, kind, None).await?;
        let mut after = audited(&view);
        after["replaced_invite_ids"] = json!(replaced);
        audit_sent(
            &mut tx,
            caller,
            info,
            [INVITE_CREATE, ALERT_INVITE_CREATE],
            view.id,
            None,
            after,
        )
        .await?;
        self.deliver(&email, &token).await?;
        tx.commit().await?;
        Ok(view)
    }

    /// Sends a pending or expired invitation again: a NEW invitation (new link, new 48 hours)
    /// with the same address, roles and kind; the old one is revoked. Needs `platform.role.assign`
    /// and grant ≤ own over its roles. Accepted or revoked: 409.
    pub async fn resend_invite(
        &self,
        caller: &Caller<'_>,
        invite_id: Uuid,
        info: RequestInfo,
    ) -> Result<InviteView, AppError> {
        let mut tx = self
            .store
            .database()
            .begin_tenant(&caller.principal.tenant)
            .await?;
        caller.require(&mut tx, ROLE_ASSIGN).await?;
        let old = lock_invite(&mut tx, invite_id).await?;
        if let Some(code) = closed_code(old.state) {
            return Err(closed(code));
        }
        if old.kind == InviteKind::Prehire {
            return Err(closed(PREHIRE_INVITE));
        }
        ensure_can_invite(&mut tx, caller, &old.role_codes).await?;
        revoke_open(&mut tx, &old.email).await?;
        let (view, token) = insert_invite(
            &mut tx,
            &caller.principal,
            &old.email,
            &old.role_codes,
            old.kind,
            None,
        )
        .await?;
        audit_sent(
            &mut tx,
            caller,
            info,
            [INVITE_RESEND, ALERT_INVITE_RESEND],
            view.id,
            Some(json!({ "invite_id": old.id })),
            audited(&view),
        )
        .await?;
        self.deliver(&old.email, &token).await?;
        tx.commit().await?;
        Ok(view)
    }

    /// Cancels a pending or expired invitation; its link stops working at once. Needs
    /// `platform.role.assign`. Already revoked: answered as is (no change). Accepted: 409.
    pub async fn revoke_invite(
        &self,
        caller: &Caller<'_>,
        invite_id: Uuid,
        info: RequestInfo,
    ) -> Result<InviteView, AppError> {
        let mut tx = self
            .store
            .database()
            .begin_tenant(&caller.principal.tenant)
            .await?;
        caller.require(&mut tx, ROLE_ASSIGN).await?;
        let old = lock_invite(&mut tx, invite_id).await?;
        match old.state {
            InviteState::Revoked => return Ok(old),
            InviteState::Accepted => return Err(closed("INVITE_ACCEPTED")),
            InviteState::Pending | InviteState::Expired => {}
        }
        revoke_open(&mut tx, &old.email).await?;
        let view = lock_invite(&mut tx, invite_id).await?;
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            &info.meta(),
            AuditEvent {
                action: INVITE_REVOKE,
                entity_type: "user_invite",
                entity_id: Some(view.id),
                before: Some(json!({ "revoked": false })),
                after: Some(json!({ "revoked": true })),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(view)
    }

    /// The person opened the invite link (`POST /v1/auth/invite`): the invitation's company and
    /// address, and a Keycloak round trip with fresh credentials (`prompt=login`, `max_age=0`)
    /// whose login state carries the token hash. The callback accepts it. A token that is not an
    /// open invitation answers one generic 404 (recorded as a security event).
    pub async fn start_invite(
        &self,
        token: &str,
        info: RequestInfo,
    ) -> Result<InviteStart, AppError> {
        let lookup = if is_token_shape(token) {
            let token_hash = sha256(token.as_bytes());
            self.store
                .invite_lookup(&token_hash)
                .await?
                .map(|invite| (invite, token_hash))
        } else {
            None
        };
        let Some((invite, token_hash)) = lookup else {
            self.store
                .security_event(
                    SecurityEventKind::InviteAcceptRefused,
                    None,
                    info.source,
                    info.request_id,
                )
                .await;
            return Err(invite_unusable());
        };
        let login = self.begin_invite_round_trip(&token_hash).await?;
        let InviteLookup {
            tenant_name_ar,
            tenant_name_en,
            email,
            expires_at,
            ..
        } = invite;
        Ok(InviteStart {
            login,
            tenant_name_ar,
            tenant_name_en,
            email,
            expires_at,
        })
    }

    /// The accept step of an `invite_accept` callback, after the ID token passed every check:
    /// the D4.5 verified e-mail rule (a non-brokered login, which the caller has already ensured,
    /// whose mailbox Keycloak verified), then the accept door and its audit row in ONE
    /// transaction of the invitation's company. Answers that company, or `None` = refused.
    pub(super) async fn accept_invite(
        &self,
        token_hash: &[u8; 32],
        claims: &id_token::IdClaims,
        info: RequestInfo,
    ) -> Result<Option<TenantId>, AppError> {
        let Some(email) = claims.email.as_ref().filter(|_| claims.email_verified) else {
            return Ok(None);
        };
        let Some(invite) = self.store.invite_lookup(token_hash).await? else {
            return Ok(None);
        };
        let tenant = TenantContext {
            tenant_id: invite.tenant_id,
        };
        let mut tx = self.store.database().begin_tenant(&tenant).await?;
        let Some(accepted) = Store::accept_invite_in(
            &mut tx,
            token_hash,
            &claims.issuer,
            &claims.subject,
            email.expose(),
        )
        .await?
        else {
            return Ok(None);
        };
        audit::record(
            &mut tx,
            &Actor::User {
                user_id: accepted.user_id,
                membership_id: Some(accepted.membership_id),
            },
            &info.meta(),
            AuditEvent {
                action: INVITE_ACCEPT,
                entity_type: "user_invite",
                entity_id: Some(invite.invite_id),
                before: None,
                after: Some(json!({ "membership_id": accepted.membership_id })),
            },
        )
        .await?;
        tx.commit().await?;
        self.store
            .security_event(
                SecurityEventKind::InviteAccepted,
                Some(accepted.user_id),
                info.source,
                info.request_id,
            )
            .await;
        Ok(Some(invite.tenant_id))
    }

    /// Sends the pre-hire invitation of space `space_id` to `raw_email`, in the caller's
    /// transaction (the people module checked `people.employee.write` and locked the space). The
    /// open invitations of the same space are revoked first. Another open invitation to the same
    /// address (a company invitation, or another space) is not touched: 409 `email` INVITE_OPEN.
    /// The e-mail is ordered from Keycloak before the caller commits. Audited (ids and dates only).
    pub async fn prehire_invite_in(
        &self,
        tx: &mut db::TenantTx,
        inviter: &Principal,
        raw_email: &str,
        space_id: Uuid,
        info: RequestInfo,
    ) -> Result<InviteView, AppError> {
        let email = normalized_email(raw_email)
            .ok_or_else(|| AppError::validation(vec![field("email", "INVALID_EMAIL")]))?;
        let replaced = revoke_open_of_space(tx, space_id).await?;
        refuse_other_open(tx, &email).await?;
        let (view, token) = insert_invite(
            tx,
            inviter,
            &email,
            &[],
            InviteKind::Prehire,
            Some(space_id),
        )
        .await?;
        let mut after = audited(&view);
        after["prehire_space_id"] = json!(space_id);
        after["replaced_invite_ids"] = json!(replaced);
        record_invite(tx, inviter, info, INVITE_CREATE, view.id, None, after).await?;
        self.deliver(&email, &token).await?;
        Ok(view)
    }

    /// Sends the newest invitation of space `space_id` again: a new link and 48 hours, the same
    /// address; the open one is revoked. Pending, expired or revoked (for example when its sender
    /// lost his access) may be sent again; accepted: 409 INVITE_ACCEPTED; none: 404.
    pub async fn prehire_resend_in(
        &self,
        tx: &mut db::TenantTx,
        inviter: &Principal,
        space_id: Uuid,
        info: RequestInfo,
    ) -> Result<InviteView, AppError> {
        let old = latest_of_space(tx, space_id, true)
            .await?
            .ok_or_else(AppError::not_found)?;
        if old.state == InviteState::Accepted {
            return Err(closed("INVITE_ACCEPTED"));
        }
        revoke_open_of_space(tx, space_id).await?;
        refuse_other_open(tx, &old.email).await?;
        let (view, token) = insert_invite(
            tx,
            inviter,
            &old.email,
            &[],
            InviteKind::Prehire,
            Some(space_id),
        )
        .await?;
        let mut after = audited(&view);
        after["prehire_space_id"] = json!(space_id);
        let before = Some(json!({ "invite_id": old.id }));
        record_invite(tx, inviter, info, INVITE_RESEND, view.id, before, after).await?;
        self.deliver(&old.email, &token).await?;
        Ok(view)
    }

    /// Revokes the open invitations of space `space_id` (their links stop at once); answers how
    /// many. Each is audited.
    pub async fn prehire_revoke_in(
        &self,
        tx: &mut db::TenantTx,
        inviter: &Principal,
        space_id: Uuid,
        info: RequestInfo,
    ) -> Result<usize, AppError> {
        let revoked = revoke_open_of_space(tx, space_id).await?;
        for id in &revoked {
            let before = Some(json!({ "revoked": false }));
            let after = json!({ "revoked": true });
            record_invite(tx, inviter, info, INVITE_REVOKE, *id, before, after).await?;
        }
        Ok(revoked.len())
    }

    /// The newest invitation of space `space_id`, if any (no right checked: the caller did).
    pub async fn prehire_invite_of(
        &self,
        tx: &mut db::TenantTx,
        space_id: Uuid,
    ) -> Result<Option<InviteView>, AppError> {
        latest_of_space(tx, space_id, false).await
    }

    /// The Keycloak account and its actions e-mail for one new invitation (D4.5).
    async fn deliver(&self, email: &str, token: &str) -> Result<(), AppError> {
        let redirect = self.config.invite_accept_url(token).ok_or_else(|| {
            tracing::error!("invite link could not be built from the web origin");
            AppError::internal()
        })?;
        let invitee = self
            .keycloak
            .invitee(email)
            .await
            .map_err(delivery_failed)?;
        let lifespan = INVITE_LIFETIME.to_std().map_err(|_| AppError::internal())?;
        self.keycloak
            .send_actions_email(&invitee.user_id, &invitee.actions, &redirect, lifespan)
            .await
            .map_err(delivery_failed)
    }
}

/// Where the newest invitation to one address (kind MEMBER) or of one pre-hire space (kind PREHIRE)
/// stands: what an invitation tracker reads (card T-0264 S4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteStanding {
    pub id: Uuid,
    pub kind: InviteKind,
    /// The invited address (lower case). Personal data: never logged.
    pub email: Pii<String>,
    /// The pre-hire space, for kind PREHIRE.
    pub prehire_space_id: Option<Uuid>,
    /// Read against the database clock, so an invitation reads EXPIRED by itself.
    pub state: InviteState,
    pub created_at: Timestamp,
    pub expires_at: Timestamp,
}

/// The newest invitation of every invited address (MEMBER) and of every pre-hire space (PREHIRE)
/// of the transaction's company. No right is checked: the caller did (it reads them next to the
/// people it may read, and shows no address from here).
pub async fn invite_standings_in(tx: &mut db::TenantTx) -> Result<Vec<InviteStanding>, AppError> {
    let rows = sqlx::query(
        "(SELECT DISTINCT ON (email) id, kind, email, prehire_space_id, role_codes, created_at, expires_at, \
                 accepted_at, revoked_at, invited_by_membership_id, clock_timestamp() AS now \
          FROM user_invites WHERE tenant_id = $1 AND kind = 'member' \
          ORDER BY email, created_at DESC, id DESC) \
         UNION ALL \
         (SELECT DISTINCT ON (prehire_space_id) id, kind, email, prehire_space_id, role_codes, created_at, \
                 expires_at, accepted_at, revoked_at, invited_by_membership_id, clock_timestamp() AS now \
          FROM user_invites WHERE tenant_id = $1 AND kind = 'prehire' \
          ORDER BY prehire_space_id, created_at DESC, id DESC)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read invite standings"))?;
    rows.iter()
        .map(|row| {
            let view = view_of(row)?;
            Ok(InviteStanding {
                id: view.id,
                kind: view.kind,
                email: Pii::new(view.email),
                prehire_space_id: row.try_get("prehire_space_id")?,
                state: view.state,
                created_at: view.created_at,
                expires_at: view.expires_at,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("read invite standing"))
}

/// The open invitations of space `space_id` are revoked; answers their ids.
async fn revoke_open_of_space(
    tx: &mut db::TenantTx,
    space_id: Uuid,
) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "UPDATE user_invites SET revoked_at = clock_timestamp() \
         WHERE tenant_id = $1 AND prehire_space_id = $2 AND accepted_at IS NULL AND revoked_at IS NULL \
         RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(space_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("revoke open pre-hire invites"))
}

/// 409 `email` INVITE_OPEN when another invitation to this address is open in the company.
async fn refuse_other_open(tx: &mut db::TenantTx, email: &str) -> Result<(), AppError> {
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM user_invites WHERE tenant_id = $1 AND email = $2 \
           AND accepted_at IS NULL AND revoked_at IS NULL AND expires_at > clock_timestamp())",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(email)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find open invites"))?;
    if open {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "Another invitation to this address is open.".to_owned(),
            details: vec![field("email", "INVITE_OPEN")],
        });
    }
    // An expired one that nobody revoked still holds the address (one open row per address).
    revoke_open(tx, email).await?;
    Ok(())
}

/// The newest invitation of a space (locked when `lock`).
async fn latest_of_space(
    tx: &mut db::TenantTx,
    space_id: Uuid,
    lock: bool,
) -> Result<Option<InviteView>, AppError> {
    const LATEST: &str = "SELECT id, kind, email, role_codes, created_at, expires_at, accepted_at, revoked_at, \
                invited_by_membership_id, clock_timestamp() AS now \
         FROM user_invites WHERE tenant_id = $1 AND prehire_space_id = $2 \
         ORDER BY created_at DESC, id DESC LIMIT 1";
    const LATEST_LOCKED: &str = "SELECT id, kind, email, role_codes, created_at, expires_at, accepted_at, revoked_at, \
                invited_by_membership_id, clock_timestamp() AS now \
         FROM user_invites WHERE tenant_id = $1 AND prehire_space_id = $2 \
         ORDER BY created_at DESC, id DESC LIMIT 1 FOR UPDATE";
    let query = if lock {
        sqlx::query(LATEST_LOCKED)
    } else {
        sqlx::query(LATEST)
    };
    let row = query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(space_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find pre-hire invite"))?;
    row.as_ref()
        .map(view_of)
        .transpose()
        .map_err(query_failed("read pre-hire invite"))
}

/// One audit row of a pre-hire invitation (no security alert: it hands out no role).
async fn record_invite(
    tx: &mut db::TenantTx,
    inviter: &Principal,
    info: RequestInfo,
    action: Action,
    invite_id: Uuid,
    before: Option<serde_json::Value>,
    after: serde_json::Value,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(inviter),
        &info.meta(),
        AuditEvent {
            action,
            entity_type: "user_invite",
            entity_id: Some(invite_id),
            before,
            after: Some(after),
        },
    )
    .await
    .map(|_| ())
}

/// The audit row and the security alert of a sent invitation, in `tx`.
async fn audit_sent(
    tx: &mut db::TenantTx,
    caller: &Caller<'_>,
    info: RequestInfo,
    actions: [Action; 2],
    invite_id: Uuid,
    before: Option<serde_json::Value>,
    after: serde_json::Value,
) -> Result<(), AppError> {
    for action in actions {
        audit::record(
            tx,
            &Actor::from_principal(&caller.principal),
            &info.meta(),
            AuditEvent {
                action,
                entity_type: "user_invite",
                entity_id: Some(invite_id),
                before: before.clone(),
                after: Some(after.clone()),
            },
        )
        .await?;
    }
    Ok(())
}

/// The 409 code of an invitation that cannot be sent again.
fn closed_code(state: InviteState) -> Option<&'static str> {
    match state {
        InviteState::Accepted => Some("INVITE_ACCEPTED"),
        InviteState::Revoked => Some("INVITE_REVOKED"),
        InviteState::Pending | InviteState::Expired => None,
    }
}

fn closed(code: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: "This invitation is closed.".to_owned(),
        details: vec![field("state", code)],
    }
}

/// Keyset cursor `<microseconds since epoch>_<uuid hex>` (the access lists' format).
fn encode_cursor(at: DateTime<Utc>, id: Uuid) -> String {
    format!("{}_{}", at.timestamp_micros(), id.simple())
}

fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let invalid = || AppError::validation(vec![field("cursor", "INVALID_VALUE")]);
    let (micros, id) = cursor.split_once('_').ok_or_else(invalid)?;
    let micros: i64 = micros.parse().map_err(|_| invalid())?;
    let at = Utc.timestamp_micros(micros).single().ok_or_else(invalid)?;
    let id = Uuid::try_parse(id).map_err(|_| invalid())?;
    Ok((at, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(email: &str, codes: &[&str]) -> InviteCreateInput {
        InviteCreateInput {
            email: email.to_owned(),
            role_codes: codes.iter().map(|code| (*code).to_owned()).collect(),
            kind: None,
        }
    }

    fn codes_of(error: AppError) -> Vec<String> {
        error
            .details
            .into_iter()
            .map(|detail| detail.code)
            .collect()
    }

    #[test]
    fn emails_are_trimmed_lowercased_and_shape_checked() {
        assert_eq!(
            normalized_email("  New.Person@Example.TEST ").as_deref(),
            Some("new.person@example.test")
        );
        for bad in [
            "",
            "a@b",
            "no-at.example.test",
            "two@@example.test",
            "a@b@example.test",
            "@example.test",
            "person@.example",
            "person@example.",
            "per son@example.test",
            "person@exa\tmple.test",
            "شخص@example.test",
        ] {
            assert_eq!(normalized_email(bad), None, "{bad:?}");
        }
        let long = format!("{}@example.test", "a".repeat(250));
        assert_eq!(normalized_email(&long), None);
    }

    #[test]
    fn invite_input_is_validated() {
        let (email, codes, kind) = validate(&input(
            "P@Example.test",
            &["manager", "employee", "employee"],
        ))
        .unwrap();
        assert_eq!(email, "p@example.test");
        assert_eq!(codes, vec!["employee", "manager"]);
        assert_eq!(kind, InviteKind::Member);
        assert_eq!(
            codes_of(validate(&input("p@example.test", &[])).unwrap_err()),
            vec!["COUNT_OUT_OF_RANGE"]
        );
        let many: Vec<String> = (0..21).map(|n| format!("role_{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(
            codes_of(validate(&input("p@example.test", &many)).unwrap_err()),
            vec!["COUNT_OUT_OF_RANGE"]
        );
        assert_eq!(
            codes_of(validate(&input("p@example.test", &["Bad-Code"])).unwrap_err()),
            vec!["INVALID_VALUE"]
        );
        assert_eq!(
            codes_of(validate(&input("p@example.test", &["owner", "employee"])).unwrap_err()),
            vec!["OWNER_NOT_INVITABLE"]
        );
        assert_eq!(
            codes_of(validate(&input("bad", &["employee"])).unwrap_err()),
            vec!["INVALID_EMAIL"]
        );
    }

    #[test]
    fn a_prehire_invitation_is_not_sent_from_the_company_routes() {
        let mut prehire = input("p@example.test", &["employee"]);
        prehire.kind = Some(InviteKind::Prehire);
        assert_eq!(
            codes_of(validate(&prehire).unwrap_err()),
            vec![PREHIRE_INVITE]
        );
        assert_eq!(InviteKind::from_db("prehire"), Some(InviteKind::Prehire));
        assert_eq!(InviteKind::Prehire.db_value(), "prehire");
        assert_eq!(InviteKind::from_db("guest"), None);
    }

    #[test]
    fn closed_invitations_are_not_sent_again() {
        assert_eq!(closed_code(InviteState::Pending), None);
        assert_eq!(closed_code(InviteState::Expired), None);
        assert_eq!(closed_code(InviteState::Accepted), Some("INVITE_ACCEPTED"));
        assert_eq!(closed_code(InviteState::Revoked), Some("INVITE_REVOKED"));
        assert_eq!(INVITE_LIFETIME, TimeDelta::hours(48));
    }

    #[test]
    fn cursor_round_trip() {
        let at = Utc
            .timestamp_micros(1_796_000_000_000_001)
            .single()
            .unwrap();
        let id = Uuid::now_v7();
        assert_eq!(decode_cursor(&encode_cursor(at, id)).unwrap(), (at, id));
        for bad in ["", "1", "x_y", "1_zz"] {
            assert!(decode_cursor(bad).is_err(), "{bad}");
        }
    }
}
