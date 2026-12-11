//! The pure attendance arithmetic (no I/O, unit-tested). Card T-0120 decisions:
//! - Times of day are local Saudi time, UTC+03:00 all year (no daylight saving) — D2;
//! - a day's punches are those inside its WINDOW: 4 hours before the shift start to 8 hours after
//!   its end (at most 20 hours after the start, so two days never share a punch); a day without a
//!   shift uses the local calendar day;
//! - check-in = the first IN punch, check-out = the last OUT punch after it; a device that labels
//!   every punch the same way still gives first / last when the day has two or more punches;
//! - late = minutes after the shift start, counted IN FULL once beyond the grace (within the grace:
//!   0); early leave the same against the shift end — D4;
//! - status, first match wins: NOT_EMPLOYED, HOLIDAY, ON_LEAVE, NOT_SCHEDULED (no shift), WEEKEND
//!   (not a work day of the shift), ABSENT (no punch), PRESENT.

use chrono::{
    DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveTime, Offset, TimeZone, Utc,
};
use serde::{Deserialize, Serialize};

/// Saudi Arabia: UTC+03:00, no daylight saving.
pub const SAUDI_OFFSET_SECONDS: i32 = 3 * 3600;
/// Punches up to this long before the shift start belong to the day.
pub const WINDOW_BEFORE_HOURS: i64 = 4;
/// Punches up to this long after the shift end belong to the day …
pub const WINDOW_AFTER_HOURS: i64 = 8;
/// … but never later than this after the shift start.
pub const WINDOW_MAX_HOURS: i64 = 20;

pub fn saudi() -> FixedOffset {
    FixedOffset::east_opt(SAUDI_OFFSET_SECONDS).unwrap_or_else(|| Utc.fix())
}

/// The instant of a local Saudi date and time.
pub fn local_instant(date: NaiveDate, time: NaiveTime) -> DateTime<Utc> {
    let local = date.and_time(time);
    match saudi().from_local_datetime(&local).single() {
        Some(instant) => instant.with_timezone(&Utc),
        None => Utc.from_utc_datetime(&local),
    }
}

/// The Saudi civil date of an instant.
pub fn local_date(instant: DateTime<Utc>) -> NaiveDate {
    instant.with_timezone(&saudi()).date_naive()
}

/// ISO weekday 1 = Monday … 7 = Sunday.
pub fn iso_weekday(date: NaiveDate) -> u8 {
    u8::try_from(date.weekday().number_from_monday()).unwrap_or(1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PunchDirection {
    In,
    Out,
}

impl PunchDirection {
    pub const fn db_value(self) -> &'static str {
        match self {
            PunchDirection::In => "IN",
            PunchDirection::Out => "OUT",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "IN" => Some(PunchDirection::In),
            "OUT" => Some(PunchDirection::Out),
            _ => None,
        }
    }
}

/// A shift as the arithmetic needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShiftRule {
    pub start: NaiveTime,
    pub end: NaiveTime,
    pub grace_minutes: i64,
    /// ISO weekdays.
    pub work_days: Vec<u8>,
}

impl ShiftRule {
    /// The shift ends the next day.
    pub fn overnight(&self) -> bool {
        self.end <= self.start
    }

    pub fn works_on(&self, date: NaiveDate) -> bool {
        self.work_days.contains(&iso_weekday(date))
    }

    /// Scheduled start and end of the shift that starts on `date`.
    pub fn bounds(&self, date: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
        let start = local_instant(date, self.start);
        let end_date = if self.overnight() {
            date.succ_opt().unwrap_or(date)
        } else {
            date
        };
        (start, local_instant(end_date, self.end))
    }

    /// Scheduled minutes of one shift.
    pub fn scheduled_minutes(&self, date: NaiveDate) -> i64 {
        let (start, end) = self.bounds(date);
        (end - start).num_minutes()
    }
}

