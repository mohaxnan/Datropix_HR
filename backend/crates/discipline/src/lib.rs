//! Layer 3 module `discipline` (الجزاءات; architecture/module-boundaries.md). Card T-0124,
//! migration 0022.
//!
//! - [`rules`] — the pure rules: penalty steps, the money a penalty takes, the occurrence, the
//!   default table of the model work regulation;
//! - [`types`] — the violation table as DATA per company (seeded on first use, edited by HR);
//! - [`violations`] — record a violation with the investigation: the table proposes the penalty of
//!   the occurrence (180-day look-back), frozen and sent for approval in ONE transaction; preview,
//!   read, list;
//! - [`decision`] — the worker job that applies an approval decision;
//! - [`payroll`] — what the payroll module calls: hold the approved money penalties while a run is
//!   calculated, mark them deducted when the run is locked;
//! - [`case`] — the employee side (T-0142): charge notice, written statement + window (approve
//!   guard), acknowledgement of the decision, the case timeline;
//! - [`objections`] — one written objection per approved penalty within the Art. 72 deadline,
//!   decided by a holder of `discipline.objection.decide` (never the employee, never the recorder);
//! - [`log`] — every violation in reach: searched, filtered, sorted, counted, with the place of each in the list (T-0299);
//! - [`exemptions`] — exempting from an approved penalty, and what it does to the money (T-0299);
//! - [`severities`] — how serious a violation can be, a list of the company (T-0327);
//! - [`audience`] — whom a rule applies to (T-0299);
//! - [`reports`] — what a manager reported, a violation only once it is approved (T-0299);
//! - [`attachments`] — the files of a violation (T-0299);
//! - [`deadlines`] — the statement / objection / answer deadlines (official holidays from leave);
//! - [`demo`] — synthetic demo data (local demo only).
//!
//! Every API service opens the caller's tenant transaction, checks its permission FIRST (scoped on
//! the employee through the people directory), and audits every write in the same transaction
//! (never the investigation text).

pub mod attachments;
pub mod audience;
pub mod case;
pub mod categories;
pub mod deadlines;
pub mod decision;
pub mod demo;
pub mod exemptions;
pub mod log;
pub mod objections;
pub mod open_cases;
pub mod payroll;
pub mod reporting;
pub mod reports;
pub mod rules;
pub mod severities;
pub mod types;
pub mod violations;

use std::sync::Arc;

use access::{Caller, DefaultRole, Permission, PermissionDef, Target};
use approvals::Approvals;
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::BuiltinType;
use chrono::NaiveDate;
use db::{Database, DbError, TenantTx};
use kernel::{AppError, Clock, FieldError};
use people::directory::{EmployeeFacts, PeopleDirectory};

/// View the violation table and the violations of people in scope.
pub const VIOLATION_READ: Permission = Permission::new("discipline.violation.read");
/// Record a violation of someone in scope and send the penalty for approval.
pub const VIOLATION_RECORD: Permission = Permission::new("discipline.violation.record");
/// Manage the violation and penalty table.
pub const RULE_MANAGE: Permission = Permission::new("discipline.rule.manage");
/// Decide the objections of people in scope to approved penalties (T-0142).
pub const OBJECTION_DECIDE: Permission = Permission::new("discipline.objection.decide");
/// Exempt people in scope from approved penalties, never oneself (T-0299).
pub const VIOLATION_EXEMPT: Permission = Permission::new("discipline.violation.exempt");
/// Report violations of people in scope for approval (T-0299).
pub const VIOLATION_REPORT: Permission = Permission::new("discipline.violation.report");

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migration 0022.
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: VIOLATION_READ,
        description: "View the violation table and the violations of people in scope",
        roles: &[
            DefaultRole::HrAdmin,
            DefaultRole::HrOfficer,
            DefaultRole::Manager,
            DefaultRole::Employee,
        ],
    },
    PermissionDef {
        permission: VIOLATION_RECORD,
        description: "Record violations of people in scope and send the penalty for approval",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: RULE_MANAGE,
        description: "Manage the violation and penalty table",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: OBJECTION_DECIDE,
        description: "Decide the objections of people in scope to approved penalties (never one's own, never as the recorder)",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: VIOLATION_EXEMPT,
        description: "Exempt people in scope from approved penalties (never oneself)",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: VIOLATION_REPORT,
        description: "Report violations of people in scope for approval",
        roles: &[
            DefaultRole::HrAdmin,
            DefaultRole::HrOfficer,
            DefaultRole::Manager,
        ],
    },
];

