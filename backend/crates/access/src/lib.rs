//! Layer 1 `access` (architecture/module-boundaries.md): permissions, default roles, role
//! assignments with data scopes. Public interface: `require(permission, scope)`, as
//! [`Caller::require`] (whole company) and [`Caller::require_for`] (one [`Target`]).
//!
//! Spec platform-core §2 and §6 ("permission checked in service layer; UI hiding is never security"):
//! - every module declares its permission codes with their default roles ([`PermissionDef`]); the
//!   composition root (api, worker) lists the modules in one [`Registry`];
//! - a tenant's roles are rows of `roles` / `role_permissions` (migration 0009); the five default
//!   roles are created and kept in sync with the registry by [`roles::sync_system_roles`];
//! - a membership holds roles through `membership_roles`, each with a data scope
//!   (ALL / LEGAL_ENTITY / ORG_UNIT / TEAM / SELF, [`DataScope`]);
//! - [`RoleAccess`] answers "under which scopes does this caller hold this permission?" inside the
//!   caller's tenant transaction (fresh on every request: nothing is cached in a session, T-0040
//!   AC-S5); no row, no permission (deny by default).
//!
//! Changes of roles and assignments are audited through the [`ChangeLog`] port (the `audit` crate
//! implements it; `audit` depends on this crate, so this crate cannot call it directly).

pub mod catalog;
mod change_log;
mod check;
mod cursor;
pub mod editor;
pub mod effective;
pub mod pools;
pub mod registry;
pub mod request_cache;
pub mod roles;
mod scope;
#[cfg(feature = "test-util")]
pub mod testing;
pub mod users;

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use db::{DbError, TenantTx};
use kernel::{AppError, ErrorCode, FieldError, TenantContext, UserId};

pub use change_log::{
    AccessAction, AccessChange, AccessDenial, ChangeLog, DENIAL_ALERT_CODE, DenialReason,
    ROLE_DENIAL_ALERT_CODE, RecordFuture,
};
pub use check::{GrantRow, RoleAccess, permission_holders};
pub use registry::{DefaultRole, PermissionDef, Registry};
pub use scope::{
    Area, DataScope, EffectiveScope, EffectiveScopeKind, GrantReach, Grants, ScopeKind, Subject,
    Target,
};

/// The authenticated caller: one user acting as a member of one tenant (ADR-0002 A1.4: a session
/// is bound to one tenant). Only authentication (identity, T-0093) creates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Principal {
    pub tenant: TenantContext,
    pub user_id: UserId,
    /// The `user_memberships.id` the user acts through in this tenant.
    pub membership_id: uuid::Uuid,
}

/// A permission code `module.resource.action` (same shape as `permissions.code`, migration 0009).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Permission(&'static str);

impl Permission {
    /// Panics at compile time (in a `const`) or at first use if `code` is not `module.resource.action`.
    pub const fn new(code: &'static str) -> Self {
        assert!(
            is_permission_code(code),
            "permission code must be module.resource.action"
        );
        Permission(code)
    }

    pub const fn code(&self) -> &'static str {
        self.0
    }

    /// The first segment (`permissions.module`).
    pub fn module(&self) -> &'static str {
        self.0.split('.').next().unwrap_or(self.0)
    }
}

impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// View roles and the permission catalog.
pub const ROLE_READ: Permission = Permission::new("platform.role.read");
/// Assign and remove roles on memberships (only roles within the caller's own grants, T-0040 AC-I1).
pub const ROLE_ASSIGN: Permission = Permission::new("platform.role.assign");
/// View the tenant's users (memberships) and their roles.
pub const USER_READ: Permission = Permission::new("platform.user.read");
/// Create, edit and delete roles and their grants (T-0145, spec 06 D2). Owner only by default.
pub const ROLE_MANAGE: Permission = Permission::new("platform.role.manage");

/// The permissions this crate checks, with their default roles (OWNER holds every permission).
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: ROLE_READ,
        description: "View roles and the permission catalog",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: ROLE_ASSIGN,
        description: "Assign and remove roles of users (only roles within the caller's own permissions)",
        roles: &[],
    },
    PermissionDef {
        permission: USER_READ,
        description: "View the company's users and their roles",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: ROLE_MANAGE,
        description: "Create, edit and delete roles and their grants",
        roles: &[],
    },
];