/// The punch window of `date` (start inclusive, end exclusive).
pub fn day_window(shift: Option<&ShiftRule>, date: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
    match shift {
        Some(shift) => {
            let (start, end) = shift.bounds(date);
            let to = (end + Duration::hours(WINDOW_AFTER_HOURS))
                .min(start + Duration::hours(WINDOW_MAX_HOURS));
            (start - Duration::hours(WINDOW_BEFORE_HOURS), to)
        }
        None => {
            let start = local_instant(date, NaiveTime::MIN);
            (start, start + Duration::days(1))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Punch {
    pub at: DateTime<Utc>,
    pub direction: PunchDirection,
}

/// The corrected times of an APPROVED correction (each side replaces the punches' value).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Correction {
    pub check_in: Option<DateTime<Utc>>,
    pub check_out: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DayStatus {
    /// At least one punch on a scheduled work day.
    Present,
    /// No punch on a scheduled work day.
    Absent,
    /// Approved leave (leave module).
    OnLeave,
    /// Not a work day of the employee's shift.
    Weekend,
    /// A public holiday (leave module).
    Holiday,
    /// No shift applies to the employee on this day.
    NotScheduled,
    /// Before the hire date or after the last day of employment.
    NotEmployed,
}

/// What is known about one employee on one day.
#[derive(Debug, Clone)]
pub struct DayFacts<'a> {
    pub date: NaiveDate,
    pub employed: bool,
    pub holiday: bool,
    pub leave: bool,
    pub shift: Option<&'a ShiftRule>,
    /// The punches inside the day's window, oldest first.
    pub punches: &'a [Punch],
    pub correction: Option<Correction>,
}

/// One computed day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayResult {
    pub status: DayStatus,
    pub check_in: Option<DateTime<Utc>>,
    pub check_out: Option<DateTime<Utc>>,
    pub late_minutes: i64,
    pub early_leave_minutes: i64,
    pub worked_minutes: i64,
    /// PRESENT with only one of check-in / check-out.
    pub missing_punch: bool,
    /// An approved correction changed the day.
    pub corrected: bool,
}

/// Check-in and check-out from the day's punches (oldest first).
pub fn pick(punches: &[Punch]) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
    let several = punches.len() >= 2;
    let check_in = punches
        .iter()
        .find(|p| p.direction == PunchDirection::In)
        .map(|p| p.at)
        .or_else(|| several.then(|| punches.first().map(|p| p.at)).flatten());
    let after_in = |at: DateTime<Utc>| check_in.is_none_or(|start| at > start);
    let check_out = punches
        .iter()
        .rev()
        .find(|p| p.direction == PunchDirection::Out && after_in(p.at))
        .map(|p| p.at)
        .or_else(|| {
            punches
                .last()
                .filter(|p| several && check_in.is_some_and(|start| p.at > start))
                .map(|p| p.at)
        });
    (check_in, check_out)
}

pub fn compute_day(facts: &DayFacts<'_>) -> DayResult {
    let (mut check_in, mut check_out) = pick(facts.punches);
    if let Some(correction) = facts.correction {
        check_in = correction.check_in.or(check_in);
        check_out = correction.check_out.or(check_out);
        if let (Some(start), Some(end)) = (check_in, check_out)
            && end <= start
        {
            check_out = None;
        }
    }
    let worked_minutes = match (check_in, check_out) {
        (Some(start), Some(end)) => (end - start).num_minutes().max(0),
        _ => 0,
    };
    let mut result = DayResult {
        status: DayStatus::Present,
        check_in,
        check_out,
        late_minutes: 0,
        early_leave_minutes: 0,
        worked_minutes,
        missing_punch: false,
        corrected: facts.correction.is_some(),
    };
    let shift = match (facts.employed, facts.holiday, facts.leave, facts.shift) {
        (false, ..) => {
            return DayResult {
                status: DayStatus::NotEmployed,
                check_in: None,
                check_out: None,
                worked_minutes: 0,
                corrected: false,
                ..result
            };
        }
        (true, true, ..) => DayStatus::Holiday,
        (true, false, true, _) => DayStatus::OnLeave,
        (true, false, false, None) => DayStatus::NotScheduled,
        (true, false, false, Some(shift)) if !shift.works_on(facts.date) => DayStatus::Weekend,
        (true, false, false, Some(shift)) => {
            if check_in.is_none() && check_out.is_none() {
                DayStatus::Absent
            } else {
                let (start, end) = shift.bounds(facts.date);
                if let Some(at) = check_in {
                    let late = (at - start).num_minutes();
                    if late > shift.grace_minutes {
                        result.late_minutes = late;
                    }
                }
                if let Some(at) = check_out {
                    let early = (end - at).num_minutes();
                    if early > shift.grace_minutes {
                        result.early_leave_minutes = early;
                    }
                }
                result.missing_punch = check_in.is_none() || check_out.is_none();
                DayStatus::Present
            }
        }
    };
    DayResult {
        status: shift,
        ..result
    }
}

