//! Layer 4 module `tasks` (المهام; UX spec 11, card T-0148 parts A1 + A2, migration 0035).
//!
//! - [`model`] — the API shapes;
//! - [`tasks`] — list, summary, detail, create (incl. a repeating series), edit;
//! - [`actions`] — take, start, wait, done, reopen, cancel, close without proof, remind, reassign, bulk;
//! - [`checklist`], [`comments`] — the checklist (last tick closes a CHECKLIST task) and comments;
//! - [`series`] — repeating tasks (stop, next occurrence);
//! - [`templates`], [`rules`] — templates and automatic rules (seeded per company on first use);
//! - [`exit_plans`] — the company's exit plans: who each applies to, draft / published, the default, and
//!   which one plan a leaver gets (T-0258);
//! - [`company_tasks`] — the company's own list of named tasks, one assignee each; [`chain_tasks`] — which
//!   of them an approval path opens; [`upcoming`] — what a waiting request will open; [`doers`] — who
//!   does a task, and who stands in when he has left (T-0209, T-0236);
//! - [`engine`] — the outbox subscriber: creates rule tasks idempotently, closes RECORD tasks on proof,
//!   cancels open tasks of a cancelled source, and opens the next line of a plan when a task closes;
//! - `results`, [`runs`] — what a task gives back, and the log of what each rule did (T-0199);
//! - [`daily`] — the hourly per-company job: series occurrences, due-soon / due-today / overdue /
//!   escalation notifications, in the company's timezone;
//! - [`report`] — the tasks report; [`records`] — the port that reads a linked record for the caller.
//!
//! Rules that hold everywhere:
//! - Rule P: a RECORD task never closes by hand (409 NEEDS_PROOF); only its record's state, or the
//!   audited override `tasks.task.close_unproven` with a reason;
//! - Rule S: subject, requester, creator and assignee are separate columns and fields;
//! - details, comments, reasons and results never enter logs, audit values, notifications or job payloads;
//! - no task action changes a payroll run, a loan or an end-of-service case (this crate depends on
//!   none of them; their records are read through [`records::RecordReader`] with the caller's rights);
//! - a task about a record that the person it is about must not know of (`approvals::requests::untold_about`) is not there for him,
//!   whatever else he may do with tasks: no list, number, notice or id shows it (T-0327).

pub mod actions;
pub mod chain_tasks;
pub mod checklist;
pub mod comments;
pub mod company_tasks;
pub mod daily;
pub mod doers;
pub mod engine;
pub mod exit_plans;
pub mod model;
mod reach;
pub mod records;
pub mod report;
mod results;
pub mod rules;
pub mod runs;
pub mod series;
mod store;
pub mod tasks;
pub mod templates;
mod time;
pub mod upcoming;

use std::sync::Arc;

use access::{DefaultRole, Permission, PermissionDef};
use db::{Database, DbError};
use kernel::{AppError, Clock, FieldError};

pub use records::{NoRecords, RecordReader};
pub use time::{CompanyZone, company_zone, local_today};

/// View the tasks of people in scope.
pub const TASK_READ: Permission = Permission::new("tasks.task.read");
/// Create tasks (employees: for themselves and their direct manager, D6).
pub const TASK_CREATE: Permission = Permission::new("tasks.task.create");
/// Assign tasks to anyone in scope and to role pools.
pub const TASK_CREATE_ANY: Permission = Permission::new("tasks.task.create_any");
/// Reassign, change the due date, cancel and reopen the tasks of people in scope.
pub const TASK_MANAGE: Permission = Permission::new("tasks.task.manage");
/// Close a record-linked task without proof (reason required, audited).
pub const TASK_CLOSE_UNPROVEN: Permission = Permission::new("tasks.task.close_unproven");
/// Create, edit and archive task templates.
pub const TEMPLATE_MANAGE: Permission = Permission::new("tasks.template.manage");
/// Create and edit automatic task rules and plans.
pub const RULE_MANAGE: Permission = Permission::new("tasks.rule.manage");

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migration 0035.
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: TASK_READ,
        description: "View the tasks of people in scope (the All tab, the tasks report)",
        roles: &[
            DefaultRole::HrAdmin,
            DefaultRole::HrOfficer,
            DefaultRole::Manager,
        ],
    },
    PermissionDef {
        permission: TASK_CREATE,
        description: "Create tasks (employees: for themselves and their direct manager)",
        roles: &[
            DefaultRole::HrAdmin,
            DefaultRole::HrOfficer,
            DefaultRole::Manager,
            DefaultRole::Employee,
        ],
    },
    PermissionDef {
        permission: TASK_CREATE_ANY,
        description: "Assign tasks to anyone in scope and to role pools",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: TASK_MANAGE,
        description: "Manage the tasks of people in scope (reassign, change due date, cancel, reopen)",
        roles: &[
            DefaultRole::HrAdmin,
            DefaultRole::HrOfficer,
            DefaultRole::Manager,
        ],
    },
    PermissionDef {
        permission: TASK_CLOSE_UNPROVEN,
        description: "Close a record-linked task without proof from its record (reason required)",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: TEMPLATE_MANAGE,
        description: "Create, edit and archive task templates",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: RULE_MANAGE,
        description: "Create and edit automatic task rules and plans",
        roles: &[DefaultRole::HrAdmin],
    },
];

