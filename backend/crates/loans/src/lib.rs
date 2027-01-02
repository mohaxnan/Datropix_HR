//! Layer 3 module `loans` (architecture/module-boundaries.md). Card T-0122, migration 0021.
//!
//! - [`schedule`] — the pure arithmetic: split a principal into monthly installments;
//! - [`loans`] — request a loan or salary advance (the loan row, its schedule and its approvals
//!   request in ONE transaction), read, list, early settlement, outstanding balance;
//! - [`decision`] — the worker job that applies an approval decision (ACTIVE / REJECTED /
//!   CANCELLED), subscribed to the approvals outbox events;
//! - [`payroll`] — what the payroll module calls: hold the installments due in a run while it is
//!   calculated, mark them DEDUCTED when the run is locked; [`postpone_month`] moves the installment of a
//!   skipped payroll month to one added month at the end of the loan (T-0244 S5, T-0279);
//! - [`settlement`] — what the end-of-service module calls: the outstanding balance of an
//!   employee and settling it when the settlement is confirmed;
//! - [`paper`] — the signed paper of a loan, and who may open it (T-0208);
//! - [`demo`] — synthetic demo data (local demo only);
//! - [`policy`] — the company loan policy (card T-0154, spec 13 §9): eligibility lines, preview;
//! - [`lifecycle`] — after approval (T-0154): record the payment made outside the system,
//!   postpone, reschedule, early payment (full / partial), cancel before payment;
//! - [`month_changes`] — skip one month, take the skip back, change one month's amount (T-0279 S1); the rules
//!   are in [`month_plan`];
//! - [`changes`] — the employee's change requests through the approvals type `loan_change`;
//! - [`consent`] — the consent above a tenth of the wage: needed, there, refused without it (T-0228);
//! - [`consent_answer`] — the employee's own yes or no in the app, with the figures he saw (T-0228);
//! - [`types`] — the company's own types of loan and their ways of payout (T-0279 S4);
//! - [`run_payout`] — a loan paid out with the employee's payroll run (T-0279 S5);
//! - [`additions`] — what is added to the guarantors or the description after the request (T-0279 S3);
//! - [`settlements`] — the early payments of a loan with their notes and files (T-0279 S3);
//! - [`timeline`] / [`statement`] — the loan's history and its PDF statement.
//!
//! Rules that hold everywhere (T-0154): no installment is deducted before the loan's payment is
//! recorded (loans from before migration 0036 count as paid out); the non-cancelled installments
//! always sum to the principal; a payroll-held or deducted installment never moves; nobody pays
//! out, postpones, reschedules, settles or cancels his own loan.
//!
//! Every API service opens the caller's tenant transaction, checks its permission FIRST (scoped on
//! the employee through the people directory), and audits every write in the same transaction.

pub mod additions;
pub mod changes;
pub mod consent;
pub mod consent_answer;
pub mod decision;
pub mod demo;
pub mod entity_policy;
pub mod forgive;
pub mod lifecycle;
#[allow(clippy::module_inception)]
pub mod loans;
pub mod month_changes;
pub mod month_plan;
mod notices;
pub mod paper;
pub mod payroll;
pub mod policy;
pub mod repeat;
pub mod reporting;
pub mod run_payout;
pub mod schedule;
pub mod settlement;
pub mod settlements;
pub mod statement;
pub mod timeline;
pub mod types;

pub use payroll::{MonthPostponed, postpone_month};

use std::future::Future;
use std::pin::Pin;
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
/// Forgive what is left of a loan ([`forgive`], T-0279 S4).
pub const LOAN_FORGIVE: Permission = Permission::new("loans.loan.forgive");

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
    // No ready role: the company owner gives it to whom he wants.
    PermissionDef {
        permission: LOAN_FORGIVE,
        description: "Forgive what is left of a loan for employees in scope, with a written reason (never one's own)",
        roles: &[],
    },
];

/// The approvals request type of loans and advances.
pub const APPROVAL_TYPE_CODE: &str = "loan";
/// The approvals request type of an employee's loan change request (T-0154).
pub const CHANGE_APPROVAL_TYPE_CODE: &str = "loan_change";
/// Outbox events other modules (spec 11 tasks, T-0148) may subscribe to; payloads hold ids only.
pub const LOAN_DISBURSED_EVENT: jobs::EventType = jobs::EventType::from_static("loan.disbursed");
pub const LOAN_COMPLETED_EVENT: jobs::EventType = jobs::EventType::from_static("loan.completed");
pub const LOAN_CHANGE_DECIDED_EVENT: jobs::EventType =
    jobs::EventType::from_static("loan.change.decided");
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

