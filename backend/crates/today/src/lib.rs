//! Layer 4 `today` (architecture/module-boundaries.md): the Today board — what HR and managers
//! must act on today — built only on the public read functions of the modules below it (card T-0119,
//! build-order step 7 "first value"):
//! - [`board`] — live sections: expiring documents (30/60/90 days, by type), contract and probation
//!   ends, approvals waiting for me (+ overdue), who is on leave today / this week, new hires and
//!   birthdays this week (birthdays opt-in: setting `today.show_birthdays`), headcount;
//! - [`alerts`] — the alert rows the daily job wrote, with per-user read / dismissed state;
//! - [`generate`] — the daily job `today.alerts.generate` (schedule `today.alerts.daily`, 05:00
//!   Saudi time) that writes and cleans the alert rows (migration 0018).
//! - [`person`] — the first page of one person's file (T-0210), with the rights of each module it
//!   shows.
//!
//! Every service of the board opens the caller's tenant transaction, checks `today.board.read`
//! FIRST, and only shows employees covered by the caller's grants of it (company-wide, legal entity, org unit,
//! team, self — `people::insights::scope_of`). People data comes only through `people::insights`,
//! leave through `leave::absences`, approvals through `approvals::requests`.

pub mod alerts;
pub mod board;
pub mod generate;
pub mod notify;
pub mod person;

use std::sync::Arc;

use access::{Caller, DefaultRole, Permission, PermissionDef};
use chrono::{DateTime, Datelike, Days, NaiveDate, Utc};
use db::{Database, DbError, TenantTx};
use kernel::{AppError, Clock, FieldError};
use people::insights::EmployeeScope;

/// View the Today board and its alerts for the people in scope.
pub const BOARD_READ: Permission = Permission::new("today.board.read");

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// description equals the catalog row of migration 0018.
pub const PERMISSIONS: &[PermissionDef] = &[PermissionDef {
    permission: BOARD_READ,
    description: "View the Today board and its alerts for the people in scope",
    roles: &[
        DefaultRole::HrAdmin,
        DefaultRole::HrOfficer,
        DefaultRole::Manager,
    ],
}];

/// The module: database and clock. Cheap to clone.
#[derive(Clone)]
pub struct Today {
    pub database: Database,
    pub clock: Arc<dyn Clock>,
}

impl Today {
    pub fn new(database: Database, clock: Arc<dyn Clock>) -> Self {
        Today { database, clock }
    }

    pub fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    /// Today in Saudi Arabia.
    pub fn today(&self) -> NaiveDate {
        approvals::saudi_date(self.now())
    }

    /// Registers the company's daily alert schedule if it does not exist yet (T-0130: also from the
    /// alert settings endpoints, so a company that set its lead days gets its scan).
    pub async fn register_schedule(&self, tenant: &kernel::TenantContext) -> Result<(), AppError> {
        let mut tx = self.database.begin_tenant(tenant).await?;
        generate::ensure_schedule(&mut tx, self.now()).await?;
        tx.commit().await?;
        Ok(())
    }

    /// The caller's tenant transaction after the permission check, with the employees the caller
    /// may see. Registers the company's daily alert schedule on first use.
    pub(crate) async fn open(
        &self,
        caller: &Caller<'_>,
    ) -> Result<(TenantTx, EmployeeScope), AppError> {
        let mut tx = self.database.begin_tenant(&caller.principal.tenant).await?;
        let grants = caller.grants(&mut tx, BOARD_READ).await?;
        let scope = people::insights::scope_of(&mut tx, &caller.principal, &grants).await?;
        generate::ensure_schedule(&mut tx, self.now()).await?;
        Ok((tx, scope))
    }
}

/// The week that contains `day`, starting on `week_start` (ISO 1 = Monday … 7 = Sunday; the
/// company setting `work.week_start`, Sunday by default): (first day, last day).
pub fn week_of(day: NaiveDate, week_start: u8) -> (NaiveDate, NaiveDate) {
    let today = i64::from(day.weekday().number_from_monday());
    let start = i64::from(week_start.clamp(1, 7));
    let back = u64::try_from((today - start).rem_euclid(7)).unwrap_or(0);
    let first = day.checked_sub_days(Days::new(back)).unwrap_or(day);
    (first, first.checked_add_days(Days::new(6)).unwrap_or(first))
}

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "today statement failed"
        );
        AppError::from(error)
    }
}

pub(crate) fn invalid(field: &str, code: &str) -> AppError {
    AppError::validation(vec![FieldError {
        field: field.to_owned(),
        code: code.to_owned(),
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn permissions_are_well_formed() {
        let registry = access::Registry::new(&[PERMISSIONS]);
        assert_eq!(registry.problems(), Vec::<String>::new());
        assert!(
            PERMISSIONS
                .iter()
                .all(|def| def.permission.module() == "today")
        );
    }

    #[test]
    fn weeks_follow_the_company_week_start() {
        // 2026-12-11 is a Friday. Saudi week (Sunday start): 6 Dec – 12 Dec.
        assert_eq!(
            week_of(date(2026, 12, 11), 7),
            (date(2026, 12, 6), date(2026, 12, 12))
        );
        // The start day itself, and a Monday week.
        assert_eq!(
            week_of(date(2026, 12, 6), 7),
            (date(2026, 12, 6), date(2026, 12, 12))
        );
        assert_eq!(
            week_of(date(2026, 12, 11), 1),
            (date(2026, 12, 7), date(2026, 12, 13))
        );
        // Saturday with a Sunday start: the last day of the week.
        assert_eq!(
            week_of(date(2026, 12, 12), 7),
            (date(2026, 12, 6), date(2026, 12, 12))
        );
    }
}
