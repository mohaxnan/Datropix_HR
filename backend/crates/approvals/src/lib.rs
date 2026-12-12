//! Layer 2 `approvals` (architecture/module-boundaries.md): the request & approval engine of
//! spec `approvals-engine.md` v1.0 with the design delta `approvals-engine-design-delta.md`.
//!
//! A PostgreSQL state machine (migration 0016), no workflow engine:
//! - [`config`] — request types and chains (priority + safe [`condition`] + ordered [`chain`] steps);
//! - [`requests`] — submit (chain selected, steps snapshotted), decide (APPROVE / REJECT / RETURN),
//!   cancel, resubmit after RETURN, the inbox and the append-only history per request / per actor;
//! - [`delegations`] — "Y may decide for X between two civil dates";
//! - [`timeout`] — the `approvals.step.timeout` job (ESCALATE / AUTO_SKIP / DELEGATE).
//!
//! Effects leave through the outbox in the deciding transaction (`request.approved`,
//! `request.rejected`, `request.cancelled`), so the owning module applies them exactly when the
//! decision commits. People data comes through the [`org::OrgDirectory`] port.
//!
//! Every API service opens the caller's tenant transaction, checks permission / authority FIRST,
//! writes history and its audit event in the same transaction.

pub mod chain;
pub mod condition;
pub mod config;
mod cursor;
pub mod delegations;
mod engine;
mod notices;
pub mod org;
pub mod requests;
pub mod timeout;

use std::sync::Arc;

use access::{DefaultRole, Permission, PermissionDef};
use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use db::{Database, DbError};
use jobs::{EventType, JobKind};
use kernel::{AppError, Clock, FieldError};
use uuid::Uuid;

pub use org::{MembershipDirectory, OrgDirectory};

/// Use approvals: request types, own requests, inbox and delegations.
pub const TYPE_READ: Permission = Permission::new("approvals.type.read");
/// Create and edit request types and approval chains.
pub const TYPE_MANAGE: Permission = Permission::new("approvals.type.manage");
/// Submit a request for oneself.
pub const REQUEST_SUBMIT: Permission = Permission::new("approvals.request.submit");
/// Submit a request for another person (scope-checked on that person).
pub const REQUEST_SUBMIT_ON_BEHALF: Permission =
    Permission::new("approvals.request.submit_on_behalf");
/// View requests and approval history of people in scope ("HR scope", spec §2).
pub const REQUEST_READ: Permission = Permission::new("approvals.request.read");
/// Cancel another person's request.
pub const REQUEST_CANCEL_ANY: Permission = Permission::new("approvals.request.cancel_any");
/// Delegate one's own approvals.
pub const DELEGATION_MANAGE_OWN: Permission = Permission::new("approvals.delegation.manage_own");
/// Create and revoke delegations for anyone.
pub const DELEGATION_MANAGE: Permission = Permission::new("approvals.delegation.manage");

const EVERYONE: &[DefaultRole] = &[
    DefaultRole::HrAdmin,
    DefaultRole::HrOfficer,
    DefaultRole::Manager,
    DefaultRole::Employee,
];

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migration 0016.
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: TYPE_READ,
        description: "Use approvals: request types, own requests, inbox and delegations",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: TYPE_MANAGE,
        description: "Create and edit request types and approval chains",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: REQUEST_SUBMIT,
        description: "Submit a request for oneself",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: REQUEST_SUBMIT_ON_BEHALF,
        description: "Submit a request for another person",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: REQUEST_READ,
        description: "View requests and approval history of people in scope",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: REQUEST_CANCEL_ANY,
        description: "Cancel another person's request",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: DELEGATION_MANAGE_OWN,
        description: "Delegate one's own approvals",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: DELEGATION_MANAGE,
        description: "Create and revoke approval delegations for anyone",
        roles: &[DefaultRole::HrAdmin],
    },
];

/// Published when a request is finally approved: the owning module applies the effect.
pub const REQUEST_APPROVED: EventType = EventType::from_static("request.approved");
pub const REQUEST_REJECTED: EventType = EventType::from_static("request.rejected");
pub const REQUEST_CANCELLED: EventType = EventType::from_static("request.cancelled");
/// The timeout job of an active step (design delta D6).
pub const STEP_TIMEOUT: JobKind = JobKind::from_static("approvals.step.timeout");

