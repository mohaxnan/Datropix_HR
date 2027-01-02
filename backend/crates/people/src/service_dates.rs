//! Port for what follows from a changed hire date or end of service, in the SAME transaction
//! (T-0149): a confirmed attendance sheet keeps days that are now outside his service, or misses
//! days that are now inside it. The higher layer implements it (`attendance::sheet::SheetDates`) and
//! the binaries pass it to [`crate::employees::update`] and [`crate::employees::deactivate`].
//!
//! The same port hears of a changed time zone of somebody's days (T-0249 S2, q709-3): attendance
//! reads a person's days in the zone of his work location, so a location whose zone changes
//! ([`crate::work_locations::update`]) and a person who moves to a location in another zone
//! ([`crate::employment_changes`]) change how his days are read: every day for the location
//! ([`every_day`]), the days from its effective date for a move ([`days_from`], q722-2).

use std::future::Future;
use std::pin::Pin;

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

pub type DatesFuture<'a> = Pin<Box<dyn Future<Output = Result<(), AppError>> + Send + 'a>>;

/// The days on which somebody is employed now and was not before, or the other way round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceDaysChanged {
    pub employee_id: Uuid,
    pub from: NaiveDate,
    /// `None` = every later day.
    pub to: Option<NaiveDate>,
}

pub trait ServiceDates: Send + Sync {
    /// Called BEFORE the employee row is locked, so that whoever confirms numbers is waited for here
    /// and never meets that row lock.
    fn before_change<'a>(&'a self, tx: &'a mut TenantTx) -> DatesFuture<'a>;

    /// Called after the row was written.
    fn changed<'a>(&'a self, tx: &'a mut TenantTx, days: ServiceDaysChanged) -> DatesFuture<'a>;

    /// Called after a nationality or a birth date was written that his social insurance depends on (T-0291, q1064-10). Nothing
    /// follows unless payroll stands beside it (`payroll::time_locks::RecordFollows`).
    fn insurance_changed<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _employee_id: Uuid,
    ) -> DatesFuture<'a> {
        Box::pin(async { Ok(()) })
    }
}

/// Nothing follows (tests, and a deployment without attendance).
#[derive(Debug, Clone, Copy, Default)]
pub struct NothingFollows;

impl ServiceDates for NothingFollows {
    fn before_change<'a>(&'a self, _tx: &'a mut TenantTx) -> DatesFuture<'a> {
        Box::pin(async { Ok(()) })
    }

    fn changed<'a>(&'a self, _tx: &'a mut TenantTx, _days: ServiceDaysChanged) -> DatesFuture<'a> {
        Box::pin(async { Ok(()) })
    }
}

/// Every day of the employee: his days are read in another time zone now.
pub(crate) fn every_day(employee_id: Uuid) -> ServiceDaysChanged {
    ServiceDaysChanged {
        employee_id,
        from: NaiveDate::MIN,
        to: None,
    }
}

/// The days of the employee from `from` on: he moved to a location in another zone on that day
/// (q722-2), so his earlier days are not judged again in the new zone.
pub(crate) fn days_from(employee_id: Uuid, from: NaiveDate) -> ServiceDaysChanged {
    ServiceDaysChanged {
        employee_id,
        from,
        to: None,
    }
}

/// The days between two hire dates.
pub(crate) fn hire_days(
    employee_id: Uuid,
    before: NaiveDate,
    after: NaiveDate,
) -> Option<ServiceDaysChanged> {
    (before != after).then(|| ServiceDaysChanged {
        employee_id,
        from: before.min(after),
        to: before.max(after).pred_opt(),
    })
}
