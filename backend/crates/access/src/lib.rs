//! Layer 1 `access` (architecture/module-boundaries.md): roles, permissions, role assignments and
//! data scopes. Public interface: `require(permission, scope)`.
//!
//! STUB until T-0094 (decision recorded in card T-0092): this file only holds the seam every
//! service calls before it reads or changes data (spec platform-core §6: "permission checked in
//! service layer; UI hiding is never security"):
//! - [`Principal`]: the authenticated caller (built by authentication only, never from request input);
//! - [`AccessControl`]: the permission check, called inside the caller's tenant transaction;
//! - [`DenyAll`]: the default implementation. Until T-0094 replaces it, every check fails, so no
//!   protected endpoint can be used by accident.
//!
//! T-0094 owns this crate and may reshape these types (e.g. add data scopes).

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use db::TenantTx;
use kernel::{AppError, ErrorCode, TenantContext, UserId};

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
}

impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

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

/// The future returned by [`AccessControl::require`].
pub type RequireFuture<'a> = Pin<Box<dyn Future<Output = Result<(), AccessDenied>> + Send + 'a>>;

/// The permission check. Called inside the caller's tenant transaction, so an implementation can
/// read role assignments under the same RLS context and snapshot as the work it guards.
pub trait AccessControl: Send + Sync {
    fn require<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        principal: &'a Principal,
        permission: Permission,
    ) -> RequireFuture<'a>;
}

/// The default: every permission is denied.
#[derive(Debug, Clone, Copy, Default)]
pub struct DenyAll;

impl AccessControl for DenyAll {
    fn require<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        _permission: Permission,
    ) -> RequireFuture<'a> {
        Box::pin(async { Err(AccessDenied) })
    }
}

/// Everything a service needs to know about its caller: who it is and how to check permissions.
#[derive(Clone, Copy)]
pub struct Caller<'a> {
    pub principal: Principal,
    pub access: &'a dyn AccessControl,
}

impl Caller<'_> {
    /// Fails with 403 FORBIDDEN unless the caller holds `permission`.
    pub async fn require(&self, tx: &mut TenantTx, permission: Permission) -> Result<(), AppError> {
        self.access
            .require(tx, &self.principal, permission)
            .await
            .map_err(AppError::from)
    }
}

impl fmt::Debug for Caller<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Caller")
            .field("principal", &self.principal)
            .finish_non_exhaustive()
    }
}

const fn is_permission_code(code: &str) -> bool {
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
    }

    #[test]
    fn denied_maps_to_forbidden_without_naming_the_permission() {
        let error = AppError::from(AccessDenied);
        assert_eq!(error.code, ErrorCode::Forbidden);
        assert!(!error.message.contains("platform"));
    }
}
