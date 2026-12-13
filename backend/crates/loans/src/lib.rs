//! Layer 3 module `loans` (architecture/module-boundaries.md). Card T-0122, migration 0021.
//!
//! - [`schedule`] — the pure arithmetic: split a principal into monthly installments;
//! - [`loans`] — request a loan or salary advance (the loan row, its schedule and its approvals
//!   request in ONE transaction), read, list, early settlement, outstanding balance;
//! - [`decision`] — the worker job that applies an approval decision (ACTIVE / REJECTED /
//!   CANCELLED), subscribed to the approvals outbox events;
//! - [`payroll`] — what the payroll module calls: hold the installments due in a run while it is
//!   calculated, mark them DEDUCTED when the run is locked;
//! - [`settlement`] — what the end-of-service module calls: the outstanding balance of an
//!   employee and settling it when the settlement is confirmed;
//! - [`demo`] — synthetic demo data (local demo only).
//!
//! Every API service opens the caller's tenant transaction, checks its permission FIRST (scoped on
//! the employee through the people directory), and audits every write in the same transaction.

pub mod decision;
pub mod demo;
#[allow(clippy::module_inception)]
pub mod loans;
pub mod payroll;
pub mod reporting;
pub mod schedule;
pub mod settlement;

use std::sync::Arc;

use access::{Caller, DefaultRole, Permission, PermissionDef, Target};
use approvals::Approvals;
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::BuiltinType;
use chrono::NaiveDate;
use db::{Database, DbError, TenantTx};
use kernel::{AppError, Clock, FieldError};
use people::directory::{EmployeeFacts, PeopleDirectory};

/// View loans and salary advances of people in scope.
pub const LOAN_READ: Permission = Permission::new("loans.loan.read");
/// Request a loan or advance for oneself.
pub const LOAN_REQUEST: Permission = Permission::new("loans.loan.request");
/// Request a loan or advance for another employee in scope.
pub const LOAN_REQUEST_ON_BEHALF: Permission = Permission::new("loans.loan.request_on_behalf");
/// Change loans (postpone, reschedule, cancel) and record early settlements.
pub const LOAN_MANAGE: Permission = Permission::new("loans.loan.manage");
/// Record the payment of an approved loan to the employee (card T-0154).
pub const LOAN_DISBURSE: Permission = Permission::new("loans.loan.disburse");

const EVERYONE: &[DefaultRole] = &[
    DefaultRole::HrAdmin,
    DefaultRole::HrOfficer,
    DefaultRole::Manager,
    DefaultRole::Employee,
];

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migration 0021.
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: LOAN_READ,
        description: "View loans and salary advances of people in scope",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: LOAN_REQUEST,
        description: "Request a loan or salary advance for oneself",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: LOAN_REQUEST_ON_BEHALF,
        description: "Request a loan or salary advance for another employee in scope",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: LOAN_MANAGE,
        description: "Change loans (postpone, reschedule, cancel) and record early settlements",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: LOAN_DISBURSE,
        description: "Record the payment of approved loans to employees in scope (never one's own)",
        roles: &[DefaultRole::HrAdmin],
    },
];

/// The approvals request type of loans and advances.
pub const APPROVAL_TYPE_CODE: &str = "loan";
/// The module name in the approvals events.
pub const MODULE: &str = "loans";

/// The built-in approvals type with the default chain: direct manager (3 days, then escalate) →
/// HR administrator (card T-0122 D4).
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "طلب سلفة أو قرض",
        name_en: "Loan or salary advance",
        default_steps: vec![
            StepSpec {
                actor: StepActor::DirectManager,
                membership_id: None,
                role_code: None,
                manager_level: Some(1),
                sla_days: 3,
                on_timeout: OnTimeout::Escalate,
                if_no_actor: None,
            },
            StepSpec {
                actor: StepActor::Role,
                membership_id: None,
                role_code: Some(DefaultRole::HrAdmin.code().to_owned()),
                manager_level: None,
                sla_days: 0,
                on_timeout: OnTimeout::Escalate,
                if_no_actor: None,
            },
        ],
    }
}

/// The module: database, the approvals engine (with the people directory) and the clock.
#[derive(Clone)]
pub struct Loans {
    pub database: Database,
    pub approvals: Approvals,
}

impl Loans {
    pub fn new(database: Database, clock: Arc<dyn Clock>) -> Self {
        Loans {
            approvals: Approvals::new(database.clone(), Arc::new(PeopleDirectory), clock),
            database,
        }
    }

    /// Today in Saudi Arabia.
    pub fn today(&self) -> NaiveDate {
        approvals::saudi_date(self.approvals.clock.now())
    }
}

/// Seeds the approvals type `loan` with its default chain the first time loans are used. Runs in
/// the caller's transaction; concurrent first uses are safe (ON CONFLICT).
pub async fn ensure_setup(tx: &mut TenantTx) -> Result<(), AppError> {
    approvals::config::ensure_builtin_type(tx, &approval_type()).await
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
            "loans statement failed"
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
                .all(|def| def.permission.module() == "loans")
        );
    }

    #[test]
    fn the_default_chain_is_valid() {
        assert!(approvals::chain::validate_steps(&approval_type().default_steps).is_ok());
    }
}
