//! Layer 3 module `custody` (العهدة; architecture/module-boundaries.md). Cards T-0124 (migration
//! 0022) and T-0154 B2 (migration 0049).
//!
//! - [`types`] — the company's item types and the undertaking text;
//! - [`assets`] — the company's asset catalog (laptop, phone, vehicle, card …): add, edit, take out
//!   for maintenance, retire;
//! - [`requests`] — the employee asks for an item (approvals type `custody_request`, decided by the
//!   worker through [`decision`]) or to give one back;
//! - [`assignments`] — hand an asset to an employee (condition and accessories out), his
//!   acknowledgement in the app or his objection, the return (condition in), the transfer;
//! - [`receipts`] — the printed hand-over and return receipts and the clearance;
//! - [`damage`] and [`objections`] — a damaged, lost or incomplete item: HR's decision, the employee's
//!   objection, the recovery; [`payroll`] is what payroll calls for it;
//! - [`exit`] — items charged or waived on the confirmed end-of-service settlement are closed;
//! - [`clearance`] — the outstanding (not returned) custody of an employee: the read the
//!   end-of-service module calls ([`clearance::outstanding_of`]) and the clearance endpoint;
//! - [`demo`] — synthetic demo data (local demo only).
//!
//! Every API service opens the caller's tenant transaction, checks its permission FIRST (scoped on
//! the employee through the people directory), and audits every write in the same transaction.

pub mod assets;
pub mod assignments;
pub mod clearance;
pub mod damage;
pub mod damage_files;
pub mod decision;
pub mod demo;
pub mod exit;
mod notices;
pub mod objections;
pub mod payroll;
pub mod receipts;
pub mod requests;
pub mod types;

use std::sync::Arc;

use access::{Caller, DefaultRole, Permission, PermissionDef, Target};
use approvals::Approvals;
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::BuiltinType;
use chrono::NaiveDate;
use db::{Database, DbError, TenantTx};
use kernel::{AppError, Clock, FieldError};
use people::directory::{EmployeeFacts, PeopleDirectory};

/// View the asset catalog.
pub const ASSET_READ: Permission = Permission::new("custody.asset.read");
/// Add, edit and retire assets.
pub const ASSET_MANAGE: Permission = Permission::new("custody.asset.manage");
/// View custody assignments and the clearance of people in scope.
pub const ASSIGNMENT_READ: Permission = Permission::new("custody.assignment.read");
/// Assign custody and record returns for people in scope.
pub const ASSIGNMENT_MANAGE: Permission = Permission::new("custody.assignment.manage");
/// Request an item, or the return of one, for oneself (T-0154).
pub const REQUEST_SUBMIT: Permission = Permission::new("custody.request.submit");
/// Open and decide damage cases, answer objections, waive and record payments (T-0154 B3).
pub const DAMAGE_MANAGE: Permission = Permission::new("custody.damage.manage");

const HR: &[DefaultRole] = &[DefaultRole::HrAdmin, DefaultRole::HrOfficer];
const EVERYONE: &[DefaultRole] = &[
    DefaultRole::HrAdmin,
    DefaultRole::HrOfficer,
    DefaultRole::Manager,
    DefaultRole::Employee,
];

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migrations 0022, 0049 and 0059.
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
        roles: EVERYONE,
    },
    PermissionDef {
        permission: ASSIGNMENT_MANAGE,
        description: "Assign custody to people in scope and record returns",
        roles: HR,
    },
    PermissionDef {
        permission: REQUEST_SUBMIT,
        description: "Request a custody item or its return for oneself",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: DAMAGE_MANAGE,
        description: "Decide what a damaged or lost custody item costs the employee",
        roles: &[DefaultRole::HrAdmin],
    },
];

