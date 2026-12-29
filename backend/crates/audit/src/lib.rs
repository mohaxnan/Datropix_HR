//! Layer 1 `audit` (architecture/module-boundaries.md): the append-only audit log
//! (`audit_events`, migration 0010). Public interface:
//! - [`record`] — `record(actor, action, entity, before, after)` inside the CALLER'S tenant
//!   transaction, so the change and its audit row commit or roll back together (spec §10,
//!   T-0040 AC-A2). A failed insert is returned as an error and the caller must not commit.
//! - [`list`] — filtered, cursor-paginated reads for the audit log viewer (permission
//!   [`AUDIT_READ`]).
//! - [`pii::record_with_pii`] / [`pii::read_pii`] — PII before/after values, encrypted by a
//!   [`pii::PiiCipher`] (implemented by the `secrets` crate, ADR-0013 §2).
//! - [`trail::mark`] / [`trail::since`] — what did others commit while this transaction worked?
//!
//! The actor is never taken from request input: it comes from the authenticated [`Principal`]
//! (security note N1, PR #173). Security alerts (spec §9) are audit rows whose action is in the
//! [`SECURITY_ALERT`] category until the alerts module (wave 2) exists.

mod access_log;
pub mod actors;
pub mod denial_limit;
pub mod history;
pub mod latest;
pub mod pii;
mod query;
pub mod redact;
pub mod trail;

use std::fmt;
use std::net::IpAddr;

use access::Principal;
use db::{DbError, TenantTx};
use kernel::{AppError, UserId};
use serde_json::Value;
use uuid::Uuid;

pub use access_log::AccessChangeLog;
pub use denial_limit::DenialLimiter;
pub use query::{
    AUDIT_READ, ActorKind, AuditEventPage, AuditEventView, AuditFilter, PERMISSIONS, list,
};

/// Action category of a security alert: `security_alert.<resource>.<verb>` (card T-0092).
pub const SECURITY_ALERT: &str = "security_alert";

/// Who did it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    /// A signed-in user acting through a membership of this tenant.
    User {
        user_id: UserId,
        membership_id: Option<Uuid>,
    },
    /// A background job of the system.
    System,
    /// A platform administrator (tenant lifecycle only).
    Platform,
}

impl Actor {
    pub fn from_principal(principal: &Principal) -> Self {
        Actor::User {
            user_id: principal.user_id,
            membership_id: Some(principal.membership_id),
        }
    }

    /// The user behind the action, if any.
    pub fn user_id(&self) -> Option<Uuid> {
        match self {
            Actor::User { user_id, .. } => Some(*user_id.as_uuid()),
            Actor::System | Actor::Platform => None,
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Actor::User { .. } => "USER",
            Actor::System => "SYSTEM",
            Actor::Platform => "PLATFORM",
        }
    }
}

/// Request correlation stored with the event. `request_id` is kept only when the request ID is a
/// UUID (server-generated IDs are; a client-chosen text ID is not stored).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RequestMeta {
    pub request_id: Option<Uuid>,
    pub ip: Option<IpAddr>,
}

/// An action code `module.resource.verb` (2 to 4 segments, as the audit_events CHECK requires).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Action(&'static str);

impl Action {
    /// Panics (at compile time when used in a `const`) if `code` is not a valid action code.
    pub const fn new(code: &'static str) -> Self {
        assert!(
            is_action_code(code),
            "action must be 2-4 lower_snake segments"
        );
        Action(code)
    }

