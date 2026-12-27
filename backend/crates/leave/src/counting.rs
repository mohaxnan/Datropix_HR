//! How many days a leave counts, and which (T-0254 S2).
//!
//! A type counted in working days counts the employee's own work days: each date is looked up in his published
//! schedule as the attendance module resolves it ([`attendance::book::ShiftBook::resolve`]: temporary › standing ›
//! org unit › company default pattern; drafts never count). A date no schedule covers follows the company weekend
//! (`work.weekend_days`). A public holiday never counts: the CONFIRMED holidays of the whole company and those of his
//! own work location, area or org unit (T-0254 S4). Without an employee (a preview by a caller linked to none) every
//! date follows the company weekend and only the company's holidays apply.
//!
//! The counted dates are stored on the request at submit (`leave_requests.counted_dates`, migration 0091), beside
//! its `days`: a later roster or pattern change never changes a sent request. A change of an approved leave goes
//! through T-0153.

use std::collections::BTreeSet;

use attendance::book::{ScheduleSource, ShiftBook};
use attendance::compute::DayPlan;
use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use people::directory::EmployeeFacts;
use uuid::Uuid;

use crate::half_day::{self, DayPart, HalfWindow, NoHalf};
use crate::holidays::{HolidayRanges, Place};
use crate::law::{self, DayCount};

/// The counted days of a span.
pub(crate) struct CountedDays {
    pub calendar: i64,
    pub working: i64,
    /// The days this type counts (calendar or working days).
    pub days: i64,
    /// The dates behind `days`, in order.
    pub dates: Vec<NaiveDate>,
}

/// The published schedule of one employee, loaded once.
struct WorkSchedule {
    book: ShiftBook,
    employee: Uuid,
    /// His org-unit chain, nearest first.
    units: Vec<Uuid>,
}

impl WorkSchedule {
    async fn of(tx: &mut TenantTx, employee: &EmployeeFacts) -> Result<Self, AppError> {
        let book = attendance::book::load_book(tx).await?;
        let units = attendance::book::unit_chains(tx, std::slice::from_ref(employee))
            .await?
            .remove(&employee.id)
            .unwrap_or_default();
        Ok(WorkSchedule {
            book,
            employee: employee.id,
            units,
        })
    }

    /// Is `date` a work day of his schedule? `None` = no schedule covers it.
    fn works_on(&self, date: NaiveDate) -> Option<bool> {
        let resolved = self.book.resolve(self.employee, &self.units, date, false);
        if resolved.source == ScheduleSource::None {
            return None;
        }
        if resolved.rest_day {
            return Some(false);
        }
        resolved.pattern.map(|pattern| pattern.rule.works_on(date))
    }

    /// His day plan of `date` as attendance reads it (Ramadan times when they apply to him); `None` = no schedule
    /// covers the date.
    fn plan_on(&self, date: NaiveDate) -> Option<DayPlan> {
        let resolved = self.book.resolve(self.employee, &self.units, date, false);
        if resolved.source == ScheduleSource::None {
            return None;
        }
        self.book
            .plan(&resolved, date, self.book.ramadan(self.employee, date))
    }
}

/// Counts the days of leaves of one employee (or of none): the company weekend, his schedule and his place, read once.
pub(crate) struct DayCounter {
    weekend: Vec<u8>,
    schedule: Option<WorkSchedule>,
    /// Where he works, for the holidays of chosen places (T-0254 S4).
    place: Option<Place>,
}

impl DayCounter {
    pub async fn new(
        tx: &mut TenantTx,
        employee: Option<&EmployeeFacts>,
    ) -> Result<Self, AppError> {
        let weekend = tenancy::current_settings(tx).await?.weekend_days;
        let (schedule, place) = match employee {
            Some(employee) => {
                let schedule = WorkSchedule::of(tx, employee).await?;
                let place = Place::of(tx, employee.id, schedule.units.clone()).await?;
                (Some(schedule), Some(place))
            }
            None => (None, None),
        };
        Ok(DayCounter {
            weekend,
            schedule,
            place,
        })
    }

    /// The clock window of `part` of his shift on `date` (T-0253, [`half_day::window_of`]); without an employee, or on
    /// a date no published schedule covers, there is no shift to cut.
    pub fn half_window(&self, date: NaiveDate, part: DayPart) -> Result<HalfWindow, NoHalf> {
        let plan = self
            .schedule
            .as_ref()
            .and_then(|schedule| schedule.plan_on(date));
        half_day::window_of(plan.as_ref(), part)
    }

    /// Counted days of `start..=end` (the holidays that apply to him, from the table).
    pub async fn count(
        &self,
        tx: &mut TenantTx,
        day_count: DayCount,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<CountedDays, AppError> {
        let holidays: BTreeSet<NaiveDate> =
            HolidayRanges::read(tx, start, end)
                .await?
                .dates(self.place.as_ref(), start, end);
        let working_dates = law::working_dates(start, end, &self.weekend, &holidays, |date| {
            self.schedule
                .as_ref()
                .and_then(|schedule| schedule.works_on(date))
        });
        let calendar = law::calendar_days(start, end);
        let working = i64::try_from(working_dates.len()).map_err(|_| AppError::internal())?;
        let (days, dates) = match day_count {
            DayCount::Calendar => (
                calendar,
                start.iter_days().take_while(|day| *day <= end).collect(),
            ),
            DayCount::Working => (working, working_dates),
        };
        Ok(CountedDays {
            calendar,
            working,
            days,
            dates,
        })
    }
}

/// Counted days of `start..=end` for `employee` (his schedule) or for nobody (the company weekend).
pub(crate) async fn counted_days(
    tx: &mut TenantTx,
    day_count: DayCount,
    start: NaiveDate,
    end: NaiveDate,
    employee: Option<&EmployeeFacts>,
) -> Result<CountedDays, AppError> {
    DayCounter::new(tx, employee)
        .await?
        .count(tx, day_count, start, end)
        .await
}