/// The module: database, clock and the reader of linked records (wired by the composition root).
#[derive(Clone)]
pub struct Tasks {
    pub database: Database,
    pub clock: Arc<dyn Clock>,
    pub records: Arc<dyn RecordReader>,
}

impl Tasks {
    pub fn new(database: Database, clock: Arc<dyn Clock>, records: Arc<dyn RecordReader>) -> Self {
        Tasks {
            database,
            clock,
            records,
        }
    }
}

// --- errors -------------------------------------------------------------------------------------

/// 409 STATE_CHANGED: someone else acted first (or the `version` sent is stale).
pub const STATE_CHANGED: &str = "STATE_CHANGED";
/// 409 NEEDS_PROOF: a RECORD task closes only by its record (Rule P).
pub const NEEDS_PROOF: &str = "NEEDS_PROOF";
/// 409 NEEDS_CHECKLIST: a CHECKLIST task closes on its last tick; a task that asks for a result needs
/// every item ticked first.
pub const NEEDS_CHECKLIST: &str = "NEEDS_CHECKLIST";

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "tasks statement failed"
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

/// The module gate: every tasks endpoint first needs `tasks.task.create` (held by every default
/// role), so a member without a role, a suspended member or an outsider gets 403 everywhere.
pub(crate) async fn gate(
    tx: &mut db::TenantTx,
    caller: &access::Caller<'_>,
) -> Result<(), AppError> {
    caller.grants(tx, TASK_CREATE).await.map(|_| ())
}

/// 403: the caller may read the task but not do this.
pub(crate) fn forbidden() -> AppError {
    access::AccessDenied.into()
}

pub(crate) fn state_changed() -> AppError {
    conflict(
        "The task changed in the meantime; reload it.",
        "task",
        STATE_CHANGED,
    )
}

/// A required free text, trimmed: `REQUIRED` when empty, `TOO_SHORT` / `TOO_LONG` outside
/// `min..=max` characters.
pub(crate) fn required_text(
    value: &str,
    field: &str,
    min: usize,
    max: usize,
    problems: &mut Vec<FieldError>,
) -> String {
    let value = value.trim();
    let count = value.chars().count();
    if count == 0 {
        problems.push(field_error(field, "REQUIRED"));
    } else if count < min {
        problems.push(field_error(field, "TOO_SHORT"));
    } else if count > max {
        problems.push(field_error(field, "TOO_LONG"));
    }
    value.to_owned()
}

/// An optional free text, trimmed; `None` when empty. `TOO_LONG` above `max` characters.
pub(crate) fn optional_text(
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

/// A required reason of `min..=max` characters (`reason` field).
pub(crate) fn reason_of(value: Option<&str>, min: usize, max: usize) -> Result<String, AppError> {
    let mut problems = Vec::new();
    let reason = required_text(value.unwrap_or_default(), "reason", min, max, &mut problems);
    if problems.is_empty() {
        Ok(reason)
    } else {
        Err(AppError::validation(problems))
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
                .all(|def| def.permission.module() == "tasks")
        );
    }

    #[test]
    fn texts_are_trimmed_and_bounded() {
        let mut problems = Vec::new();
        assert_eq!(required_text("  ab ", "title", 3, 10, &mut problems), "ab");
        assert_eq!(problems, vec![field_error("title", "TOO_SHORT")]);
        problems.clear();
        required_text("   ", "title", 3, 10, &mut problems);
        assert_eq!(problems, vec![field_error("title", "REQUIRED")]);
        problems.clear();
        assert_eq!(optional_text(Some("  "), "details", 5, &mut problems), None);
        optional_text(Some("abcdef"), "details", 5, &mut problems);
        assert_eq!(problems, vec![field_error("details", "TOO_LONG")]);
        assert!(reason_of(Some("short"), 10, 500).is_err());
        assert_eq!(reason_of(Some(" ok "), 1, 300).unwrap(), "ok");
    }
}
