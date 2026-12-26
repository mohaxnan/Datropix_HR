//! The end of probation (card T-0211 S1), counted as the law says: calendar days from the contract
//! start, where only the days of R-PR-09 move the end later (Reg. Art. 19(2); Annex 5 cl. 6.1):
//! the Eid al-Fitr and Eid al-Adha holidays, National Day, Founding Day and sick leave. Everything
//! else counts (weekly rest, annual leave, other leave, absence, an extra holiday of one year). A sick
//! day on a holiday moves the end once. Day N of a probation of N days is `start + N - 1` when no
//! day moves it (TC-PR-03: 2026-03-01 to 2026-05-14 is 75 days).
//!
//! Which days are holidays and which are sick days is known to the leave module, which depends on
//! this crate: [`ProbationCalendar`] is the port it implements (`leave::probation`); the binaries
//! pass it in.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::Future;
use std::pin::Pin;

use chrono::{Days, NaiveDate};
use db::TenantTx;
use kernel::AppError;
use serde::Serialize;
use uuid::Uuid;

/// Longest probation in total, all periods together (Art. 53 as amended by M/44).
pub const MAX_TOTAL_DAYS: i32 = 180;
/// Most periods a contract may name (product limit; the law only says "consecutive").
pub const MAX_PERIODS: usize = 3;

/// Why a day does not count in probation (R-PR-09, a closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProbationPause {
    EidAlFitr,
    EidAlAdha,
    NationalDay,
    FoundingDay,
    SickLeave,
}

impl ProbationPause {
    /// The pause of a public holiday code of the leave module; `None` = the day counts (any other
    /// holiday, e.g. one announced for one year only: R-PR-09).
    pub fn of_holiday_code(code: &str) -> Option<Self> {
        match code {
            "EID_AL_FITR" => Some(ProbationPause::EidAlFitr),
            "EID_AL_ADHA" => Some(ProbationPause::EidAlAdha),
            "NATIONAL_DAY" => Some(ProbationPause::NationalDay),
            "FOUNDING_DAY" => Some(ProbationPause::FoundingDay),
            _ => None,
        }
    }
}

/// One day that moved the end of probation, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MovedDay {
    pub date: kernel::CivilDate,
    pub reason: ProbationPause,
}

/// The days that do not count, of a group of employees, for a span of dates.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PauseDays {
    /// Holidays of the company that pause probation (only the four of R-PR-09).
    pub holidays: BTreeMap<NaiveDate, ProbationPause>,
    /// APPROVED sick leave of each employee, as inclusive (start, end) spans.
    pub sick: HashMap<Uuid, Vec<(NaiveDate, NaiveDate)>>,
}

impl PauseDays {
    /// Why `date` does not count for `employee`; a holiday wins over sick leave (one move, not two).
    pub fn pause(&self, employee: Uuid, date: NaiveDate) -> Option<ProbationPause> {
        if let Some(holiday) = self.holidays.get(&date) {
            return Some(*holiday);
        }
        self.sick
            .get(&employee)
            .is_some_and(|spans| {
                spans
                    .iter()
                    .any(|(start, end)| *start <= date && date <= *end)
            })
            .then_some(ProbationPause::SickLeave)
    }
}

pub type PauseFuture<'a> = Pin<Box<dyn Future<Output = Result<PauseDays, AppError>> + Send + 'a>>;

/// The port: the days that pause probation, read in the caller's tenant transaction.
pub trait ProbationCalendar: Send + Sync {
    fn pause_days<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> PauseFuture<'a>;
}

/// No day pauses probation (tests, and a deployment without leave).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoPauses;

impl ProbationCalendar for NoPauses {
    fn pause_days<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _employees: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> PauseFuture<'a> {
        Box::pin(async { Ok(PauseDays::default()) })
    }
}

/// The computed end of a probation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbationEnd {
    /// `start + days - 1`: the end if no day had moved it.
    pub plain_end: NaiveDate,
    /// The last day of probation.
    pub end: NaiveDate,
    /// The days that moved it, in date order.
    pub moved: Vec<MovedDay>,
}

/// The last day of a probation of `days` calendar days from `start` (day 1 = `start`), moved later
/// by every day `pause` names. `None` for `days < 1` or past the calendar.
pub fn end_of(
    start: NaiveDate,
    days: i32,
    pause: impl Fn(NaiveDate) -> Option<ProbationPause>,
) -> Option<ProbationEnd> {
    let days = u64::try_from(days).ok().filter(|days| *days >= 1)?;
    let plain_end = start.checked_add_days(Days::new(days - 1))?;
    let mut counted = 0_u64;
    let mut moved = Vec::new();
    let mut day = start;
    // Every day either counts or moves the end; a stretch of pauses longer than a few years means
    // broken data, not a probation.
    let limit = days + 3 * 366;
    for _ in 0..limit {
        match pause(day) {
            Some(reason) => moved.push(MovedDay {
                date: kernel::CivilDate::from_naive(day),
                reason,
            }),
            None => {
                counted += 1;
                if counted == days {
                    return Some(ProbationEnd {
                        plain_end,
                        end: day,
                        moved,
                    });
                }
            }
        }
        day = day.succ_opt()?;
    }
    None
}

/// The periods of a contract's probation: the named ones, or the one `probation_end_date` closes.
pub fn periods_of(start: NaiveDate, probation_end: NaiveDate, named: Option<&[i32]>) -> Vec<i32> {
    match named {
        Some(periods) if !periods.is_empty() => periods.to_vec(),
        _ => {
            let days = (probation_end - start).num_days() + 1;
            vec![i32::try_from(days).unwrap_or(i32::MAX)]
        }
    }
}

