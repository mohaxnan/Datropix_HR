//! Half-day leave (T-0253 S1): the first or the second half of ONE work day.
//!
//! - The company switches it on (`leave.half_day_enabled`, off by default) and a leave type says whether it may be
//!   taken so (`half_day_allowed`): both, or the request is refused.
//! - The half's clock times come from the employee's published shift of that day ([`window_of`]): a day of one work
//!   period is cut at its midpoint; a day of two periods (a split day: the gap between them is the break) gives the
//!   first period as the first half and the second as the second half. A day without a shift, a shift without fixed
//!   times (an open pattern) and a day of more than two periods are refused with a reason.
//! - The times are stored on the request when it is sent (`part_start_minute`, `part_end_minute`: minutes from the
//!   midnight that starts the leave date, migration 0112), like its counted dates: a later roster change never moves a
//!   sent request.
//! - A half day takes [`HALF_DAY_X100`] hundredths of a day from a balance (`leave_requests.days_x100`, generated in
//!   the database); the request's `days` stays 1, the number of counted dates. Two halves of one day make one day.
//!
//! Attendance and payroll read the half in T-0253 S2. Until then a type that is not paid in full cannot allow half
//! days ([`crate::types`]), so no pay depends on a half day yet.

use attendance::compute::{DayPlan, PlanKind};
use chrono::{NaiveTime, Timelike};
use serde::{Deserialize, Serialize};

/// Hundredths of a day a half-day request takes from a balance.
pub const HALF_DAY_X100: i64 = 50;

const MINUTES_PER_DAY: i32 = 24 * 60;

/// Which half of the work day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DayPart {
    FirstHalf,
    SecondHalf,
}

impl DayPart {
    pub const fn db_value(self) -> &'static str {
        match self {
            DayPart::FirstHalf => "FIRST_HALF",
            DayPart::SecondHalf => "SECOND_HALF",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "FIRST_HALF" => Some(DayPart::FirstHalf),
            "SECOND_HALF" => Some(DayPart::SecondHalf),
            _ => None,
        }
    }
}

/// The half of a day a request is for, with its clock times (local time of the shift).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HalfDay {
    pub day_part: DayPart,
    /// `HH:MM`.
    pub start_time: String,
    /// `HH:MM`.
    pub end_time: String,
    /// The half starts on the day after the leave date (the second half of a night shift).
    pub starts_next_day: bool,
    /// The half ends on the day after the leave date, midnight included.
    pub ends_next_day: bool,
}

/// The clock window of a half, in minutes from the midnight that starts the leave date: `end_minute` (and, for the
/// second half of a night shift, `start_minute`) may lie on the next day (1440 and above). Always start < end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HalfWindow {
    pub start_minute: i32,
    pub end_minute: i32,
}

impl HalfDay {
    pub(crate) fn of(day_part: DayPart, window: HalfWindow) -> Self {
        HalfDay {
            day_part,
            start_time: clock(window.start_minute),
            end_time: clock(window.end_minute),
            starts_next_day: window.start_minute >= MINUTES_PER_DAY,
            ends_next_day: window.end_minute >= MINUTES_PER_DAY,
        }
    }
}

/// Why a day cannot be cut in halves; the field code of the refusal on `day_part`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoHalf {
    /// A rest day, or no published schedule covers the date.
    NoShift,
    /// An open pattern: hours to work, no start and end.
    NoFixedTimes,
    /// Three work periods: two breaks, so no single place to cut.
    TooManyPeriods,
}

impl NoHalf {
    pub const fn code(self) -> &'static str {
        match self {
            NoHalf::NoShift => NO_SHIFT_THAT_DAY,
            NoHalf::NoFixedTimes => SHIFT_WITHOUT_FIXED_TIMES,
            NoHalf::TooManyPeriods => MORE_THAN_TWO_PERIODS,
        }
    }
}

/// The company has not switched half-day leave on.
pub const HALF_DAY_DISABLED: &str = "HALF_DAY_DISABLED";
/// The leave type may not be taken as a half day.
pub const NOT_ALLOWED_FOR_TYPE: &str = "NOT_ALLOWED_FOR_TYPE";
/// A half day is one date: `start_date` and `end_date` differ.
pub const NOT_ONE_DAY: &str = "NOT_ONE_DAY";
pub const NO_SHIFT_THAT_DAY: &str = "NO_SHIFT_THAT_DAY";
pub const SHIFT_WITHOUT_FIXED_TIMES: &str = "SHIFT_WITHOUT_FIXED_TIMES";
pub const MORE_THAN_TWO_PERIODS: &str = "MORE_THAN_TWO_PERIODS";
/// The leave type is not paid in full: until payroll reads a half day (S2) no pay may depend on one.
pub const NEEDS_FULL_PAY: &str = "NEEDS_FULL_PAY";

