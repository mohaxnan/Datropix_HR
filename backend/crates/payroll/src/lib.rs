//! Layer 3 module `payroll` (architecture/module-boundaries.md). Card T-0121, migration 0020.
//!
//! - [`components`] — the pay of an employee: contract components (basic, housing, other, read
//!   from people) + recurring components (transport, …) kept here, effective-dated;
//! - [`gosi`] — GOSI contribution rates as effective-dated DATA per regime (seeded per tenant on
//!   first use with the commonly published rates, flagged "verify before production");
//! - `attendance_month` — where a run takes attendance from: the confirmed sheet, live or not at all, and
//!   whether the sheet is still the one the run used (T-0149 part 3);
//! - `attendance_difference` — days that changed after the confirmation, in a later salary (T-0149);
//! - [`run_attendance`] — the attendance block of a run page (T-0149);
//! - [`calc`] — the pure arithmetic of one employee's month (proration, absence, late rule, unpaid
//!   leave, overtime Art. 107, one-off entries, GOSI);
//! - [`formula`] — pay formulas as data: read, checked, worked out exactly, in words (ADR-0018, T-0280 S3a);
//! - [`runs`] — the monthly run per legal entity: DRAFT → CALCULATED → REVIEWED (sent to the
//!   approvals engine, request type `payroll_run`) → APPROVED (a human decision, applied by the job
//!   in [`decision`]) → LOCKED (a manual human click). One-off entries live on the run;
//! - [`run_notes`] — notes of the payroll team on a person in a run (T-0280 S5);
//! - [`run_people`] — which people of a run its summary is about (T-0280 S5);
//! - [`entry_files`] — who may attach, open and remove the files of an entry (T-0111 F3);
//! - [`entry_history`] — who added, changed or deleted the entries of a person, and why, from the log (T-0278);
//! - [`company_names`] — the company's own entry names: rename, stop, use again, legal basis (T-0170);
//! - [`run_table`] — the salary table of a run as an Excel workbook: the people and columns on the screen (T-0201);
//! - [`entry_import`] — the entries of an open run from one Excel file: template, check, save, refused
//!   rows (T-0170);
//! - [`entry_names`] — what an entry is called: a listed type or a free name the company remembers,
//!   and the names and codes reserved for the calculation's own lines (T-0180);
//! - [`columns`] — one column per named item of a run, adding up to its totals (T-0180);
//! - [`payslips`] — payslips, run totals and the comparison with the previous month; the
//!   employee's own payslips of LOCKED runs (T-0126) and the PDF download (HR: any payslip);
//! - [`item_settings`] — what the company or one pay group sets for a pay item: switch, way of working out, formula (T-0280);
//! - [`attendance_items`] — what the company and the pay groups state about them;
//! - [`item_base`] — what a day or an hour taken off is priced from, chosen per item (T-0280);
//! - `item_switches` — which deductions of attendance are taken at all (T-0280);
//! - [`item_rules`] — the formulas a run is calculated with, and what they give for one person (T-0280);
//! - `inputs` — is a calculated run still what loans, contracts, leave and punches say (T-0217);
//! - `legal_limits` — hints where a deduction by hand is above a special limit of the law (T-0170);
//! - [`corrections`] — the correction of one locked payslip: paid, right, difference; paid by the next
//!   open run as a line that names its month (T-0203);
//! - [`sick_review`] — locked payslips that took too much for sick leave, a list for HR (T-0228);
//! - [`late_unpaid_leave`] — locked payslips that took another unpaid leave than is right today, on days no sheet settles (T-0294, 0178);
//! - [`month`] — before the run: who will not be paid, or not rightly, and the next step (T-0202);
//! - [`month_overview`] — every pay group of a month on one page: people, run, step, what blocks it (T-0278);
//! - [`employee_months`] — which group and run an employee is in, month by month (T-0280);
//! - [`run_activity`] — who did what with a run, and when, from the log and its approvals (T-0280);
//! - [`run_added_people`] — who came to an open run since its last calculation (T-0280);
//! - [`month_order`] — months close in order: skip a month, an open earlier month blocks a new run (T-0244 S5);
//! - [`skip_items`] — what a skipped month gives back to waiting, and how HR closes it (T-0244 S5, 0105);
//! - [`history`] — one employee's payroll months of a year, entries + payslip totals (T-0168);
//! - [`deduction_limit`] — half of the wage due, court decisions, consent to take money back (T-0229);
//! - [`sending`] — who stops a run from being sent, why and what to do (T-0229);
//! - [`run_operations`] — calculate, send and lock as queued operations with an idempotency key, run by a
//!   job as the member who asked (T-0244 S4);
//! - [`summary`] — the summary of a run: totals, items, payment methods, people, the previous locked run (T-0244);
//! - `overtime` — open runs whose overtime was priced with another company rule (T-0218);
//! - [`payments`] — who was paid from a locked run and who is still due: a record, no transfer (T-0150);
//! - [`payment_blocks`] — the payment page of a locked run: its salaries by way of payment, adding up to its net (T-0261);
//! - [`transfers`] — salaries paid together: prepared, paid, cancelled, and the log of them (T-0261);
//! - [`open_differences`] — attendance differences that no locked salary has paid or taken (T-0231);
//! - [`open_payments`] — who is still due over all months, in one list (T-0231);
//! - [`receipts`] — did the salary arrive: the employee's answer, the signed sheet, one reminder (T-0150);
//! - [`carry`] — an unpaid salary is paid together with the next one, beside its net pay (T-0150);
//! - [`exclusions`] — who a calculated run does not pay and why, stored by the calculation (T-0244);
//! - [`holds`] — a part of a salary held on a court order, given back as a correction on release (T-0244);
//! - [`payslip_pdf`] — the payslip as an Arabic / English PDF (Typst via `documents`);
//! - [`payslip_files`] — the payslip PDFs of a whole run as a queued operation, kept in `files` (T-0244 S4);
//! - [`wps`] — the bank transfer file (WPS SIF layout), export only: it is returned to the caller,
//!   never sent anywhere;
//! - [`demo`] — synthetic demo data (local demo only).
//!
//! Every API service opens the caller's tenant transaction, checks its permission FIRST (payroll is
//! company-wide: scope ALL), and audits every write in the same transaction. People, attendance and
//! leave data come only through those crates (`people::payroll`, `attendance::report`,
//! `leave::payroll`).