/// The built-in approvals type of a loan change request: HR administrator (card T-0154 §6).
pub fn change_approval_type() -> BuiltinType {
    BuiltinType {
        code: CHANGE_APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "طلب تعديل سلفة",
        name_en: "Loan change request",
        default_steps: vec![StepSpec {
            actor: StepActor::Role,
            membership_id: None,
            role_code: Some(DefaultRole::HrAdmin.code().to_owned()),
            manager_level: None,
            sla_days: 3,
            on_timeout: OnTimeout::Escalate,
            if_no_actor: None,
            reassign_to_membership_id: None,
        }],
    }
}

/// The 409 detail code of a loan change refused because a payroll run of the month it touches is
/// being processed at that moment (T-0164). Transient: the same change succeeds a moment later.
pub const PAYROLL_BUSY: &str = "PAYROLL_BUSY";

/// The future a [`PayrollMonths`] port returns.
pub type MonthsFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, AppError>> + Send + 'a>>;

/// 409 [`PAYROLL_BUSY`].
pub(crate) fn payroll_busy() -> AppError {
    conflict(
        "The payroll of this month is being processed right now; try again in a moment.",
        "month",
        PAYROLL_BUSY,
    )
}

/// A payroll run as a change of a loan sees it ([`PayrollMonths::hold_runs`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayRun {
    pub id: uuid::Uuid,
    /// The first day of its month.
    pub month: NaiveDate,
    /// DRAFT or CALCULATED: it may let an installment go and be calculated again. Every other run closes its month.
    pub open: bool,
    /// REVIEWED or APPROVED: calculated and not locked yet, so what it was calculated from must stay.
    pub sent: bool,
    /// A trial run is never sent or paid: it closes no month.
    pub trial: bool,
    /// A bank file of it was exported, also when it was reopened since: the bank may have paid what it carries.
    pub bank_file: bool,
}

/// What loans needs to know of payroll (payroll depends on loans, so it comes in through this
/// port; `payroll::time_locks::LockedMonths` implements it): the runs that pay an employee. What they mean for a
/// schedule is in [`month_plan`]: no change puts an installment into the month of a run that was sent, approved,
/// locked or skipped (T-0164, T-0279).
pub trait PayrollMonths: Send + Sync {
    /// The runs of the month starting `from` and later that pay `employee`, and the runs `holders`, locked until the
    /// transaction ends (T-0279), so a change and a payroll transition never pass each other. A run of a pay group that
    /// does not pay him is left out. Never waits: 409 [`PAYROLL_BUSY`] while one of them is being processed. Payroll
    /// locks its run before the loans; as this never waits, it is safe behind a loan lock too.
    fn hold_runs<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employee: uuid::Uuid,
        from: NaiveDate,
        holders: &'a [uuid::Uuid],
    ) -> MonthsFuture<'a, Vec<PayRun>>;

    /// The same runs, only read: for what is shown and not saved.
    fn read_runs<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employee: uuid::Uuid,
        from: NaiveDate,
        holders: &'a [uuid::Uuid],
    ) -> MonthsFuture<'a, Vec<PayRun>>;

    /// Asks for a new calculation of those of `runs` that are calculated and stand in the month starting `from` or
    /// later: what they deduct from `employee` changed.
    fn recalculate<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employee: uuid::Uuid,
        from: NaiveDate,
        runs: &'a [PayRun],
    ) -> MonthsFuture<'a, ()>;
}

/// Who is known to leave (eos depends on loans and payroll, so it comes in through this port;
/// `eos::leavers::KnownLeavers` implements it, T-0279 S5).
pub trait Leavers: Send + Sync {
    /// Those of `employees` whose exit is decided: a confirmed exit case, one still a draft that an approved resignation or a
    /// decision on the end of the contract opened, or a settlement that was sent or confirmed. Whatever their last day.
    fn among<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [uuid::Uuid],
    ) -> MonthsFuture<'a, std::collections::HashSet<uuid::Uuid>>;

    /// The last working day of the latest confirmed settlement of each of `employees` who has one and no other one that is open: what becomes
    /// known later is in no settlement (q1144-9).
    fn settled_to<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [uuid::Uuid],
    ) -> MonthsFuture<'a, std::collections::HashMap<uuid::Uuid, NaiveDate>>;

    /// Those of `employees` who have a settlement that is not cancelled with the addition `code` typed by hand, each with the last working
    /// day of the latest such settlement. What this item stands for up to that day is paid there, so no run takes it (q1150-1).
    fn settled_by_hand<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [uuid::Uuid],
        code: &'a str,
    ) -> MonthsFuture<'a, std::collections::HashMap<uuid::Uuid, NaiveDate>>;

    /// Those of `requests`, approved requests that are paid as the addition `code`, that a settlement which is not cancelled pays by an
    /// addition of its own (q1150-3): no run takes them.
    fn requests_in_settlement<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        code: &'a str,
        requests: &'a [uuid::Uuid],
    ) -> MonthsFuture<'a, std::collections::HashSet<uuid::Uuid>>;

    /// The days of `employees` whose attendance a settlement that is not cancelled leaves out, in the months it pays: (employee, first of the
    /// month, day). Nobody pays or takes a later change of one (q1200-4). None, unless the settlements say so.
    fn days_left_out<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _employees: &'a [uuid::Uuid],
    ) -> MonthsFuture<'a, std::collections::HashSet<(uuid::Uuid, NaiveDate, NaiveDate)>> {
        Box::pin(async { Ok(std::collections::HashSet::new()) })
    }
}

