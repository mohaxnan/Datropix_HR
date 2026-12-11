//! The audit port of this crate. Role and assignment changes must be audited in the SAME
//! transaction (spec §10, T-0040 AC-A2) and raise a security alert (spec §9), but the `audit` crate
//! depends on this one (it checks `platform.audit.read`), so this crate cannot call it. Instead the
//! services take a [`ChangeLog`]; `audit::AccessChangeLog` implements it, bound to the actor and
//! request of the change.

use std::future::Future;
use std::pin::Pin;

use db::TenantTx;
use kernel::AppError;
use serde_json::Value;
use uuid::Uuid;

/// What changed. Each maps to one audit action and, for a change of who holds which role, to one
/// security alert (`security_alert.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccessAction {
    /// A role was assigned to a membership.
    AssignmentCreate,
    /// A role was removed from a membership.
    AssignmentDelete,
    /// A default role was created or its permissions were aligned with the registry.
    SystemRoleSync,
}

impl AccessAction {
    pub const ALL: [AccessAction; 3] = [
        AccessAction::AssignmentCreate,
        AccessAction::AssignmentDelete,
        AccessAction::SystemRoleSync,
    ];

    /// The audit action code.
    pub const fn code(self) -> &'static str {
        match self {
            AccessAction::AssignmentCreate => "access.role_assignment.create",
            AccessAction::AssignmentDelete => "access.role_assignment.delete",
            AccessAction::SystemRoleSync => "access.system_role.sync",
        }
    }

    /// The security alert this change raises, if any (spec §9: "new admin user, role change").
    pub const fn alert_code(self) -> Option<&'static str> {
        match self {
            AccessAction::AssignmentCreate => Some("security_alert.role_assignment.create"),
            AccessAction::AssignmentDelete => Some("security_alert.role_assignment.delete"),
            AccessAction::SystemRoleSync => None,
        }
    }

    pub const fn entity_type(self) -> &'static str {
        match self {
            AccessAction::AssignmentCreate | AccessAction::AssignmentDelete => "membership_role",
            AccessAction::SystemRoleSync => "role",
        }
    }
}

/// One change to record. `before`/`after` are JSON objects without personal data (ids and codes).
#[derive(Debug, Clone, PartialEq)]
pub struct AccessChange {
    pub action: AccessAction,
    pub entity_id: Option<Uuid>,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

/// Security alert action of a REFUSED role assignment change (T-0107).
pub const DENIAL_ALERT_CODE: &str = "security_alert.role_assignment.denied";

/// Why a role assignment change was refused. The code is stored in the alert row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DenialReason {
    /// The caller does not hold `platform.role.assign` at scope ALL.
    MissingPermission,
    /// Only an owner grants or removes the owner role.
    OwnerOnly,
    /// The role grants more than the caller holds, or at a scope the caller's grants do not cover.
    ExceedsHeld,
    /// The change would remove the company's last active owner.
    LastOwner,
}

impl DenialReason {
    pub const ALL: [DenialReason; 4] = [
        DenialReason::MissingPermission,
        DenialReason::OwnerOnly,
        DenialReason::ExceedsHeld,
        DenialReason::LastOwner,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            DenialReason::MissingPermission => "MISSING_PERMISSION",
            DenialReason::OwnerOnly => "OWNER_ONLY",
            DenialReason::ExceedsHeld => "EXCEEDS_HELD",
            DenialReason::LastOwner => "LAST_OWNER",
        }
    }
}

/// A refused role assignment change. Recorded in its OWN transaction (the request's transaction
/// rolls back), as one `security_alert.role_assignment.denied` row; the recorder may collapse
/// repeated denials of the same actor into counted rows.
#[derive(Debug, Clone, PartialEq)]
pub struct AccessDenial {
    /// The change that was attempted ([`AccessAction::AssignmentCreate`] or `AssignmentDelete`).
    pub attempted: AccessAction,
    pub reason: DenialReason,
    /// The membership whose roles the caller tried to change.
    pub membership_id: Uuid,
    /// The attempted values (ids and codes only, no personal data).
    pub target: Value,
}

/// The future returned by [`ChangeLog::record`].
pub type RecordFuture<'a> = Pin<Box<dyn Future<Output = Result<(), AppError>> + Send + 'a>>;

/// Writes the audit row(s) of one change into `tx`. On error the service rolls back.
pub trait ChangeLog: Send + Sync {
    fn record<'a>(&'a self, tx: &'a mut TenantTx, change: AccessChange) -> RecordFuture<'a>;

    /// Writes the alert of a refused change into `tx`, a fresh transaction the service commits
    /// even though the request fails. An implementation may skip the write to rate-limit a flood.
    fn record_denial<'a>(&'a self, tx: &'a mut TenantTx, denial: AccessDenial) -> RecordFuture<'a>;
}
