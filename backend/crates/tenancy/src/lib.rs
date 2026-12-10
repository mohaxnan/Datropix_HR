//! Layer 1 `tenancy` (architecture/module-boundaries.md): company profile, legal entities, typed
//! company settings and feature flags of ONE tenant (tables of migration 0008).
//!
//! Public interface for other modules (no permission check: they read their own tenant's
//! configuration inside their own tenant transaction):
//! - [`current_settings`] — the typed company settings (spec §7), defaults filled in;
//! - [`is_enabled`] — a feature flag's effective value.
//!
//! API services (called by the api binary): every one opens the caller's tenant transaction,
//! checks a permission through [`access::Caller`] FIRST, and every mutation writes its audit
//! event in the same transaction ([`audit::record`], spec §10, T-0040 AC-A2).
//!
//! Company profile (T-0090 D9): `tenants` stays platform-admin only; the company display names
//! are tenant settings keys (`company.*`), legal identity lives in `legal_entities`.

mod cursor;
pub mod flags;
pub mod legal_entities;
pub mod profile;
pub mod settings;

use access::Permission;
use db::DbError;
use kernel::{AppError, FieldError};

pub use flags::is_enabled;
pub use settings::current_settings;

/// View the company profile and legal entities.
pub const COMPANY_READ: Permission = Permission::new("platform.company.read");
/// Edit the company profile and create / edit legal entities.
pub const COMPANY_UPDATE: Permission = Permission::new("platform.company.update");
/// View company settings and feature flags.
pub const SETTINGS_READ: Permission = Permission::new("platform.settings.read");
/// Change company settings.
pub const SETTINGS_UPDATE: Permission = Permission::new("platform.settings.update");

/// Every permission this crate checks (T-0094 seeds them into the catalog and default roles).
pub const PERMISSIONS: [Permission; 4] =
    [COMPANY_READ, COMPANY_UPDATE, SETTINGS_READ, SETTINGS_UPDATE];

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "tenancy statement failed"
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