/// Totals over a range of days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceTotals {
    /// Scheduled work days (present + absent).
    pub scheduled_days: i64,
    pub present_days: i64,
    pub absent_days: i64,
    pub leave_days: i64,
    pub holiday_days: i64,
    pub weekend_days: i64,
    pub not_scheduled_days: i64,
    pub late_days: i64,
    pub late_minutes: i64,
    pub early_leave_days: i64,
    pub early_leave_minutes: i64,
    pub worked_minutes: i64,
    pub missing_punch_days: i64,
}

impl AttendanceTotals {
    pub fn add(&mut self, day: &DayResult) {
        match day.status {
            DayStatus::Present => {
                self.scheduled_days += 1;
                self.present_days += 1;
            }
            DayStatus::Absent => {
                self.scheduled_days += 1;
                self.absent_days += 1;
            }
            DayStatus::OnLeave => self.leave_days += 1,
            DayStatus::Holiday => self.holiday_days += 1,
            DayStatus::Weekend => self.weekend_days += 1,
            DayStatus::NotScheduled => self.not_scheduled_days += 1,
            DayStatus::NotEmployed => {}
        }
        if day.late_minutes > 0 {
            self.late_days += 1;
            self.late_minutes += day.late_minutes;
        }
        if day.early_leave_minutes > 0 {
            self.early_leave_days += 1;
            self.early_leave_minutes += day.early_leave_minutes;
        }
        if day.missing_punch {
            self.missing_punch_days += 1;
        }
        self.worked_minutes += day.worked_minutes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    fn day_shift() -> ShiftRule {
        ShiftRule {
            start: time(8, 0),
            end: time(17, 0),
            grace_minutes: 15,
            work_days: vec![7, 1, 2, 3, 4],
        }
    }

    fn at(date: NaiveDate, h: u32, m: u32) -> DateTime<Utc> {
        local_instant(date, time(h, m))
    }

    fn punch(date: NaiveDate, h: u32, m: u32, direction: PunchDirection) -> Punch {
        Punch {
            at: at(date, h, m),
            direction,
        }
    }

    // 2026-11-01 is a Sunday.
    fn sunday() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()
    }

    fn facts<'a>(shift: &'a ShiftRule, punches: &'a [Punch]) -> DayFacts<'a> {
        DayFacts {
            date: sunday(),
            employed: true,
            holiday: false,
            leave: false,
            shift: Some(shift),
            punches,
            correction: None,
        }
    }

    #[test]
    fn saudi_time_is_utc_plus_three() {
        assert_eq!(at(sunday(), 8, 0).to_rfc3339(), "2026-11-01T05:00:00+00:00");
        assert_eq!(local_date(at(sunday(), 0, 30)), sunday());
        assert_eq!(iso_weekday(sunday()), 7);
    }

    #[test]
    fn on_time_within_grace_and_late_beyond_it() {
        let shift = day_shift();
        let d = sunday();
        let within = [
            punch(d, 8, 15, PunchDirection::In),
            punch(d, 17, 0, PunchDirection::Out),
        ];
        let result = compute_day(&facts(&shift, &within));
        assert_eq!(result.status, DayStatus::Present);
        assert_eq!((result.late_minutes, result.early_leave_minutes), (0, 0));
        assert_eq!(result.worked_minutes, 525);

        let late = [
            punch(d, 8, 16, PunchDirection::In),
            punch(d, 16, 30, PunchDirection::Out),
        ];
        let result = compute_day(&facts(&shift, &late));
        assert_eq!(result.late_minutes, 16, "beyond the grace: counted in full");
        assert_eq!(result.early_leave_minutes, 30);
        assert!(!result.missing_punch);
    }