/// Saudi Arabia is UTC+3 all year (no DST): civil "today" for delegation windows.
const SAUDI_OFFSET: TimeDelta = TimeDelta::hours(3);

/// What a [`CancelGuard`] sees of a cancel attempt: codes and ids only (never personal data).
#[derive(Debug, Clone, Copy)]
pub struct CancelAttempt<'a> {
    pub request_type_code: &'a str,
    pub subject_ref: Uuid,
    /// The membership of the person the request is about, when that person has one.
    pub subject_membership: Option<Uuid>,
    pub caller_membership: Uuid,
}

/// A rule of the module that owns a request type, checked on EVERY cancel of a request (after the
/// permission check, before any write). The engine stays generic: a guard looks at the type code
/// and refuses only its own module's requests. `Err` refuses the cancel with that error.
pub trait CancelGuard: Send + Sync {
    fn check(&self, attempt: &CancelAttempt<'_>) -> Result<(), AppError>;
}

/// The engine: database, org directory, clock and the owning modules' cancel guards. Cheap to
/// clone.
#[derive(Clone)]
pub struct Approvals {
    pub database: Database,
    pub org: Arc<dyn OrgDirectory>,
    pub clock: Arc<dyn Clock>,
    pub cancel_guards: Vec<Arc<dyn CancelGuard>>,
}

impl Approvals {
    pub fn new(database: Database, org: Arc<dyn OrgDirectory>, clock: Arc<dyn Clock>) -> Self {
        Approvals {
            database,
            org,
            clock,
            cancel_guards: Vec::new(),
        }
    }

    /// Adds a module's cancel guard (wired by the composition root, e.g. the api's approvals
    /// routes).
    pub fn with_cancel_guard(mut self, guard: Arc<dyn CancelGuard>) -> Self {
        self.cancel_guards.push(guard);
        self
    }

    /// Runs every cancel guard; the first refusal wins.
    pub(crate) fn check_cancel(&self, attempt: &CancelAttempt<'_>) -> Result<(), AppError> {
        self.cancel_guards
            .iter()
            .try_for_each(|guard| guard.check(attempt))
    }

    pub(crate) fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }
}

/// The civil date in Saudi Arabia at `instant`.
pub fn saudi_date(instant: DateTime<Utc>) -> NaiveDate {
    (instant + SAUDI_OFFSET).date_naive()
}

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "approvals statement failed"
        );
        AppError::from(error)
    }
}

pub(crate) fn field_error(field: impl Into<String>, code: &str) -> FieldError {
    FieldError {
        field: field.into(),
        code: code.to_owned(),
    }
}

/// The module gate of every request / delegation endpoint: the caller holds `approvals.type.read`
/// at any scope (every default role does). A member without roles, a suspended member or a
/// stranger to the tenant is refused before anything is read (T-0040 AC-S5).
pub(crate) async fn require_module_access(
    tx: &mut db::TenantTx,
    caller: &access::Caller<'_>,
) -> Result<(), AppError> {
    caller.grants(tx, TYPE_READ).await.map(|_| ())
}

pub(crate) fn conflict(message: &str) -> AppError {
    AppError::new(kernel::ErrorCode::Conflict, message)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn saudi_date_turns_at_21_utc() {
        let before = Utc.with_ymd_and_hms(2026, 12, 11, 20, 59, 59).unwrap();
        let after = Utc.with_ymd_and_hms(2026, 12, 11, 21, 0, 0).unwrap();
        assert_eq!(saudi_date(before).to_string(), "2026-12-11");
        assert_eq!(saudi_date(after).to_string(), "2026-12-12");
    }

    #[test]
    fn permissions_are_well_formed() {
        let registry = access::Registry::new(&[PERMISSIONS]);
        assert_eq!(registry.problems(), Vec::<String>::new());
        assert!(
            PERMISSIONS
                .iter()
                .all(|def| def.permission.module() == "approvals")
        );
    }
}
