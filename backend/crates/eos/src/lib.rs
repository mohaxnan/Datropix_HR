//! Layer 3 module `eos` — end of service (architecture/module-boundaries.md). Card T-0122,
//! migrations 0021, 0074 (exit cases), 0115 (resignation requests).
//!
//! - [`rules`] — the Art. 84 / 85 / 111 rules as data (seeded per tenant, effective-dated) and the
//!   pure arithmetic;
//! - [`settlements`] — calculate a DRAFT settlement (wage from the last contract via
//!   `people::payroll`, unused annual leave via `leave::payroll`, outstanding loans via
//!   `loans::settlement`), the un-returned custody via `custody::clearance` (T-0125: each item
//!   charged to the settlement at an HR-entered value, or waived with an audited override reason —
//!   otherwise the settlement cannot be sent), recalculate, send it for confirmation (approvals
//!   request type `eos_settlement`), cancel, read, the settlement document data;
//! - [`exit_rules`] / [`exit_cases`] — the exit case (T-0152): one leaver from notice to the end,
//!   the 13 legal reasons, notice, payment deadline, resignation dates; confirming it makes the
//!   settlement DRAFT;
//! - [`exit_lines`] / [`settlement_payments`] — T-0152 S2 (migration 0118): the notice pay, the
//!   notice owed and the Art. 77 compensation on the settlement, and the one recorded payment of a
//!   CONFIRMED settlement;
//! - [`settlement_settings`] — what the company states about settlements (T-0290, migration 0156);
//! - [`settlement_sheets`] — the attendance of the last days of a leaver, reviewed for his settlement (T-0290 S-SHEET,
//!   migration 0170);
//! - [`last_salary`] — the salary up to the last working day that no payroll run has paid (T-0290 S-F1, migration 0176);
//! - [`settlement_list`] — the list: search, filters, order, and its rows for the Excel file (T-0290);
//! - [`decision`] — the worker job that applies the approval decision: CONFIRMED (and the loans
//!   settled) or back to DRAFT;
//! - [`resignations`] / [`resignation_decision`] — the employee's own resignation request (T-0257,
//!   migration 0115): approvals type `resignation`, switched on by each company with its own chain;
//!   finally approved, the worker job opens one exit case tied to it;
//! - [`demo`] — synthetic demo data (local demo only).
//!
//! End of service stays MANUAL (CONSTRAINTS): the system only drafts; a person confirms through
//! the approvals engine. Every API service opens the caller's tenant transaction, checks its
//! permission FIRST (company-wide: scope ALL), and audits every write in the same transaction.

pub mod decision;
pub mod demo;
pub mod earlier_months;
pub mod exit_cases;
pub mod exit_close;
pub mod exit_lines;
pub mod exit_list;
pub mod exit_rules;
pub mod formula_rules;
pub mod last_salary;
pub mod leavers;
pub mod open_attendance;
pub mod open_leaves;
pub mod reporting;
pub mod resignation_decision;
pub mod resignations;
pub mod rule_versions;
pub mod rules;
pub mod settlement_amounts;
pub mod settlement_differences;
pub mod settlement_formulas;
pub mod settlement_list;
pub mod settlement_makers;
pub mod settlement_payments;
pub mod settlement_remarks;
pub mod settlement_requests;
pub mod settlement_settings;
pub mod settlement_sheet_job;
pub mod settlement_sheet_list;
pub mod settlement_sheets;
pub mod settlements;
pub mod wage;

use std::sync::Arc;

use access::{DefaultRole, Permission, PermissionDef};
use approvals::Approvals;
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::BuiltinType;
use chrono::NaiveDate;
use db::{Database, DbError, TenantTx};
use kernel::{AppError, Clock, FieldError};
use payroll::Payroll;
use people::directory::PeopleDirectory;