/// The approvals request type of a disciplinary penalty.
pub const APPROVAL_TYPE_CODE: &str = "discipline_penalty";
/// The module name in the approvals events.
pub const MODULE: &str = "discipline";

/// The built-in approvals type with the default chain: the employee's direct manager (3 days, then
/// escalate) → HR administrator (card T-0124 D5).
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "اعتماد جزاء تأديبي",
        name_en: "Disciplinary penalty",
        default_steps: vec![
            StepSpec {
                actor: StepActor::DirectManager,
                membership_id: None,
                role_code: None,
                manager_level: Some(1),
                sla_days: 3,
                on_timeout: OnTimeout::Escalate,
                if_no_actor: None,
                reassign_to_membership_id: None,
            },
            StepSpec {
                actor: StepActor::Role,
                membership_id: None,
                role_code: Some(DefaultRole::HrAdmin.code().to_owned()),
                manager_level: None,
                sla_days: 0,
                on_timeout: OnTimeout::Escalate,
                if_no_actor: None,
                reassign_to_membership_id: None,
            },
        ],
    }
}

/// Detail code (field `employee_id`): nobody records a violation on his own employee record
/// (conflict of interest, card T-0136).
pub const OWN_VIOLATION_RECORD: &str = "OWN_VIOLATION_RECORD";
/// Detail code (field `request_id`): nobody cancels the penalty request of a violation about
/// himself, whatever his role (card T-0136).
pub const OWN_VIOLATION_CANCEL: &str = "OWN_VIOLATION_CANCEL";

/// The discipline rule on cancelling a penalty request: the person the violation is about never
/// cancels it, on any path (the generic `/v1/approvals/requests/{id}/cancel` included). Other
/// request types are not touched — an employee still cancels his own leave or loan request.
#[derive(Debug, Clone, Copy, Default)]
pub struct OwnPenaltyCancelGuard;

impl approvals::CancelGuard for OwnPenaltyCancelGuard {
    fn check(&self, attempt: &approvals::CancelAttempt<'_>) -> Result<(), AppError> {
        if [APPROVAL_TYPE_CODE, reports::APPROVAL_TYPE_CODE].contains(&attempt.request_type_code)
            && attempt.subject_membership == Some(attempt.caller_membership)
        {
            return Err(AppError {
                code: kernel::ErrorCode::Forbidden,
                message: "Nobody cancels the penalty request of a violation about himself."
                    .to_owned(),
                details: vec![kernel::FieldError {
                    field: "request_id".to_owned(),
                    code: OWN_VIOLATION_CANCEL.to_owned(),
                }],
            });
        }
        Ok(())
    }
}

/// The discipline cancel guard, for every approvals engine that can cancel requests.
pub fn cancel_guard() -> Arc<dyn approvals::CancelGuard> {
    Arc::new(OwnPenaltyCancelGuard)
}

/// The discipline decide guard (T-0142): no APPROVE of a penalty while the employee's statement
/// window is open and he has not answered. For every approvals engine that decides requests.
pub fn decide_guard(clock: Arc<dyn Clock>) -> Arc<dyn approvals::DecideGuard> {
    Arc::new(case::StatementWindowGuard { clock })
}

/// The pay item of the basic salary, as on a payslip.
pub(crate) const BASIC_ITEM: &str = "BASIC";

/// The monthly wage whose thirtieth is the day of a penalty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MonthlyWage {
    /// The basic salary: nobody chose another one.
    Basic,
    Of {
        /// Halalas.
        monthly: i64,
        /// The codes of the pay items it was worked out from, those he has; the basic salary first.
        items: Vec<String>,
    },
    /// The chosen base cannot be worked out for him: the basic salary counts, and the proposal says so.
    NotWorkedOut,
}