pub mod agreed;
pub mod attendance_difference;
pub mod attendance_items;
pub mod attendance_month;
pub mod calc;
pub mod calculation_settings;
pub mod carry;
mod changed_since;
pub mod columns;
pub mod company_names;
pub mod components;
mod correction_pdf;
pub mod corrections;
mod custody_damage;
pub mod decision;
pub mod deduction_limit;
pub mod demo;
mod earlier_pay;
pub mod employee_months;
pub mod entry_file_record;
pub mod entry_files;
pub mod entry_history;
pub mod entry_import;
pub mod entry_names;
mod entry_switches;
pub mod entry_ways;
pub mod exclusions;
pub mod for_settlement;
pub mod formula;
pub mod full_month;
pub mod gosi;
pub mod group_rights;
pub mod history;
pub mod holds;
pub mod hour_policies;
mod inputs;
pub mod insurance_people;
pub mod item_base;
pub mod item_example;
pub mod item_rules;
pub mod item_settings;
pub(crate) mod item_switches;
pub mod last_salary;
pub mod late_joiners;
pub mod late_unpaid_leave;
mod legal_limits;
pub mod loan_columns;
pub mod month;
mod month_health;
pub mod month_order;
pub mod month_overview;
pub mod mudad;
pub mod name_join;
mod one_calculation;
pub mod open_differences;
pub mod open_payments;
pub mod outside_payments;
mod overtime;
pub mod pay_group_members;
pub mod pay_group_people;
pub mod pay_group_settings;
pub mod pay_groups;
pub mod pay_items;
pub mod payment_block_file;
pub mod payment_blocks;
pub mod payments;
pub mod payslip_files;
pub mod payslip_pdf;
pub mod payslips;
pub mod penalty_runs;
mod print_table;
pub mod receipts;
pub mod reopen;
pub mod reporting;
pub mod run_activity;
pub mod run_added_people;
pub mod run_attendance;
pub mod run_delete;
pub mod run_note_files;
pub mod run_notes;
pub mod run_operations;
pub mod run_people;
pub mod run_table;
pub mod runs;
pub mod salary;
pub mod salary_kinds;
pub mod salary_preview;
#[cfg(test)]
mod saved_amounts;
pub mod sending;
pub mod settlement_differences;
mod sheet_places;
pub mod sick_review;
pub mod skip_items;
pub mod stand_in;
pub mod summary;
pub mod summary_pdf;
pub mod ticket_policy;
pub mod tickets;
pub mod time_locks;
pub mod transfers;
pub mod trial;
pub mod trip_amount;
pub mod trip_pay;
pub mod trip_policies;
pub mod trip_switch;
pub mod trips;
pub mod unconfirmed;
pub mod windows;
pub mod work_days;
pub mod wps;

use std::sync::Arc;

use access::{DefaultRole, Permission, PermissionDef};
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::BuiltinType;
use attendance::{AbsenceCalendar, Attendance};
use chrono::NaiveDate;
use db::{Database, DbError, TenantTx};
use kernel::{AppError, Clock, FieldError};
pub use loans::Leavers;
use secrets::Keyring;