/// What a request reads of its leave type to know whether it may be for half a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeFacts {
    /// The type's own switch (`half_day_allowed`).
    pub allowed: bool,
    /// The sick-leave tiers, or pay tiers of its own.
    pub tiered: bool,
    /// The leave of an event (marriage, a death, a birth): whole days.
    pub event: bool,
    /// `pay_bp` is 10000.
    pub paid_in_full: bool,
}

/// Why a request of this type cannot be for half a day, `None` when it can. The rules of saving a type version,
/// checked again at the request: a row written before them, or by another writer, is not trusted.
pub const fn type_refusal(facts: TypeFacts) -> Option<&'static str> {
    if !facts.allowed || facts.tiered || facts.event {
        Some(NOT_ALLOWED_FOR_TYPE)
    } else if !facts.paid_in_full {
        Some(NEEDS_FULL_PAY)
    } else {
        None
    }
}

fn minutes(time: NaiveTime) -> i32 {
    i32::try_from(time.num_seconds_from_midnight() / 60).unwrap_or(0)
}

/// `HH:MM` of a minute of the leave date or of the day after it.
fn clock(minute: i32) -> String {
    let minute = minute.rem_euclid(MINUTES_PER_DAY);
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// A work period as minutes from the midnight of its day: (start, end), the end after the start (a period that ends
/// at or before its start time ends on the next day).
fn span(start: NaiveTime, end: NaiveTime) -> (i32, i32) {
    let start = minutes(start);
    let mut length = (minutes(end) - start).rem_euclid(MINUTES_PER_DAY);
    if length == 0 {
        length = MINUTES_PER_DAY;
    }
    (start, start + length)
}

/// The window of `part` of the day `plan` describes; `None` plan = no schedule covers the date. A midpoint between
/// two minutes is cut at the earlier one, so the two halves always meet.
pub fn window_of(plan: Option<&DayPlan>, part: DayPart) -> Result<HalfWindow, NoHalf> {
    let plan = plan.filter(|plan| plan.work_day).ok_or(NoHalf::NoShift)?;
    let periods = match &plan.kind {
        PlanKind::Fixed(periods) => periods,
        PlanKind::Open(_) => return Err(NoHalf::NoFixedTimes),
    };
    let (start_minute, end_minute) = match periods.as_slice() {
        [] => return Err(NoHalf::NoShift),
        [only] => {
            let (start, end) = span(only.start, only.end);
            let middle = start + (end - start) / 2;
            match part {
                DayPart::FirstHalf => (start, middle),
                DayPart::SecondHalf => (middle, end),
            }
        }
        [first, second] => match part {
            DayPart::FirstHalf => span(first.start, first.end),
            DayPart::SecondHalf => span(second.start, second.end),
        },
        _ => return Err(NoHalf::TooManyPeriods),
    };
    if start_minute >= end_minute {
        // A period of one minute has no first half (the pattern editor allows none; kept for the table's check).
        return Err(NoHalf::NoFixedTimes);
    }
    Ok(HalfWindow {
        start_minute,
        end_minute,
    })
}

#[cfg(test)]
mod tests {
    use attendance::compute::{OpenMode, OpenRule, PeriodRule};

    use super::*;

    fn time(hour: u32, minute: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(hour, minute, 0).unwrap()
    }

    fn period(start: (u32, u32), end: (u32, u32)) -> PeriodRule {
        PeriodRule {
            start: time(start.0, start.1),
            end: time(end.0, end.1),
            unpaid_break_minutes: 0,
        }
    }

    fn day(periods: Vec<PeriodRule>) -> DayPlan {
        DayPlan {
            work_day: true,
            kind: PlanKind::Fixed(periods),
            ..DayPlan::rest()
        }
    }

    fn window(start: (i32, i32), end: (i32, i32)) -> HalfWindow {
        HalfWindow {
            start_minute: start.0 * 60 + start.1,
            end_minute: end.0 * 60 + end.1,
        }
    }

    #[test]
    fn a_type_takes_halves_only_when_switched_on_untiered_without_an_event_and_paid_in_full() {
        let good = TypeFacts {
            allowed: true,
            tiered: false,
            event: false,
            paid_in_full: true,
        };
        assert_eq!(type_refusal(good), None);
        for refused in [
            TypeFacts {
                allowed: false,
                ..good
            },
            TypeFacts {
                tiered: true,
                ..good
            },
            TypeFacts {
                event: true,
                ..good
            },
        ] {
            assert_eq!(type_refusal(refused), Some(NOT_ALLOWED_FOR_TYPE));
        }
        let half_pay = TypeFacts {
            paid_in_full: false,
            ..good
        };
        assert_eq!(type_refusal(half_pay), Some(NEEDS_FULL_PAY));
    }

    #[test]
    fn one_period_is_cut_at_its_midpoint() {
        // Card T-0253: a first half on an 08:00-16:00 shift covers 08:00-12:00.
        let plan = day(vec![period((8, 0), (16, 0))]);
        assert_eq!(
            window_of(Some(&plan), DayPart::FirstHalf),
            Ok(window((8, 0), (12, 0)))
        );
        assert_eq!(
            window_of(Some(&plan), DayPart::SecondHalf),
            Ok(window((12, 0), (16, 0)))
        );
        // The two halves meet: nothing of the day is left out and nothing counted twice.
        let odd = day(vec![period((8, 0), (16, 25))]);
        assert_eq!(
            window_of(Some(&odd), DayPart::FirstHalf),
            Ok(window((8, 0), (12, 12)))
        );
        assert_eq!(
            window_of(Some(&odd), DayPart::SecondHalf),
            Ok(window((12, 12), (16, 25)))
        );
        let shown = HalfDay::of(DayPart::FirstHalf, window((8, 0), (12, 0)));
        assert_eq!(
            (shown.start_time.as_str(), shown.end_time.as_str()),
            ("08:00", "12:00")
        );
        assert!(!shown.starts_next_day && !shown.ends_next_day);
    }

    #[test]
    fn a_night_shift_is_cut_across_midnight() {
        let plan = day(vec![period((22, 0), (6, 0))]);
        let first = window_of(Some(&plan), DayPart::FirstHalf).unwrap();
        let second = window_of(Some(&plan), DayPart::SecondHalf).unwrap();
        assert_eq!(first, window((22, 0), (26, 0)));
        assert_eq!(second, window((26, 0), (30, 0)));
        let first = HalfDay::of(DayPart::FirstHalf, first);
        assert_eq!(
            (first.start_time.as_str(), first.end_time.as_str()),
            ("22:00", "02:00")
        );
        assert!(!first.starts_next_day && first.ends_next_day);
        let second = HalfDay::of(DayPart::SecondHalf, second);
        assert_eq!(
            (second.start_time.as_str(), second.end_time.as_str()),
            ("02:00", "06:00")
        );
        assert!(second.starts_next_day && second.ends_next_day);
        // A shift that ends at midnight: the second half ends where the next day starts.
        let late = day(vec![period((20, 0), (0, 0))]);
        let second = window_of(Some(&late), DayPart::SecondHalf).unwrap();
        assert_eq!(second, window((22, 0), (24, 0)));
        assert_eq!(HalfDay::of(DayPart::SecondHalf, second).end_time, "00:00");
    }

    #[test]
    fn a_split_day_is_cut_at_its_break() {
        let plan = day(vec![period((8, 0), (12, 0)), period((16, 0), (20, 0))]);
        assert_eq!(
            window_of(Some(&plan), DayPart::FirstHalf),
            Ok(window((8, 0), (12, 0)))
        );
        assert_eq!(
            window_of(Some(&plan), DayPart::SecondHalf),
            Ok(window((16, 0), (20, 0)))
        );
    }

    #[test]
    fn days_without_a_place_to_cut_are_refused_with_a_reason() {
        assert_eq!(window_of(None, DayPart::FirstHalf), Err(NoHalf::NoShift));
        assert_eq!(
            window_of(Some(&DayPlan::rest()), DayPart::FirstHalf),
            Err(NoHalf::NoShift)
        );
        let rest_with_periods = DayPlan {
            work_day: false,
            ..day(vec![period((8, 0), (16, 0))])
        };
        assert_eq!(
            window_of(Some(&rest_with_periods), DayPart::SecondHalf),
            Err(NoHalf::NoShift)
        );
        let open = DayPlan {
            work_day: true,
            kind: PlanKind::Open(OpenRule {
                mode: OpenMode::Daily,
                required_minutes: 480,
                earliest: None,
            }),
            ..DayPlan::rest()
        };
        assert_eq!(
            window_of(Some(&open), DayPart::FirstHalf),
            Err(NoHalf::NoFixedTimes)
        );
        let three = day(vec![
            period((6, 0), (9, 0)),
            period((11, 0), (14, 0)),
            period((16, 0), (19, 0)),
        ]);
        assert_eq!(
            window_of(Some(&three), DayPart::FirstHalf),
            Err(NoHalf::TooManyPeriods)
        );
        assert_eq!(NoHalf::NoShift.code(), "NO_SHIFT_THAT_DAY");
    }

    #[test]
    fn the_stored_value_reads_back() {
        for part in [DayPart::FirstHalf, DayPart::SecondHalf] {
            assert_eq!(DayPart::from_db(part.db_value()), Some(part));
        }
        assert_eq!(DayPart::from_db("MORNING"), None);
    }
}