    pub const fn code(&self) -> &'static str {
        self.0
    }

    /// The first segment, e.g. `tenancy` or [`SECURITY_ALERT`].
    pub fn category(&self) -> &'static str {
        self.0.split('.').next().unwrap_or(self.0)
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// One audited change. `before`/`after` are JSON objects of NON-PII values (see [`redact`]).
#[derive(Debug, Clone, PartialEq)]
pub struct AuditEvent {
    pub action: Action,
    /// e.g. `legal_entity`, `tenant_setting` (lower_snake, at most 63 characters).
    pub entity_type: &'static str,
    pub entity_id: Option<Uuid>,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

/// Writes one audit row in `tx` and returns its id. Only changed fields are stored and credential
/// fields are masked ([`redact::prepare`]). On error the caller must drop (roll back) `tx`.
pub async fn record(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    event: AuditEvent,
) -> Result<Uuid, AppError> {
    insert(tx, actor, meta, event, None).await
}

/// A worker job moved a record from status `before` to `after` because its approval was decided (who
/// decided is in the row of the approval). The payroll lock relies on this row: [`trail`].
pub async fn record_decision(
    tx: &mut TenantTx,
    action: Action,
    entity: (&'static str, Uuid),
    before: &str,
    after: &str,
) -> Result<(), AppError> {
    let event = AuditEvent {
        action,
        entity_type: entity.0,
        entity_id: Some(entity.1),
        before: Some(serde_json::json!({ "status": before })),
        after: Some(serde_json::json!({ "status": after })),
    };
    record(tx, &Actor::System, &RequestMeta::default(), event).await?;
    Ok(())
}

/// The one INSERT of an audit row; `pii` = sealed PII values ([`pii::record_with_pii`]).
async fn insert(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    event: AuditEvent,
    pii: Option<&pii::SealedPii>,
) -> Result<Uuid, AppError> {
    if !is_entity_type(event.entity_type) {
        tracing::error!(action = %event.action, "audit event has an invalid entity type");
        return Err(AppError::internal());
    }
    let Ok((before, after)) = redact::prepare(event.before, event.after) else {
        tracing::error!(action = %event.action, "audit before/after must be JSON objects");
        return Err(AppError::internal());
    };
    let (user_id, membership_id) = match actor {
        Actor::User {
            user_id,
            membership_id,
        } => (Some(*user_id.as_uuid()), *membership_id),
        Actor::System | Actor::Platform => (None, None),
    };
    let tenant_id = *tx.tenant().tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO audit_events (tenant_id, actor_kind, actor_user_id, actor_membership_id, action, \
         entity_type, entity_id, before_data, after_data, request_id, ip, \
         before_pii_enc, after_pii_enc, pii_key_version) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11::inet, $12, $13, $14) RETURNING id",
    )
    .bind(tenant_id)
    .bind(actor.kind())
    .bind(user_id)
    .bind(membership_id)
    .bind(event.action.code())
    .bind(event.entity_type)
    .bind(event.entity_id)
    .bind(before)
    .bind(after)
    .bind(meta.request_id)
    .bind(meta.ip.map(|ip| ip.to_string()))
    .bind(pii.and_then(|sealed| sealed.before.as_deref()))
    .bind(pii.and_then(|sealed| sealed.after.as_deref()))
    .bind(pii.map(|sealed| sealed.key_version))
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        let error = DbError::from(error);
        tracing::error!(
            action = %event.action,
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            "audit insert failed"
        );
        AppError::from(error)
    })?;
    Ok(id)
}

const fn is_action_code(code: &str) -> bool {
    let bytes = code.as_bytes();
    if bytes.is_empty() || bytes.len() > 100 {
        return false;
    }
    let mut dots = 0;
    let mut segment_start = true;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'.' {
            if segment_start {
                return false;
            }
            dots += 1;
            segment_start = true;
        } else if segment_start {
            if !b.is_ascii_lowercase() {
                return false;
            }
            segment_start = false;
        } else if !(b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
            return false;
        }
        i += 1;
    }
    dots >= 1 && dots <= 3 && !segment_start
}

/// `^[a-z][a-z0-9_]{0,62}$` (audit_events CHECK).
fn is_entity_type(value: &str) -> bool {
    let mut bytes = value.bytes();
    value.len() <= 63
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_codes() {
        for ok in [
            "tenancy.setting.update",
            "a.b",
            "security_alert.setting.update",
            "a.b.c.d",
        ] {
            assert!(is_action_code(ok), "{ok}");
        }
        for bad in ["", "a", "a.b.c.d.e", "A.b", "a..b", "a.b.", "a.1b", "a-b.c"] {
            assert!(!is_action_code(bad), "{bad}");
        }
        assert_eq!(
            Action::new("security_alert.role.change").category(),
            SECURITY_ALERT
        );
    }

    #[test]
    fn entity_types() {
        assert!(is_entity_type("legal_entity"));
        assert!(!is_entity_type(""));
        assert!(!is_entity_type("Legal"));
        assert!(!is_entity_type(&"a".repeat(64)));
    }
}