/// View payroll runs, payslips, comparisons, pay components and GOSI rates.
pub const RUN_READ: Permission = Permission::new("payroll.run.read");
/// Create runs, calculate, send for approval (the entries need [`RUN_EDIT_AMOUNTS`] since T-0244 S3).
pub const RUN_MANAGE: Permission = Permission::new("payroll.run.manage");
/// Add, change and delete the one-off entries of an open run: the amounts in the run table, by hand, in bulk
/// or from an Excel file (T-0244 S3). Apart from `RUN_MANAGE`: who prepares the run is not always who may
/// change money.
pub const RUN_EDIT_AMOUNTS: Permission = Permission::new("payroll.run.edit_amounts");
/// Lock an approved run.
pub const RUN_LOCK: Permission = Permission::new("payroll.run.lock");
/// Reopen a locked run with a written reason (T-0244 S2). Held by no default role: the company gives it by hand.
pub const RUN_REOPEN: Permission = Permission::new("payroll.run.reopen");
/// Export the files of a run: the bank transfer (WPS) file and the run summary PDF (T-0244 S9).
pub const RUN_EXPORT: Permission = Permission::new("payroll.run.export");
/// Record what was paid by hand outside a locked run, and take it back (T-0280 S3m-3). Apart from approving the run.
pub const RUN_PAY_OUTSIDE: Permission = Permission::new("payroll.run.pay_outside");
/// Manage recurring pay components and GOSI rates.
pub const COMPONENT_MANAGE: Permission = Permission::new("payroll.component.manage");
/// View and download one's OWN payslips of locked runs (T-0126). Held at any scope; the data is
/// always the caller's own employee record, never anyone else's.
pub const PAYSLIP_READ_OWN: Permission = Permission::new("payroll.payslip.read_own");

/// View business trips of people in scope (T-0270).
pub const TRIP_READ: Permission = Permission::new("payroll.trip.read");
/// Request a business trip for oneself.
pub const TRIP_REQUEST: Permission = Permission::new("payroll.trip.request");
/// Request a business trip for another employee in scope.
pub const TRIP_REQUEST_ON_BEHALF: Permission = Permission::new("payroll.trip.request_on_behalf");
/// Cancel approved business trips of other employees in scope.
pub const TRIP_MANAGE: Permission = Permission::new("payroll.trip.manage");

/// View flight ticket requests of people in scope (T-0297).
pub const TICKET_READ: Permission = Permission::new("payroll.ticket.read");
/// Request flight tickets for oneself.
pub const TICKET_REQUEST: Permission = Permission::new("payroll.ticket.request");
/// Request flight tickets for another employee in scope.
pub const TICKET_REQUEST_ON_BEHALF: Permission =
    Permission::new("payroll.ticket.request_on_behalf");
/// Cancel approved flight tickets of other employees in scope.
pub const TICKET_MANAGE: Permission = Permission::new("payroll.ticket.manage");

const EVERYONE: &[DefaultRole] = &[
    DefaultRole::HrAdmin,
    DefaultRole::HrOfficer,
    DefaultRole::Manager,
    DefaultRole::Employee,
];

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migrations 0020, 0099, 0104, 0148, 0173 and 0175.
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: RUN_READ,
        description: "View payroll runs, payslips, comparisons, pay components and GOSI rates",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: RUN_MANAGE,
        description: "Create payroll runs, calculate them and send them for approval",
        roles: &[DefaultRole::HrAdmin],
    },
    // T-0244 S3: the roles of `RUN_MANAGE`; migration 0099 gives it to every role that held that one.
    PermissionDef {
        permission: RUN_EDIT_AMOUNTS,
        description: "Add, change and delete the additions, deductions and overtime of an open payroll run",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: RUN_LOCK,
        description: "Lock an approved payroll run",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: RUN_REOPEN,
        description: "Reopen a locked payroll run with a written reason while nothing of it was paid, corrected or settled",
        roles: &[],
    },
    PermissionDef {
        permission: RUN_EXPORT,
        description: "Export the files of a payroll run: the bank transfer (WPS) file and the run summary PDF",
        roles: &[DefaultRole::HrAdmin],
    },
    // T-0280 S3m-3: the roles of `RUN_MANAGE`, which records salaries as paid; migration 0148 gives it to every role that held that one.
    PermissionDef {
        permission: RUN_PAY_OUTSIDE,
        description: "Record what was paid by hand outside a locked payroll run, and take it back with a reason (never one's own, the account owner excepted)",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: COMPONENT_MANAGE,
        description: "Manage recurring pay components and GOSI rates",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: PAYSLIP_READ_OWN,
        description: "View and download one's own payslips of locked payroll runs",
        roles: EVERYONE,
    },
    // T-0270: the roles of the same rights on loans; migration 0173 gives them to every role that held those.
    PermissionDef {
        permission: TRIP_READ,
        description: "View business trips of people in scope",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: TRIP_REQUEST,
        description: "Request a business trip for oneself",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: TRIP_REQUEST_ON_BEHALF,
        description: "Request a business trip for another employee in scope",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: TRIP_MANAGE,
        description: "Change the amount of business trips and cancel approved ones of employees in scope",
        roles: &[DefaultRole::HrAdmin],
    },
    // T-0297: the roles of the same rights on trips; migration 0175 gives them to every role that held those.
    PermissionDef {
        permission: TICKET_READ,
        description: "View flight ticket requests of people in scope",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: TICKET_REQUEST,
        description: "Request flight tickets for oneself",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: TICKET_REQUEST_ON_BEHALF,
        description: "Request flight tickets for another employee in scope",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: TICKET_MANAGE,
        description: "Cancel approved flight tickets of employees in scope",
        roles: &[DefaultRole::HrAdmin],
    },
];