/// No payroll lock is known (unit tests): every month counts as open. Production wires
/// `payroll::time_locks::LockedMonths` in the api and the worker.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoPayrollMonths;

impl PayrollMonths for NoPayrollMonths {
    fn hold_runs<'a>(
        &'a self,
        _: &'a mut TenantTx,
        _: uuid::Uuid,
        _: NaiveDate,
        _: &'a [uuid::Uuid],
    ) -> MonthsFuture<'a, Vec<PayRun>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn read_runs<'a>(
        &'a self,
        _: &'a mut TenantTx,
        _: uuid::Uuid,
        _: NaiveDate,
        _: &'a [uuid::Uuid],
    ) -> MonthsFuture<'a, Vec<PayRun>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn recalculate<'a>(
        &'a self,
        _: &'a mut TenantTx,
        _: uuid::Uuid,
        _: NaiveDate,
        _: &'a [PayRun],
    ) -> MonthsFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
}

/// The loans decide guard (T-0228): no final approval of a loan that needs the employee's consent and has
/// none. For every approvals engine that decides requests.
pub fn decide_guard(clock: Arc<dyn Clock>) -> Arc<dyn approvals::DecideGuard> {
    Arc::new(consent::ConsentGuard { clock })
}

/// The module: database, the approvals engine (with the people directory), the clock and the
/// payroll port.
#[derive(Clone)]
pub struct Loans {
    pub database: Database,
    pub approvals: Approvals,
    pub payroll_months: Arc<dyn PayrollMonths>,
    /// Who is known to leave. Without it a loan has only the ways of payout its type allows.
    pub leavers: Option<Arc<dyn Leavers>>,
}

impl Loans {
    pub fn new(database: Database, clock: Arc<dyn Clock>) -> Self {
        Loans {
            approvals: Approvals::new(database.clone(), Arc::new(PeopleDirectory), clock),
            database,
            payroll_months: Arc::new(NoPayrollMonths),
            leavers: None,
        }
    }

    /// With the payroll module's locked months (composition root).
    pub fn with_payroll_months(mut self, months: Arc<dyn PayrollMonths>) -> Self {
        self.payroll_months = months;
        self
    }

    /// With the port of the end of service (composition root).
    pub fn with_leavers(mut self, leavers: Arc<dyn Leavers>) -> Self {
        self.leavers = Some(leavers);
        self
    }

    /// Now (the module clock).
    pub fn now(&self) -> chrono::DateTime<chrono::Utc> {
        self.approvals.clock.now()
    }

    /// Today in Saudi Arabia.
    pub fn today(&self) -> NaiveDate {
        approvals::saudi_date(self.approvals.clock.now())
    }
}

/// Seeds the approvals type `loan` with its default chain the first time loans are used. Runs in
/// the caller's transaction; concurrent first uses are safe (ON CONFLICT).
pub async fn ensure_setup(tx: &mut TenantTx) -> Result<(), AppError> {
    approvals::config::ensure_builtin_type(tx, &approval_type()).await?;
    approvals::config::ensure_builtin_type(tx, &change_approval_type()).await
}

/// Detail code: the caller's own loan.
pub const OWN_LOAN: &str = "OWN_LOAN";

/// 400 `loan_id` / `OWN_LOAN`: nobody pays out, changes, settles or cancels his own loan, whatever
/// his role (checked after the permission check, so an outsider learns nothing new).
pub(crate) async fn forbid_own_loan(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: uuid::Uuid,
) -> Result<(), AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    if own == Some(employee_id) {
        return Err(invalid("loan_id", OWN_LOAN));
    }
    Ok(())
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
    fn the_default_chains_are_valid() {
        assert!(approvals::chain::validate_steps(&approval_type().default_steps).is_ok());
        assert!(approvals::chain::validate_steps(&change_approval_type().default_steps).is_ok());
    }
}