    #[test]
    fn absent_missing_punch_weekend_leave_holiday_and_employment() {
        let shift = day_shift();
        let d = sunday();
        assert_eq!(compute_day(&facts(&shift, &[])).status, DayStatus::Absent);

        let only_in = [punch(d, 7, 55, PunchDirection::In)];
        let result = compute_day(&facts(&shift, &only_in));
        assert_eq!(result.status, DayStatus::Present);
        assert!(result.missing_punch);
        assert_eq!(result.worked_minutes, 0);

        let friday = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
        let weekend = DayFacts {
            date: friday,
            ..facts(&shift, &[])
        };
        assert_eq!(compute_day(&weekend).status, DayStatus::Weekend);

        let on_leave = DayFacts {
            leave: true,
            ..facts(&shift, &[])
        };
        assert_eq!(compute_day(&on_leave).status, DayStatus::OnLeave);
        let holiday = DayFacts {
            holiday: true,
            leave: true,
            ..facts(&shift, &[])
        };
        assert_eq!(compute_day(&holiday).status, DayStatus::Holiday);
        let no_shift = DayFacts {
            shift: None,
            ..facts(&shift, &[])
        };
        assert_eq!(compute_day(&no_shift).status, DayStatus::NotScheduled);
        let gone = DayFacts {
            employed: false,
            holiday: true,
            ..facts(&shift, &only_in)
        };
        let result = compute_day(&gone);
        assert_eq!(result.status, DayStatus::NotEmployed);
        assert_eq!(result.check_in, None);
    }

    #[test]
    fn devices_that_label_every_punch_alike_still_give_first_and_last() {
        let shift = day_shift();
        let d = sunday();
        let all_in = [
            punch(d, 7, 50, PunchDirection::In),
            punch(d, 12, 0, PunchDirection::In),
            punch(d, 17, 5, PunchDirection::In),
        ];
        let result = compute_day(&facts(&shift, &all_in));
        assert_eq!(result.check_in, Some(at(d, 7, 50)));
        assert_eq!(result.check_out, Some(at(d, 17, 5)));
        let all_out = [
            punch(d, 8, 30, PunchDirection::Out),
            punch(d, 17, 0, PunchDirection::Out),
        ];
        let result = compute_day(&facts(&shift, &all_out));
        assert_eq!(result.check_in, Some(at(d, 8, 30)));
        assert_eq!(result.check_out, Some(at(d, 17, 0)));
        assert_eq!(result.late_minutes, 30);
    }

    #[test]
    fn a_correction_replaces_one_side() {
        let shift = day_shift();
        let d = sunday();
        let only_in = [punch(d, 8, 40, PunchDirection::In)];
        let day = DayFacts {
            correction: Some(Correction {
                check_in: Some(at(d, 8, 0)),
                check_out: Some(at(d, 17, 0)),
            }),
            ..facts(&shift, &only_in)
        };
        let result = compute_day(&day);
        assert!(result.corrected);
        assert_eq!(result.late_minutes, 0);
        assert!(!result.missing_punch);
        assert_eq!(result.worked_minutes, 540);
    }

    #[test]
    fn overnight_shift_window_and_bounds() {
        let night = ShiftRule {
            start: time(22, 0),
            end: time(6, 0),
            grace_minutes: 0,
            work_days: vec![1, 2, 3, 4, 5, 6, 7],
        };
        let d = sunday();
        let (start, end) = night.bounds(d);
        assert_eq!(end - start, Duration::hours(8));
        let (from, to) = day_window(Some(&night), d);
        assert_eq!(from, at(d, 18, 0));
        assert_eq!(to, at(d.succ_opt().unwrap(), 14, 0));
        let next = day_window(Some(&night), d.succ_opt().unwrap());
        assert!(next.0 >= to, "two days never share a punch");
        let (from, to) = day_window(Some(&day_shift()), d);
        assert_eq!((from, to), (at(d, 4, 0), at(d.succ_opt().unwrap(), 1, 0)));
    }

    #[test]
    fn totals_add_up() {
        let shift = day_shift();
        let d = sunday();
        let late = [
            punch(d, 8, 30, PunchDirection::In),
            punch(d, 17, 0, PunchDirection::Out),
        ];
        let mut totals = AttendanceTotals::default();
        totals.add(&compute_day(&facts(&shift, &late)));
        totals.add(&compute_day(&facts(&shift, &[])));
        assert_eq!(totals.scheduled_days, 2);
        assert_eq!(totals.present_days, 1);
        assert_eq!(totals.absent_days, 1);
        assert_eq!((totals.late_days, totals.late_minutes), (1, 30));
        assert_eq!(totals.worked_minutes, 510);
    }
}
