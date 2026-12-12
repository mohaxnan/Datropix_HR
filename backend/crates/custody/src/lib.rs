//! Layer 3 module `custody` (العهدة; architecture/module-boundaries.md). Card T-0124, migration 0022.
//!
//! - [`assets`] — the company's asset catalog (laptop, phone, vehicle, card …): add, edit, retire;
//! - [`assignments`] — hand an asset to an employee (condition out + signed acknowledgement), the
//!   employee's own acknowledgement in the app, the return (condition in);
//! - [`clearance`] — the outstanding (not returned) custody of an employee: the read the
//!   end-of-service module calls ([`clearance::outstanding_of`]) and the clearance endpoint;
//! - [`demo`] — synthetic demo data (local demo only).
//!
//! Every API service opens the caller's tenant transaction, checks its permission FIRST (scoped on
//! the employee through the people directory), and audits every write in the same transaction.

pub mod assets;
pub mod assignments;
pub mod clearance;
pub mod demo;

use std::sync::Arc;

use access::{Caller, DefaultRole, Permission, PermissionDef, Target};
use chrono::{Duration, NaiveDate};
use db::{Database, DbError, TenantTx};
use kernel::{AppError, Clock, FieldError};
use people::directory::EmployeeFacts;

/// View the asset catalog.
pub const ASSET_READ: Permission = Permission::new("custody.asset.read");
/// Add, edit and retire assets.
pub const ASSET_MANAGE: Permission = Permission::new("custody.asset.manage");
/// View custody assignments and the clearance of people in scope.
pub const ASSIGNMENT_READ: Permission = Permission::new("custody.assignment.read");
/// Assign custody and record returns for people in scope.
pub const ASSIGNMENT_MANAGE: Permission = Permission::new("custody.assignment.manage");

const HR: &[DefaultRole] = &[DefaultRole::HrAdmin, DefaultRole::HrOfficer];

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migration 0022.
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: ASSET_READ,
        description: "View the custody asset catalog",
        roles: HR,
    },
    PermissionDef {
        permission: ASSET_MANAGE,
        description: "Add, edit and retire custody assets",
        roles: HR,
    },
    PermissionDef {
        permission: ASSIGNMENT_READ,
        description: "View custody assignments and clearance of people in scope",
        roles: &[
            DefaultRole::HrAdmin,
            DefaultRole::HrOfficer,
            DefaultRole::Manager,
            DefaultRole::Employee,
        ],
    },
    PermissionDef {
        permission: ASSIGNMENT_MANAGE,
        description: "Assign custody to people in scope and record returns",
        roles: HR,
    },
];

/// Saudi Arabia is UTC+3 all year (no daylight saving).
const SAUDI_OFFSET: Duration = Duration::hours(3);

/// The module: database and clock.
#[derive(Clone)]
pub struct Custody {
    pub database: Database,
    pub clock: Arc<dyn Clock>,
}

impl Custody {
    pub fn new(database: Database, clock: Arc<dyn Clock>) -> Self {
        Custody { database, clock }
    }

    /// Today in Saudi Arabia.
    pub fn today(&self) -> NaiveDate {
        (self.clock.now() + SAUDI_OFFSET).date_naive()
    }
}

/// Permission `permission` on `employee_id`: 403 when the caller holds it nowhere (no hint whether
/// the employee exists), then 404 for an unknown employee, then 403 when out of scope.
pub(crate) async fn require_on_employee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
    employee_id: uuid::Uuid,
) -> Result<EmployeeFacts, AppError> {
    caller.grants(tx, permission).await?;
    let facts = people::directory::employee_facts(tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let subject = people::directory::subject_of_employee(tx, employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    caller
        .require_for(tx, permission, &Target::Subject(subject))
        .await?;
    Ok(facts)
}

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "custody statement failed"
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

pub(crate) fn invalid(field: &str, code: &str) -> AppError {
    AppError::validation(vec![field_error(field, code)])
}

/// 409 with one field code.
pub(crate) fn conflict(message: &str, field: &str, code: &str) -> AppError {
    AppError {
        code: kernel::ErrorCode::Conflict,
        message: message.to_owned(),
        details: vec![field_error(field, code)],
    }
}

/// A unique-key clash → 409 `DUPLICATE` on `field`; any other failure as [`query_failed`].
pub(crate) fn unique_conflict(
    field: &'static str,
    message: &'static str,
    what: &'static str,
) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        if let sqlx::Error::Database(db_error) = &error
            && db_error.code().as_deref() == Some("23505")
        {
            return conflict(message, field, "DUPLICATE");
        }
        query_failed(what)(error)
    }
}

/// Trims an optional free text; `None` when empty. `TOO_LONG` above `max` characters.
pub(crate) fn clean_text(
    value: Option<&str>,
    field: &str,
    max: usize,
    problems: &mut Vec<FieldError>,
) -> Option<String> {
    let value = value.map(str::trim).filter(|v| !v.is_empty())?;
    if value.chars().count() > max {
        problems.push(field_error(field, "TOO_LONG"));
    }
    Some(value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_are_well_formed() {
        let registry = access::Registry::new(&[PERMISSIONS]);
        assert_eq!(registry.problems(), Vec::<String>::new());
        assert!(
            PERMISSIONS
                .iter()
                .all(|def| def.permission.module() == "custody")
        );
    }

    #[test]
    fn texts_are_trimmed_and_bounded() {
        let mut problems = Vec::new();
        assert_eq!(clean_text(Some("  "), "note", 5, &mut problems), None);
        assert_eq!(
            clean_text(Some(" ab "), "note", 5, &mut problems),
            Some("ab".to_owned())
        );
        assert!(problems.is_empty());
        clean_text(Some("abcdef"), "note", 5, &mut problems);
        assert_eq!(problems.len(), 1);
    }
}