pub type PenaltyWageFuture<'a> =
    std::pin::Pin<Box<dyn Future<Output = Result<MonthlyWage, AppError>> + Send + 'a>>;

/// What the company chose to price a penalty from (payroll depends on discipline, so it comes in through this port; T-0280). It
/// is read while a violation is recorded or previewed: a recorded penalty keeps its amount.
pub trait PenaltyWage: Send + Sync {
    /// Of `employee`, whose contract covers `on`, the day of the violation.
    fn monthly<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employee: &'a people::payroll::PayrollEmployee,
        on: NaiveDate,
    ) -> PenaltyWageFuture<'a>;
}

/// Always the basic salary: without payroll, as in unit tests.
#[derive(Debug, Clone, Copy, Default)]
pub struct BasicSalary;

impl PenaltyWage for BasicSalary {
    fn monthly<'a>(
        &'a self,
        _: &'a mut TenantTx,
        _: &'a people::payroll::PayrollEmployee,
        _: NaiveDate,
    ) -> PenaltyWageFuture<'a> {
        Box::pin(async { Ok(MonthlyWage::Basic) })
    }
}

/// The module: database, the approvals engine (with the people directory) and the clock.
#[derive(Clone)]
pub struct Discipline {
    pub database: Database,
    pub approvals: Approvals,
    /// What a day of a penalty is priced from; the api wires `payroll::full_month::PenaltyWages`.
    pub penalty_wage: Arc<dyn PenaltyWage>,
    /// The run that holds a penalty; the api wires `payroll::penalty_runs::HoldingRuns` (T-0299).
    pub penalty_runs: Arc<dyn exemptions::PenaltyRuns>,
}

impl Discipline {
    pub fn new(database: Database, clock: Arc<dyn Clock>) -> Self {
        Discipline {
            // Submits only; decisions go through the api's generic approvals engine, which carries
            // the decide guards (`decide_guard`, wired in bins/api routes/approvals.rs).
            approvals: Approvals::new(database.clone(), Arc::new(PeopleDirectory), clock)
                .with_cancel_guard(cancel_guard()),
            database,
            penalty_wage: Arc::new(BasicSalary),
            penalty_runs: Arc::new(exemptions::NoRuns),
        }
    }

    #[must_use]
    pub fn with_penalty_wage(mut self, wage: Arc<dyn PenaltyWage>) -> Self {
        self.penalty_wage = wage;
        self
    }

    #[must_use]
    pub fn with_penalty_runs(mut self, runs: Arc<dyn exemptions::PenaltyRuns>) -> Self {
        self.penalty_runs = runs;
        self
    }

    /// Today in Saudi Arabia.
    pub fn today(&self) -> NaiveDate {
        approvals::saudi_date(self.approvals.clock.now())
    }
}

/// Seeds the approvals type, the default violation table, its categories and the severities the first time discipline is used.
/// Runs in the caller's transaction; concurrent first uses are safe (ON CONFLICT).
pub async fn ensure_setup(tx: &mut TenantTx) -> Result<(), AppError> {
    approvals::config::ensure_builtin_type(tx, &approval_type()).await?;
    approvals::config::ensure_builtin_type(tx, &reports::approval_type()).await?;
    types::seed_defaults(tx).await?;
    // After the rules: their categories get a name.
    categories::seed_defaults(tx).await?;
    severities::seed_defaults(tx).await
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

/// Whether the caller holds `permission` on `employee_id`, without an error either way.
pub(crate) async fn holds_on(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
    employee_id: uuid::Uuid,
) -> Result<bool, AppError> {
    let subject = people::directory::subject_of_employee(tx, employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    match caller
        .require_for(tx, permission, &Target::Subject(subject))
        .await
    {
        Ok(_) => Ok(true),
        Err(refused) if refused.code == kernel::ErrorCode::Forbidden => Ok(false),
        Err(error) => Err(error),
    }
}

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "discipline statement failed"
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
                .all(|def| def.permission.module() == "discipline")
        );
    }

    #[test]
    fn the_default_chain_is_valid() {
        assert!(approvals::chain::validate_steps(&approval_type().default_steps).is_ok());
    }
}