/// The approvals request type of payroll runs.
pub const APPROVAL_TYPE_CODE: &str = "payroll_run";
/// The module name in the approvals events.
pub const MODULE: &str = "payroll";

/// The built-in approvals type with the default chain: the company OWNER (3 days, then escalate).
/// The engine never lets the requester (who sent the run for approval) decide it (card D9).
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "الموافقة على مسير رواتب",
        name_en: "Payroll run approval",
        default_steps: vec![StepSpec {
            actor: StepActor::Role,
            membership_id: None,
            role_code: Some(DefaultRole::Owner.code().to_owned()),
            manager_level: None,
            sla_days: 3,
            on_timeout: OnTimeout::Escalate,
            if_no_actor: None,
            reassign_to_membership_id: None,
        }],
    }
}

/// The module: attendance (database, approvals engine with the people directory, clock, leave
/// calendar) and the tenant keyring (bank file only).
#[derive(Clone)]
pub struct Payroll {
    pub attendance: Attendance,
    pub keyring: Option<Arc<Keyring>>,
    /// Who is known to leave. Without it no run pays a loan out.
    pub leavers: Option<Arc<dyn Leavers>>,
}

impl Payroll {
    pub fn new(
        database: Database,
        clock: Arc<dyn Clock>,
        calendar: Arc<dyn AbsenceCalendar>,
        keyring: Option<Arc<Keyring>>,
    ) -> Self {
        // The sheets payroll reads are those of its own pay groups and days: without the locks every sheet is a whole month (T-0288).
        let attendance = Attendance::new(database, clock, calendar);
        Payroll {
            attendance: attendance.with_payroll_locks(Arc::new(time_locks::LockedMonths)),
            keyring,
            leavers: None,
        }
    }

    /// With the port of the end of service: needed wherever a run is calculated.
    pub fn with_leavers(mut self, leavers: Arc<dyn Leavers>) -> Self {
        self.leavers = Some(leavers);
        self
    }

    pub fn database(&self) -> &Database {
        &self.attendance.database
    }

    /// Today in Saudi Arabia.
    pub fn today(&self) -> NaiveDate {
        self.attendance.today()
    }
}

/// Seeds the company's payroll setup the first time it is used: the GOSI rate versions and the
/// approvals type `payroll_run` with its default chain. Runs in the caller's transaction;
/// concurrent first uses are safe (unique keys + ON CONFLICT).
pub async fn ensure_setup(tx: &mut TenantTx) -> Result<(), AppError> {
    gosi::seed_defaults(tx).await?;
    approvals::config::ensure_builtin_type(tx, &approval_type()).await?;
    approvals::config::ensure_builtin_type(tx, &trips::approval_type()).await?;
    approvals::config::ensure_builtin_type(tx, &tickets::approval_type()).await
}

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "payroll statement failed"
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

/// `^[A-Z][A-Z0-9_]{0,30}$` (component and entry codes).
pub(crate) fn is_code(value: &str) -> bool {
    let mut chars = value.chars();
    value.len() <= 31
        && chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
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
                .all(|def| def.permission.module() == "payroll")
        );
    }

    #[test]
    fn the_default_chain_is_valid() {
        assert!(approvals::chain::validate_steps(&approval_type().default_steps).is_ok());
    }

    #[test]
    fn codes() {
        assert!(is_code("TRANSPORT"));
        assert!(is_code("BONUS_2026"));
        assert!(!is_code("transport"));
        assert!(!is_code("1BONUS"));
        assert!(!is_code(""));
        assert!(!is_code(&"A".repeat(32)));
    }
}