/// View settlements and rules.
pub const SETTLEMENT_READ: Permission = Permission::new("eos.settlement.read");
/// Calculate settlements, send them for confirmation, cancel drafts.
pub const SETTLEMENT_MANAGE: Permission = Permission::new("eos.settlement.manage");
/// Take the list of settlements out as a file (T-0290, migration 0157).
pub const SETTLEMENT_EXPORT: Permission = Permission::new("eos.settlement.export");
/// Manage the end-of-service rules.
pub const RULE_MANAGE: Permission = Permission::new("eos.rule.manage");
/// View exit cases (T-0152).
pub const EXIT_READ: Permission = Permission::new("eos.exit.read");
/// Start, change, confirm and cancel exit cases (T-0152).
pub const EXIT_MANAGE: Permission = Permission::new("eos.exit.manage");

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migration 0021.
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: SETTLEMENT_READ,
        description: "View end-of-service settlements and rules",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: SETTLEMENT_MANAGE,
        description: "Calculate end-of-service settlements and send them for confirmation",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: SETTLEMENT_EXPORT,
        description: "Take the list of end-of-service settlements out as an Excel file",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: RULE_MANAGE,
        description: "Manage the end-of-service rules",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: EXIT_READ,
        description: "View exit cases",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: EXIT_MANAGE,
        description: "Start, change, confirm and cancel exit cases",
        roles: &[DefaultRole::HrAdmin],
    },
];

/// The approvals request type of settlements.
pub const APPROVAL_TYPE_CODE: &str = "eos_settlement";
/// The module name in the approvals events.
pub const MODULE: &str = "eos";

/// (field, code) of a validation problem.
pub type FieldProblem = (String, &'static str);

/// The built-in approvals type with the default chain: the company OWNER (3 days, then escalate).
/// The engine never lets the requester (who sent the settlement) decide it.
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "اعتماد مخالصة نهاية الخدمة",
        name_en: "End-of-service settlement confirmation",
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

/// The module: database, the approvals engine (with the people directory and the clock), and payroll, which works out the last salary.
#[derive(Clone)]
pub struct Eos {
    pub database: Database,
    pub approvals: Approvals,
    pub payroll: Payroll,
}

impl Eos {
    pub fn new(database: Database, clock: Arc<dyn Clock>) -> Self {
        let payroll = Payroll::new(
            database.clone(),
            clock.clone(),
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        )
        .with_leavers(Arc::new(leavers::KnownLeavers));
        Eos {
            payroll,
            approvals: Approvals::new(database.clone(), Arc::new(PeopleDirectory), clock.clone())
                .with_decide_guard(resignations::decide_guard(clock))
                .with_decide_guard(Arc::new(settlement_makers::MakersGuard))
                .with_decide_guard(Arc::new(earlier_months::EarlierMonthsGuard))
                .with_stand_in_guard(Arc::new(settlement_makers::MakersGuard)),
            database,
        }
    }

    /// Today in Saudi Arabia.
    pub fn today(&self) -> NaiveDate {
        approvals::saudi_date(self.approvals.clock.now())
    }
}

/// Seeds the rules (one version from 2005-01-01) and the approvals type `eos_settlement` the
/// first time end of service is used. Runs in the caller's transaction; concurrent first uses are
/// safe (unique keys + ON CONFLICT).
pub async fn ensure_setup(tx: &mut TenantTx) -> Result<(), AppError> {
    let rules = serde_json::to_value(rules::default_rules()).map_err(|_| AppError::internal())?;
    sqlx::query(
        "INSERT INTO eos_rules (tenant_id, effective_from, rules) \
         SELECT $1, DATE '2005-01-01', $2 WHERE NOT EXISTS (SELECT 1 FROM eos_rules WHERE tenant_id = $1) \
         ON CONFLICT DO NOTHING",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(rules)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("seed eos rules"))?;
    approvals::config::ensure_builtin_type(tx, &approval_type()).await
}

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "eos statement failed"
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
                .all(|def| def.permission.module() == "eos")
        );
    }

    #[test]
    fn the_default_chain_is_valid() {
        assert!(approvals::chain::validate_steps(&approval_type().default_steps).is_ok());
    }
}