/// Days of probation up to and including period `stage` (0 = the first).
pub fn days_through(periods: &[i32], stage: usize) -> Option<i32> {
    periods
        .get(..=stage)
        .map(|periods| periods.iter().sum::<i32>())
}

/// The problems of named probation periods (R-PR-02, R-PR-08): codes for the `probation_periods`
/// field. `first_days` = the days of the period `probation_end_date` closes.
pub fn period_problems(periods: &[i32], first_days: i64) -> Vec<&'static str> {
    let mut problems = BTreeSet::new();
    if periods.is_empty() || periods.len() > MAX_PERIODS {
        problems.insert("COUNT");
    }
    if periods.iter().any(|days| *days < 1) {
        problems.insert("NOT_POSITIVE");
    }
    if periods.iter().map(|days| i64::from(*days)).sum::<i64>() > i64::from(MAX_TOTAL_DAYS) {
        problems.insert("TOO_LONG");
    }
    if periods
        .first()
        .is_some_and(|first| i64::from(*first) != first_days)
    {
        problems.insert("FIRST_PERIOD_MISMATCH");
    }
    problems.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn span(from: NaiveDate, to: NaiveDate) -> Vec<NaiveDate> {
        from.iter_days().take_while(|d| *d <= to).collect()
    }

    /// TC-PR-04: 90 days from 2026-03-01; 4 Eid days, 3 annual leave days and 2 sick days, one of
    /// them on an Eid day, fall inside. The end moves 5 days (4 Eid + 1 sick day not on Eid); the
    /// annual leave counts.
    #[test]
    fn tc_pr_04_eid_and_sick_days_move_the_end_annual_leave_counts() {
        let employee = Uuid::nil();
        let mut pauses = PauseDays::default();
        for d in span(day(2026, 3, 19), day(2026, 3, 22)) {
            pauses.holidays.insert(d, ProbationPause::EidAlFitr);
        }
        // Sick on 2026-03-22 (an Eid day) and 2026-04-10.
        pauses.sick.insert(
            employee,
            vec![
                (day(2026, 3, 22), day(2026, 3, 22)),
                (day(2026, 4, 10), day(2026, 4, 10)),
            ],
        );
        // Annual leave 2026-04-01..03 is not a pause: nothing to add.
        let end = end_of(day(2026, 3, 1), 90, |d| pauses.pause(employee, d)).unwrap();
        assert_eq!(end.plain_end, day(2026, 5, 29));
        assert_eq!(end.moved.len(), 5);
        assert_eq!(end.end, day(2026, 6, 3));
        assert_eq!(
            end.moved
                .iter()
                .filter(|m| m.reason == ProbationPause::SickLeave)
                .count(),
            1
        );
        assert!(
            end.moved
                .iter()
                .any(|m| m.date.as_naive() == day(2026, 3, 22)
                    && m.reason == ProbationPause::EidAlFitr),
            "a sick day on Eid moves the end once, as Eid"
        );
    }

    /// TC-PR-01 (as R-PR-03 / R-PR-09 read it): 4 Eid days and 6 sick days inside: 10 days later.
    #[test]
    fn tc_pr_01_ten_days_later() {
        let employee = Uuid::nil();
        let mut pauses = PauseDays::default();
        for d in span(day(2026, 3, 19), day(2026, 3, 22)) {
            pauses.holidays.insert(d, ProbationPause::EidAlFitr);
        }
        pauses
            .sick
            .insert(employee, vec![(day(2026, 4, 5), day(2026, 4, 10))]);
        let end = end_of(day(2026, 3, 1), 90, |d| pauses.pause(employee, d)).unwrap();
        assert_eq!(end.end, day(2026, 5, 29) + Days::new(10));
    }

    #[test]
    fn calendar_days_count_and_the_last_day_is_start_plus_days_minus_one() {
        // TC-PR-03: 2026-03-01 .. 2026-05-14 is 75 days.
        let end = end_of(day(2026, 3, 1), 75, |_| None).unwrap();
        assert_eq!(end.end, day(2026, 5, 14));
        assert!(end.moved.is_empty());
        assert!(end_of(day(2026, 3, 1), 0, |_| None).is_none());
        // Another holiday (one announced for one year only) is not a pause.
        assert_eq!(ProbationPause::of_holiday_code("EXTRA_DAY_2026"), None);
        assert_eq!(
            ProbationPause::of_holiday_code("NATIONAL_DAY"),
            Some(ProbationPause::NationalDay)
        );
    }

    /// TC-PR-06: 90 + 60 named at signing: the second period ends at start + 150 days - 1 (+ moves).
    #[test]
    fn tc_pr_06_periods_add_up_within_180() {
        let periods = periods_of(day(2026, 3, 1), day(2026, 5, 29), Some(&[90, 60]));
        assert_eq!(days_through(&periods, 0), Some(90));
        assert_eq!(days_through(&periods, 1), Some(150));
        assert_eq!(days_through(&periods, 2), None);
        let end = end_of(day(2026, 3, 1), 150, |_| None).unwrap();
        assert_eq!(end.end, day(2026, 7, 28));
        assert!(period_problems(&[90, 60], 90).is_empty());
        assert_eq!(period_problems(&[90, 100], 90), ["TOO_LONG"]);
        assert_eq!(period_problems(&[60, 60], 90), ["FIRST_PERIOD_MISMATCH"]);
        assert_eq!(period_problems(&[], 90), ["COUNT"]);
        assert_eq!(period_problems(&[30, 30, 30, 30], 30), ["COUNT"]);
    }

    /// TC-PR-05: one period only (none further named): there is no next period to extend into.
    #[test]
    fn tc_pr_05_one_period_has_no_next() {
        let periods = periods_of(day(2026, 3, 1), day(2026, 5, 29), None);
        assert_eq!(periods, [90]);
        assert_eq!(days_through(&periods, 1), None);
    }
}