/// The approvals request type of an employee's request for an item (T-0154).
pub const APPROVAL_TYPE_CODE: &str = "custody_request";
/// The module name in the approvals events.
pub const MODULE: &str = "custody";
/// Outbox events other modules may subscribe to; payloads hold ids only.
pub const ASSIGNMENT_ACKNOWLEDGED_EVENT: jobs::EventType =
    jobs::EventType::from_static("custody.assignment.acknowledged");
pub const ASSIGNMENT_RETURNED_EVENT: jobs::EventType =
    jobs::EventType::from_static("custody.assignment.returned");
pub const REQUEST_DECIDED_EVENT: jobs::EventType =
    jobs::EventType::from_static("custody.request.decided");
pub const DAMAGE_DECIDED_EVENT: jobs::EventType =
    jobs::EventType::from_static("custody.damage.decided");

/// The built-in approvals type with the default chain: the direct manager (3 days, then escalate;
/// spec 13 §14). A company edits it like any other path.
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "طلب عهدة",
        name_en: "Custody request",
        default_steps: vec![StepSpec {
            actor: StepActor::DirectManager,
            membership_id: None,
            role_code: None,
            manager_level: Some(1),
            sla_days: 3,
            on_timeout: OnTimeout::Escalate,
            if_no_actor: None,
            reassign_to_membership_id: None,
        }],
    }
}

/// Seeds the approvals type `custody_request` the first time an item is requested. Runs in the
/// caller's transaction; concurrent first uses are safe (ON CONFLICT).
pub async fn ensure_setup(tx: &mut TenantTx) -> Result<(), AppError> {
    approvals::config::ensure_builtin_type(tx, &approval_type()).await
}

/// The module: database, clock and the approvals engine (with the people directory).
#[derive(Clone)]
pub struct Custody {
    pub database: Database,
    pub clock: Arc<dyn Clock>,
    pub approvals: Approvals,
}

impl Custody {
    pub fn new(database: Database, clock: Arc<dyn Clock>) -> Self {
        Custody {
            approvals: Approvals::new(database.clone(), Arc::new(PeopleDirectory), clock.clone()),
            database,
            clock,
        }
    }

    /// Today in Saudi Arabia.
    pub fn today(&self) -> NaiveDate {
        approvals::saudi_date(self.clock.now())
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

/// May the caller act with `permission` on a record of `employee_id`? A record out of his reach answers
/// 404, as an unknown one does; one he may read (`custody.assignment.read`) but not act on, 403. He
/// holds one of the two somewhere: the caller checked that first. Nothing is locked here.
pub(crate) async fn require_on_record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
    employee_id: uuid::Uuid,
) -> Result<(), AppError> {
    let subject = people::directory::subject_of_employee(tx, employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let target = Target::Subject(subject);
    if covers(tx, caller, permission, &target).await? {
        Ok(())
    } else if permission != ASSIGNMENT_READ && covers(tx, caller, ASSIGNMENT_READ, &target).await? {
        Err(access::AccessDenied.into())
    } else {
        Err(AppError::not_found())
    }
}

pub(crate) async fn covers(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
    target: &Target,
) -> Result<bool, AppError> {
    match caller.grants(tx, permission).await {
        Ok(grants) => Ok(grants.covers(&caller.principal, target)),
        Err(error) if error.code == kernel::ErrorCode::Forbidden => Ok(false),
        Err(error) => Err(error),
    }
}

/// The caller's own employee file, if he has one.
pub(crate) async fn own_employee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
) -> Result<Option<uuid::Uuid>, AppError> {
    people::directory::employee_of_membership(tx, caller.principal.membership_id).await
}

/// 400 `field` OWN_CUSTODY when `employee` is the caller himself.
pub(crate) async fn refuse_own(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee: uuid::Uuid,
    field: &str,
) -> Result<(), AppError> {
    if own_employee(tx, caller).await? == Some(employee) {
        return Err(invalid(field, "OWN_CUSTODY"));
    }
    Ok(())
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
    fn the_default_chain_is_valid() {
        assert!(approvals::chain::validate_steps(&approval_type().default_steps).is_ok());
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