/// The caller lacks a permission. Becomes 403 FORBIDDEN; the message never names the permission
/// or the data, so a denied caller learns nothing about what exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessDenied;

impl From<AccessDenied> for AppError {
    fn from(_: AccessDenied) -> Self {
        AppError::new(
            ErrorCode::Forbidden,
            "You do not have permission to do this.",
        )
    }
}

/// The future returned by [`AccessControl::grants`].
pub type GrantsFuture<'a> = Pin<Box<dyn Future<Output = Result<Grants, AppError>> + Send + 'a>>;

/// The permission lookup. Called inside the caller's tenant transaction, so an implementation reads
/// role assignments under the same RLS context and snapshot as the work it guards.
pub trait AccessControl: Send + Sync {
    /// Every data scope under which `principal` holds `permission` (empty: not held). An error is a
    /// failure of the lookup itself (500), never a denial.
    fn grants<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a>;
}

/// Grants nothing: every check fails. For tests and for a router that must not serve data.
#[derive(Debug, Clone, Copy, Default)]
pub struct DenyAll;

impl AccessControl for DenyAll {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        _permission: Permission,
    ) -> GrantsFuture<'a> {
        Box::pin(async { Ok(Grants::none()) })
    }
}

/// Everything a service needs to know about its caller: who it is and how to check permissions.
#[derive(Clone, Copy)]
pub struct Caller<'a> {
    pub principal: Principal,
    pub access: &'a dyn AccessControl,
}

impl Caller<'_> {
    /// `require(permission, scope = whole company)`: fails with 403 FORBIDDEN unless the caller
    /// holds `permission` with scope ALL. For company-wide data and configuration.
    pub async fn require(&self, tx: &mut TenantTx, permission: Permission) -> Result<(), AppError> {
        self.require_for(tx, permission, &Target::Tenant)
            .await
            .map(|_| ())
    }

    /// `require(permission, scope)`: fails with 403 FORBIDDEN unless one of the caller's grants of
    /// `permission` covers `target`. Returns all grants (a list can filter by them).
    pub async fn require_for(
        &self,
        tx: &mut TenantTx,
        permission: Permission,
        target: &Target,
    ) -> Result<Grants, AppError> {
        let grants = self.grants(tx, permission).await?;
        if grants.covers(&self.principal, target) {
            Ok(grants)
        } else {
            tracing::info!(permission = %permission, "access denied: scope does not cover the target");
            Err(AccessDenied.into())
        }
    }

    /// The caller's grants of `permission` at any scope; 403 FORBIDDEN when there are none. For a
    /// list that then shows only rows covered by the grants.
    pub async fn grants(
        &self,
        tx: &mut TenantTx,
        permission: Permission,
    ) -> Result<Grants, AppError> {
        if tx.tenant() != self.principal.tenant {
            tracing::error!("permission check in a transaction of another tenant");
            return Err(AppError::internal());
        }
        let grants = self.access.grants(tx, &self.principal, permission).await?;
        if grants.is_empty() {
            tracing::info!(permission = %permission, "access denied: permission not held");
            return Err(AccessDenied.into());
        }
        Ok(grants)
    }
}

impl fmt::Debug for Caller<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Caller")
            .field("principal", &self.principal)
            .finish_non_exhaustive()
    }
}

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "access statement failed"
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

pub(crate) const fn is_permission_code(code: &str) -> bool {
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
    dots == 2 && !segment_start
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_codes_have_three_segments() {
        for ok in [
            "platform.company.read",
            "a.b.c",
            "people.employee_doc.update2",
        ] {
            assert!(is_permission_code(ok), "{ok}");
        }
        for bad in [
            "",
            "platform.company",
            "a.b.c.d",
            "Platform.company.read",
            ".a.b",
            "a..b",
            "a.b.",
            "a.b.1c",
            "a-b.c.d",
        ] {
            assert!(!is_permission_code(bad), "{bad}");
        }
        assert_eq!(ROLE_ASSIGN.module(), "platform");
    }

    #[test]
    fn denied_maps_to_forbidden_without_naming_the_permission() {
        let error = AppError::from(AccessDenied);
        assert_eq!(error.code, ErrorCode::Forbidden);
        assert!(!error.message.contains("platform"));
    }
}
