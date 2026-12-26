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
    /// The scope of an assignment was changed in place (T-0145).
    AssignmentUpdate,
    /// A custom role was created (T-0145).
    RoleCreate,
    /// A role's names or descriptions changed.
    RoleUpdate,
    /// A role's grants (codes and reaches) were replaced.
    RoleGrantsUpdate,
    /// A default role went back to its shipped grants.
    RoleRestoreDefaults,
    /// A custom role was deleted.
    RoleDelete,
    /// A role gained a sensitive permission (written next to the change itself; alert only).
    SensitiveGrant,
    /// The "who can" list was exported.
    LookupExport,
    /// A membership was deactivated: the person loses access to the company (T-0093 part 3).
    MembershipDeactivate,
    /// A deactivated membership was made active again.
    MembershipReactivate,
}

impl AccessAction {
    pub const ALL: [AccessAction; 13] = [
        AccessAction::AssignmentCreate,
        AccessAction::AssignmentDelete,
        AccessAction::SystemRoleSync,
        AccessAction::AssignmentUpdate,
        AccessAction::RoleCreate,
        AccessAction::RoleUpdate,
        AccessAction::RoleGrantsUpdate,
        AccessAction::RoleRestoreDefaults,
        AccessAction::RoleDelete,
        AccessAction::SensitiveGrant,
        AccessAction::LookupExport,
        AccessAction::MembershipDeactivate,
        AccessAction::MembershipReactivate,
    ];

    /// The audit action code.
    pub const fn code(self) -> &'static str {
        match self {
            AccessAction::AssignmentCreate => "access.role_assignment.create",
            AccessAction::AssignmentDelete => "access.role_assignment.delete",
            AccessAction::SystemRoleSync => "access.system_role.sync",
            AccessAction::AssignmentUpdate => "access.role_assignment.update",
            AccessAction::RoleCreate => "access.role.create",
            AccessAction::RoleUpdate => "access.role.update",
            AccessAction::RoleGrantsUpdate => "access.role.grants_update",
            AccessAction::RoleRestoreDefaults => "access.role.restore_defaults",
            AccessAction::RoleDelete => "access.role.delete",
            AccessAction::SensitiveGrant => "security_alert.role.sensitive_grant",
            AccessAction::LookupExport => "access.lookup.export",
            AccessAction::MembershipDeactivate => "access.membership.deactivate",
            AccessAction::MembershipReactivate => "access.membership.reactivate",
        }
    }

    /// The security alert this change raises, if any (spec §9: "new admin user, role change").
    pub const fn alert_code(self) -> Option<&'static str> {
        match self {
            AccessAction::AssignmentCreate => Some("security_alert.role_assignment.create"),
            AccessAction::AssignmentDelete => Some("security_alert.role_assignment.delete"),
            AccessAction::AssignmentUpdate => Some("security_alert.role_assignment.update"),
            AccessAction::MembershipDeactivate => Some("security_alert.membership.deactivate"),
            AccessAction::MembershipReactivate => Some("security_alert.membership.reactivate"),
            AccessAction::SystemRoleSync
            | AccessAction::RoleCreate
            | AccessAction::RoleUpdate
            | AccessAction::RoleGrantsUpdate
            | AccessAction::RoleRestoreDefaults
            | AccessAction::RoleDelete
            | AccessAction::SensitiveGrant
            | AccessAction::LookupExport => None,
        }
    }

    pub const fn entity_type(self) -> &'static str {
        match self {
            AccessAction::AssignmentCreate
            | AccessAction::AssignmentDelete
            | AccessAction::AssignmentUpdate => "membership_role",
            AccessAction::SystemRoleSync
            | AccessAction::RoleCreate
            | AccessAction::RoleUpdate
            | AccessAction::RoleGrantsUpdate
            | AccessAction::RoleRestoreDefaults
            | AccessAction::RoleDelete
            | AccessAction::SensitiveGrant => "role",
            AccessAction::LookupExport => "permission",
            AccessAction::MembershipDeactivate | AccessAction::MembershipReactivate => {
                "user_membership"
            }
        }
    }

    /// Whether a refusal of this action is a role-editor refusal (`security_alert.role.denied`)
    /// rather than an assignment refusal.
    pub const fn is_role_edit(self) -> bool {
        matches!(
            self,
            AccessAction::RoleCreate
                | AccessAction::RoleGrantsUpdate
                | AccessAction::RoleRestoreDefaults
        )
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
    /// A role edit adds a code (or widens a reach) the editor does not hold company-wide (T-0145).
    NotHeld,
    /// A role edit adds to a role the editor holds himself (T-0145).
    SelfEscalation,
}

impl DenialReason {
    pub const ALL: [DenialReason; 6] = [
        DenialReason::MissingPermission,
        DenialReason::OwnerOnly,
        DenialReason::ExceedsHeld,
        DenialReason::LastOwner,
        DenialReason::NotHeld,
        DenialReason::SelfEscalation,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            DenialReason::MissingPermission => "MISSING_PERMISSION",
            DenialReason::OwnerOnly => "OWNER_ONLY",
            DenialReason::ExceedsHeld => "EXCEEDS_HELD",
            DenialReason::LastOwner => "LAST_OWNER",
            DenialReason::NotHeld => "NOT_HELD",
            DenialReason::SelfEscalation => "SELF_ESCALATION",
        }
    }
}

/// Security alert action of a REFUSED role edit (T-0145).
pub const ROLE_DENIAL_ALERT_CODE: &str = "security_alert.role.denied";

/// A refused role assignment change. Recorded in its OWN transaction (the request's transaction
/// rolls back), as one `security_alert.role_assignment.denied` row; the recorder may collapse
/// repeated denials of the same actor into counted rows.
#[derive(Debug, Clone, PartialEq)]
pub struct AccessDenial {
    /// The change that was attempted ([`AccessAction::AssignmentCreate`] or `AssignmentDelete`).
    pub attempted: AccessAction,
    pub reason: DenialReason,
    /// The membership whose roles the caller tried to change; for a role edit, the editor's own.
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
