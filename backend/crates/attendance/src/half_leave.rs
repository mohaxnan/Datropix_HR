//! A half-day leave as attendance reads it (T-0253 S2).
//!
//! The leave module stores a half as a part (first / second) of ONE date with the clock window it had when the
//! request was sent ([`LeaveHalf`], minutes from the midnight that starts the date). [`day_leave`] says what the
//! approved leave of a person means for one day, and every reader of approved leave in this crate asks it:
//! - a whole-day leave, or both halves of the date: a leave day, as before;
//! - one half whose stored window is still the half of the day's schedule ([`DayPlan::halves`]): the day is judged
//!   on the other half only. The window is taken out of the day the way an approved short absence is
//!   ([`crate::compute::DayFacts::leave_half`]), so nothing is late, early or short inside it;
//! - one half whose window no longer fits (the roster changed after the approval, a rest day, an hours-only
//!   pattern, three periods): the day is NOT judged. It stays a leave day, as every half was before S2, so nobody
//!   loses pay through a roster change he did not make. The leave itself still costs its half.
//!
//! The confirmed monthly sheet does not store a half yet (part B of the card): its reader
//! ([`crate::report::compute_days`]) keeps every half-day leave a whole leave day.

use chrono::{Duration, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::LeaveSpan;
use crate::compute::{Away, DayPlan, DayResult, DayStatus, local_instant_at};

/// Hundredths of a day a half takes: of the leave, and of an absence of the other half.
pub const HALF_DAY_X100: i64 = 50;
/// Hundredths of a whole day.
pub const WHOLE_DAY_X100: i64 = 100;

/// Which half of the work day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeaveDayPart {
    FirstHalf,
    SecondHalf,
}

impl LeaveDayPart {
    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "FIRST_HALF" => Some(LeaveDayPart::FirstHalf),
            "SECOND_HALF" => Some(LeaveDayPart::SecondHalf),
            _ => None,
        }
    }

    const fn index(self) -> usize {
        match self {
            LeaveDayPart::FirstHalf => 0,
            LeaveDayPart::SecondHalf => 1,
        }
    }
}

/// The half of a half-day leave as it is stored on the request: minutes from the midnight that starts the leave
/// date; the end, and the start of the second half of a night shift, may lie on the next day (1440 and above).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaveHalf {
    pub part: LeaveDayPart,
    pub start_minute: i32,
    pub end_minute: i32,
}

/// The half-day leave of one judged day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HalfLeaveDay {
    pub half: LeaveHalf,
    /// The other half was judged. False: the stored window is not a half of the day's schedule any more, so the
    /// day stayed a leave day.
    pub judged: bool,
}

/// What the approved leave of one person means for one day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DayLeave<'a> {
    /// The leave type of the day (of the first leave found).
    pub code: Option<&'a str>,
    /// The day is a leave day: nothing of it is judged.
    pub whole: bool,
    /// The day has ONE half on leave.
    pub half: Option<HalfLeaveDay>,
    /// The hours of a judged half, for [`crate::compute::DayFacts::leave_half`].
    pub away: Option<Away>,
}

impl DayLeave<'_> {
    /// [`crate::compute::DayFacts::leave_half`] of the day.
    pub fn hours(&self) -> &[Away] {
        self.away.as_slice()
    }
}

/// The leave of `employee` on `date` among `leaves`, read against the day's schedule `plan` (with the offset its
/// local times are read at).
pub fn day_leave<'a>(
    leaves: &'a [LeaveSpan],
    employee: Uuid,
    date: NaiveDate,
    plan: Option<&DayPlan>,
) -> DayLeave<'a> {
    let mut of_day = leaves
        .iter()
        .filter(|l| l.employee_id == employee && l.start <= date && date <= l.end);
    let Some(first) = of_day.next() else {
        return DayLeave::default();
    };
    let code = Some(first.leave_type_code.as_str());
    let whole = DayLeave {
        code,
        whole: true,
        half: None,
        away: None,
    };
    let Some(half) = first.half else {
        return whole;
    };
    // The other half, or (rows the leave module refuses) a whole-day leave beside the half: a leave day.
    if of_day.any(|other| other.half.is_none_or(|h| h.part != half.part)) {
        return whole;
    }
    match window_of(half, date, plan) {
        Some(away) => DayLeave {
            code,
            whole: false,
            half: Some(HalfLeaveDay { half, judged: true }),
            away: Some(away),
        },
        None => DayLeave {
            half: Some(HalfLeaveDay {
                half,
                judged: false,
            }),
            ..whole
        },
    }
}

/// The hours of `half` on `date` when its stored window is still that half of `plan`; None when it does not fit.
fn window_of(half: LeaveHalf, date: NaiveDate, plan: Option<&DayPlan>) -> Option<Away> {
    let plan = plan?;
    let halves = plan.halves().ok()?;
    if halves[half.part.index()] != (half.start_minute, half.end_minute) {
        return None;
    }
    hours_of(plan, date, half.part)
}

/// The hours of `part` of the day `plan` describes on `date`; None for a day without two halves.
pub fn hours_of(plan: &DayPlan, date: NaiveDate, part: LeaveDayPart) -> Option<Away> {
    let (start, end) = plan.halves().ok()?[part.index()];
    if start >= end {
        // A period of one minute has no first half.
        return None;
    }
    let midnight = local_instant_at(plan.offset, date, NaiveTime::MIN);
    Some(Away {
        from: midnight + Duration::minutes(i64::from(start)),
        to: midnight + Duration::minutes(i64::from(end)),
    })
}

/// Hundredths of the day `day` was absent: a whole day, or the other half of a judged half-day leave. The leave
/// half is the leave's, so one day never counts more than 100 between the two. Nothing when he was allowed to be away
/// the whole day (T-0237).
pub fn absent_x100(day: &DayResult, half: Option<&HalfLeaveDay>) -> i64 {
    match (day.status, half) {
        _ if day.absence_excused => 0,
        (DayStatus::Absent, Some(half)) if half.judged => WHOLE_DAY_X100 - HALF_DAY_X100,
        (DayStatus::Absent, _) => WHOLE_DAY_X100,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compute::{PeriodRule, PlanKind, ShiftRule, saudi};

    fn time(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    // A Sunday.
    fn date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()
    }

    fn plan(start: (u32, u32), end: (u32, u32)) -> DayPlan {
        ShiftRule::single(
            time(start.0, start.1),
            time(end.0, end.1),
            15,
            vec![1, 2, 3, 4, 5, 6, 7],
        )
        .plan(date(), false)
    }

    fn span(employee: Uuid, half: Option<(LeaveDayPart, i32, i32)>) -> LeaveSpan {
        LeaveSpan {
            employee_id: employee,
            start: date(),
            end: date(),
            leave_type_code: "annual".into(),
            half: half.map(|(part, start_minute, end_minute)| LeaveHalf {
                part,
                start_minute,
                end_minute,
            }),
        }
    }

    const FIRST: LeaveDayPart = LeaveDayPart::FirstHalf;
    const SECOND: LeaveDayPart = LeaveDayPart::SecondHalf;

    #[test]
    fn a_half_that_is_the_half_of_the_shift_is_judged_with_its_hours() {
        let me = Uuid::now_v7();
        let plan = plan((8, 0), (16, 0));
        let leaves = [span(me, Some((FIRST, 480, 720)))];
        let found = day_leave(&leaves, me, date(), Some(&plan));
        assert!(!found.whole);
        assert_eq!(found.code, Some("annual"));
        assert!(found.half.unwrap().judged);
        let away = found.away.unwrap();
        assert_eq!(away.from, local_instant_at(saudi(), date(), time(8, 0)));
        assert_eq!(away.to, local_instant_at(saudi(), date(), time(12, 0)));
        // Somebody else's leave, another date: nothing.
        assert_eq!(
            day_leave(&leaves, Uuid::now_v7(), date(), Some(&plan)),
            DayLeave::default()
        );
        let next = date().succ_opt().unwrap();
        assert_eq!(
            day_leave(&leaves, me, next, Some(&plan)),
            DayLeave::default()
        );
    }

    #[test]
    fn the_second_half_of_a_night_shift_lies_on_the_next_day() {
        let me = Uuid::now_v7();
        // 22:00 to 06:00: the halves are 22:00-02:00 and 02:00-06:00.
        let plan = plan((22, 0), (6, 0));
        assert_eq!(plan.halves(), Ok([(1320, 1560), (1560, 1800)]));
        let leaves = [span(me, Some((SECOND, 1560, 1800)))];
        let away = day_leave(&leaves, me, date(), Some(&plan)).away.unwrap();
        let next = date().succ_opt().unwrap();
        assert_eq!(away.from, local_instant_at(saudi(), next, time(2, 0)));
        assert_eq!(away.to, local_instant_at(saudi(), next, time(6, 0)));
    }

    #[test]
    fn two_halves_or_a_whole_day_make_a_leave_day() {
        let me = Uuid::now_v7();
        let plan = plan((8, 0), (16, 0));
        let both = [
            span(me, Some((FIRST, 480, 720))),
            span(me, Some((SECOND, 720, 960))),
        ];
        let found = day_leave(&both, me, date(), Some(&plan));
        assert!(found.whole && found.half.is_none() && found.away.is_none());
        let whole = [span(me, None)];
        let found = day_leave(&whole, me, date(), Some(&plan));
        assert!(found.whole && found.half.is_none());
    }

    #[test]
    fn a_window_that_no_longer_fits_the_schedule_leaves_the_day_unjudged() {
        let me = Uuid::now_v7();
        let leaves = [span(me, Some((FIRST, 480, 720)))];
        let unjudged = |plan: Option<&DayPlan>| {
            let found = day_leave(&leaves, me, date(), plan);
            assert!(found.whole, "{plan:?}");
            assert_eq!(found.away, None);
            assert!(!found.half.unwrap().judged);
        };
        // The roster moved him to 09:00-17:00, to an evening shift, to a longer day.
        unjudged(Some(&plan((9, 0), (17, 0))));
        unjudged(Some(&plan((14, 0), (22, 0))));
        unjudged(Some(&plan((8, 0), (18, 0))));
        // A rest day, no schedule at all, an hours-only pattern, three periods.
        unjudged(Some(&DayPlan::rest()));
        unjudged(None);
        let mut open = plan((8, 0), (16, 0));
        open.kind = PlanKind::Open(crate::compute::OpenRule {
            mode: crate::compute::OpenMode::Daily,
            required_minutes: 480,
            earliest: None,
        });
        unjudged(Some(&open));
        let mut three = plan((8, 0), (16, 0));
        let period = |from: u32, to: u32| PeriodRule {
            start: time(from, 0),
            end: time(to, 0),
            unpaid_break_minutes: 0,
        };
        three.kind = PlanKind::Fixed(vec![period(8, 10), period(11, 13), period(14, 16)]);
        unjudged(Some(&three));
    }

    #[test]
    fn an_absence_beside_a_judged_half_is_half_a_day() {
        let absent = DayResult::empty(DayStatus::Absent);
        let half = |judged| HalfLeaveDay {
            half: LeaveHalf {
                part: FIRST,
                start_minute: 480,
                end_minute: 720,
            },
            judged,
        };
        assert_eq!(absent_x100(&absent, None), 100);
        assert_eq!(absent_x100(&absent, Some(&half(true))), 50);
        assert_eq!(absent_x100(&absent, Some(&half(false))), 100);
        let present = DayResult::empty(DayStatus::Present);
        assert_eq!(absent_x100(&present, Some(&half(true))), 0);

        // The totals of a range say the same: two days ABSENT, one of them beside a leave half = 1.5 days.
        let mut totals = crate::compute::AttendanceTotals::default();
        totals.add_beside(&absent, None);
        totals.add_beside(&absent, Some(&half(true)));
        totals.add_beside(&present, Some(&half(true)));
        assert_eq!((totals.absent_days, totals.absent_x100), (2, 150));
        assert_eq!(totals.scheduled_days, 3);
        // Without a half the hundredths are the days.
        let mut plain = crate::compute::AttendanceTotals::default();
        plain.add(&absent);
        plain.add(&absent);
        assert_eq!((plain.absent_days, plain.absent_x100), (2, 200));
    }
}

/// The judged day beside a half-day leave, case by case (card T-0253 S2). Times are local; the day is a Sunday.
#[cfg(test)]
mod judged_days {
    use chrono::{DateTime, Utc};

    use super::*;
    use crate::compute::{
        DayFacts, MissingOutRule, OpenMode, OpenRule, OvertimeMode, PeriodRule, PlanKind, Punch,
        PunchDirection, ShiftRule, compute_day, saudi,
    };

    /// (the half on leave, the punches as `h:m`, the numbers of the judged day).
    type Case = (
        LeaveDayPart,
        &'static [(u32, u32)],
        (DayStatus, i64, i64, i64, i64),
    );

    const FIRST: LeaveDayPart = LeaveDayPart::FirstHalf;
    const SECOND: LeaveDayPart = LeaveDayPart::SecondHalf;

    fn date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()
    }

    fn time(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    /// `h:m` of the day; 24 and above is the next day.
    fn at(h: u32, m: u32) -> DateTime<Utc> {
        let day = date() + Duration::days(i64::from(h / 24));
        local_instant_at(saudi(), day, time(h % 24, m))
    }

    fn punches(times: &[(u32, u32)]) -> Vec<Punch> {
        let direction = |index: usize| {
            if index.is_multiple_of(2) {
                PunchDirection::In
            } else {
                PunchDirection::Out
            }
        };
        times
            .iter()
            .enumerate()
            .map(|(index, (h, m))| Punch {
                at: at(*h, *m),
                direction: direction(index),
            })
            .collect()
    }

    /// One period, 15 minutes of grace counted from the period start, overtime after the end from 30 minutes.
    fn shift(start: u32, end: u32) -> DayPlan {
        ShiftRule::single(
            time(start, 0),
            time(end % 24, 0),
            15,
            vec![1, 2, 3, 4, 5, 6, 7],
        )
        .plan(date(), false)
    }

    fn period(start: u32, end: u32, unpaid_break_minutes: i64) -> PeriodRule {
        PeriodRule {
            start: time(start, 0),
            end: time(end % 24, 0),
            unpaid_break_minutes,
        }
    }

    fn with_periods(periods: Vec<PeriodRule>) -> DayPlan {
        DayPlan {
            kind: PlanKind::Fixed(periods),
            ..shift(8, 16)
        }
    }

    /// The leave of the `part` of `plan` as the leave module stored it when the request was sent.
    fn half_of(plan: &DayPlan, part: LeaveDayPart) -> LeaveHalf {
        let (start_minute, end_minute) = plan.halves().unwrap()[part.index()];
        LeaveHalf {
            part,
            start_minute,
            end_minute,
        }
    }

    struct Day<'a> {
        plan: &'a DayPlan,
        half: Option<LeaveHalf>,
        punches: &'a [(u32, u32)],
        away: &'a [Away],
        holiday: bool,
    }

    impl<'a> Day<'a> {
        fn of(plan: &'a DayPlan, part: LeaveDayPart, punches: &'a [(u32, u32)]) -> Self {
            Day {
                plan,
                half: Some(half_of(plan, part)),
                punches,
                away: &[],
                holiday: false,
            }
        }

        /// The day as every reader computes it: the leave through [`day_leave`], then [`compute_day`].
        fn judged(&self) -> (DayResult, i64) {
            let me = Uuid::nil();
            let leaves: Vec<LeaveSpan> = self
                .half
                .map(|half| LeaveSpan {
                    employee_id: me,
                    start: date(),
                    end: date(),
                    leave_type_code: "annual".into(),
                    half: Some(half),
                })
                .into_iter()
                .collect();
            let leave = day_leave(&leaves, me, date(), Some(self.plan));
            let punches = punches(self.punches);
            let result = compute_day(&DayFacts {
                date: date(),
                employed: true,
                holiday: self.holiday,
                leave: leave.whole,
                exempt: false,
                plan: Some(self.plan),
                punches: &punches,
                correction: None,
                away: self.away,
                whole_day_away: false,
                leave_half: leave.hours(),
                accepted: &[],
            });
            (result, absent_x100(&result, leave.half.as_ref()))
        }
    }

    /// (status, late, early leave, short, worked) of a day.
    fn figures(day: &Day<'_>) -> (DayStatus, i64, i64, i64, i64) {
        let (result, _) = day.judged();
        (
            result.status,
            result.late_minutes,
            result.early_leave_minutes,
            result.short_minutes,
            result.worked_minutes,
        )
    }

    use DayStatus::{Absent, Holiday, OnLeave, Present};

    #[test]
    fn one_period_is_judged_on_the_other_half_only() {
        let plan = shift(8, 16);
        // (the half on leave, punches, what is expected)
        let cases: &[Case] = &[
            // The card's line: a first half on 08:00-16:00 covers 08:00-12:00 and a punch at 12:00 is not late.
            (FIRST, &[(12, 0), (16, 0)], (Present, 0, 0, 0, 240)),
            // Within the grace after the leave half, then beyond it: late from the end of the leave, in full.
            (FIRST, &[(12, 10), (16, 0)], (Present, 0, 0, 0, 230)),
            (FIRST, &[(12, 20), (16, 0)], (Present, 20, 0, 0, 220)),
            // Leaving before the end of the worked half is early leave, as on any day.
            (FIRST, &[(12, 0), (15, 30)], (Present, 0, 30, 0, 210)),
            // He came during his leave: nothing is late, and the hours are worked hours.
            (FIRST, &[(10, 0), (16, 0)], (Present, 0, 0, 0, 360)),
            // A second half on leave: the morning is judged, leaving when the leave begins is not early.
            (SECOND, &[(8, 0), (12, 0)], (Present, 0, 0, 0, 240)),
            (SECOND, &[(8, 30), (12, 0)], (Present, 30, 0, 0, 210)),
            (SECOND, &[(8, 0), (11, 30)], (Present, 0, 30, 0, 210)),
            (SECOND, &[(8, 0), (16, 0)], (Present, 0, 0, 0, 480)),
            // He never came for the half he works: absent (half a day, below).
            (FIRST, &[], (Absent, 0, 0, 0, 0)),
            (SECOND, &[], (Absent, 0, 0, 0, 0)),
        ];
        for (part, punches, expected) in cases {
            let day = Day::of(&plan, *part, punches);
            assert_eq!(figures(&day), *expected, "{part:?} {punches:?}");
        }
        // The same punches without the leave: four hours late.
        let plain = Day {
            half: None,
            ..Day::of(&plan, FIRST, &[(12, 0), (16, 0)])
        };
        assert_eq!(figures(&plain), (Present, 240, 0, 0, 240));
    }

    #[test]
    fn an_absence_beside_the_leave_half_is_half_a_day_never_a_whole_one() {
        let plan = shift(8, 16);
        for part in [FIRST, SECOND] {
            let (result, absent) = Day::of(&plan, part, &[]).judged();
            assert_eq!((result.status, absent), (Absent, 50), "{part:?}");
            // Nothing else is counted on top of the absence.
            assert_eq!(
                (
                    result.late_minutes,
                    result.short_minutes,
                    result.excused_minutes
                ),
                (0, 0, 0)
            );
        }
        let (result, absent) = Day::of(&plan, FIRST, &[(12, 0), (16, 0)]).judged();
        assert_eq!((result.status, absent), (Present, 0));
        // Without any leave an absent day is a whole day.
        let plain = Day {
            half: None,
            ..Day::of(&plan, FIRST, &[])
        };
        assert_eq!(plain.judged().1, 100);
    }

    #[test]
    fn a_split_day_has_its_two_periods_as_halves() {
        let plan = with_periods(vec![period(8, 12, 0), period(16, 20, 0)]);
        let cases: &[Case] = &[
            // The morning period on leave: the evening one is the day. Nothing is short for the morning.
            (FIRST, &[(16, 0), (20, 0)], (Present, 0, 0, 0, 240)),
            (FIRST, &[(16, 20), (19, 30)], (Present, 20, 30, 0, 190)),
            (FIRST, &[], (Absent, 0, 0, 0, 0)),
            // The evening period on leave.
            (SECOND, &[(8, 0), (12, 0)], (Present, 0, 0, 0, 240)),
            (SECOND, &[(8, 20), (12, 0)], (Present, 20, 0, 0, 220)),
            (SECOND, &[], (Absent, 0, 0, 0, 0)),
        ];
        for (part, punches, expected) in cases {
            let day = Day::of(&plan, *part, punches);
            assert_eq!(figures(&day), *expected, "{part:?} {punches:?}");
        }
        // Without leave the evening alone leaves the morning period short.
        let plain = Day {
            half: None,
            ..Day::of(&plan, FIRST, &[(16, 0), (20, 0)])
        };
        assert_eq!(figures(&plain), (Present, 0, 0, 240, 240));
    }

    #[test]
    fn a_night_shift_is_judged_across_midnight() {
        // 22:00 to 06:00: the halves are 22:00-02:00 and 02:00-06:00 of the next day (26:00 and 30:00 here).
        let plan = shift(22, 30);
        let cases: &[Case] = &[
            (SECOND, &[(22, 0), (26, 0)], (Present, 0, 0, 0, 240)),
            (SECOND, &[(22, 0), (25, 30)], (Present, 0, 30, 0, 210)),
            (FIRST, &[(26, 0), (30, 0)], (Present, 0, 0, 0, 240)),
            (FIRST, &[(26, 20), (30, 0)], (Present, 20, 0, 0, 220)),
            (FIRST, &[], (Absent, 0, 0, 0, 0)),
        ];
        for (part, punches, expected) in cases {
            let day = Day::of(&plan, *part, punches);
            assert_eq!(figures(&day), *expected, "{part:?} {punches:?}");
        }
    }

    #[test]
    fn a_flexible_start_owes_its_minutes_before_the_leave_begins() {
        // 08:00-16:00, the start may move by 60 minutes and the end moves with it.
        let mut plan = shift(8, 16);
        plan.tolerance.flexible_start_minutes = 60;
        let cases: &[Case] = &[
            // In at 08:40: he owes 40 minutes, so his morning ends at 12:40 and the leave half is 12:40-16:40.
            (SECOND, &[(8, 40), (12, 40)], (Present, 0, 0, 0, 240)),
            (SECOND, &[(8, 40), (12, 0)], (Present, 0, 40, 0, 200)),
            (SECOND, &[(8, 0), (12, 0)], (Present, 0, 0, 0, 240)),
            // A first half on leave: he is expected when it ends. The flexible hour was inside the leave, so
            // it does not start again after it, as after an approved short absence.
            (FIRST, &[(12, 0), (16, 0)], (Present, 0, 0, 0, 240)),
            (FIRST, &[(12, 30), (16, 0)], (Present, 30, 0, 0, 210)),
        ];
        for (part, punches, expected) in cases {
            let day = Day::of(&plan, *part, punches);
            assert_eq!(figures(&day), *expected, "{part:?} {punches:?}");
        }
    }

    #[test]
    fn the_leave_half_takes_its_share_of_the_unpaid_break() {
        // 08:00-17:00 with one unpaid hour: 8 hours of work. The halves are 08:00-12:30 and 12:30-17:00, each
        // with half of the break: 4 hours of work.
        let plan = with_periods(vec![period(8, 17, 60)]);
        assert_eq!(plan.halves(), Ok([(480, 750), (750, 1020)]));
        let worked = Day::of(&plan, FIRST, &[(12, 30), (17, 0)]);
        assert_eq!(figures(&worked), (Present, 0, 0, 0, 240));
        let morning = Day::of(&plan, SECOND, &[(8, 0), (12, 30)]);
        assert_eq!(figures(&morning), (Present, 0, 0, 0, 240));
        // Without leave the whole break is his.
        let plain = Day {
            half: None,
            ..Day::of(&plan, FIRST, &[(8, 0), (17, 0)])
        };
        assert_eq!(figures(&plain), (Present, 0, 0, 0, 480));
    }

    #[test]
    fn overtime_counts_beyond_the_half_he_works() {
        // After the end (the pattern's default rule, waiting for a decision): two hours after 16:00.
        let plan = shift(8, 16);
        let (late, _) = Day::of(&plan, FIRST, &[(12, 0), (18, 0)]).judged();
        assert_eq!(
            (late.unapproved_overtime_minutes, late.overtime_minutes),
            (120, 0)
        );
        // Leaving when the leave begins is no overtime, and working on into the leave half is none either:
        // the day's end has not passed.
        let (on_time, _) = Day::of(&plan, SECOND, &[(8, 0), (12, 0)]).judged();
        assert_eq!(on_time.unapproved_overtime_minutes, 0);
        let (stayed, _) = Day::of(&plan, SECOND, &[(8, 0), (15, 0)]).judged();
        assert_eq!(stayed.unapproved_overtime_minutes, 0);
        // Beyond the target, accepted by the pattern: the target is the four hours that are left of the day.
        let mut target = shift(8, 16);
        target.overtime.mode = OvertimeMode::AfterTarget;
        target.overtime.needs_assignment = false;
        let (exact, _) = Day::of(&target, FIRST, &[(12, 0), (16, 0)]).judged();
        assert_eq!(exact.overtime_minutes, 0);
        let (more, _) = Day::of(&target, FIRST, &[(12, 0), (18, 0)]).judged();
        assert_eq!(more.overtime_minutes, 120);
        // Without the leave six hours are below the target of eight: no overtime.
        let plain = Day {
            half: None,
            ..Day::of(&target, FIRST, &[(12, 0), (18, 0)])
        };
        assert_eq!(plain.judged().0.overtime_minutes, 0);
    }

    #[test]
    fn a_short_absence_beside_the_half_is_counted_apart_from_the_leave() {
        let plan = shift(8, 16);
        let hour = [Away {
            from: at(12, 0),
            to: at(13, 0),
        }];
        // First half on leave, then an approved hour away: back at 13:00.
        let raw = Day::of(&plan, FIRST, &[(13, 0), (16, 0)]);
        let (without, _) = raw.judged();
        assert_eq!((without.late_minutes, without.excused_minutes), (60, 0));
        let (with, _) = Day { away: &hour, ..raw }.judged();
        // The hour is excused; the four hours of the leave are not "excused minutes" of a short absence.
        assert_eq!((with.late_minutes, with.excused_minutes), (0, 60));
        // Hours that reach into the leave half (rows of before the leave) still excuse only their own hour.
        let overlapping = [Away {
            from: at(11, 0),
            to: at(13, 0),
        }];
        let (with, _) = Day {
            away: &overlapping,
            ..Day::of(&plan, FIRST, &[(13, 0), (16, 0)])
        }
        .judged();
        assert_eq!((with.late_minutes, with.excused_minutes), (0, 60));
        // On a split day the worked period missed with an approved absence over all of it is excused, and
        // the period on leave is neither short nor excused.
        let split = with_periods(vec![period(8, 12, 0), period(16, 20, 0)]);
        let evening = [Away {
            from: at(16, 0),
            to: at(18, 0),
        }];
        let (came_late, _) = Day {
            away: &evening,
            ..Day::of(&split, FIRST, &[(18, 0), (20, 0)])
        }
        .judged();
        assert_eq!(
            (
                came_late.late_minutes,
                came_late.short_minutes,
                came_late.excused_minutes
            ),
            (0, 0, 120)
        );
    }

    #[test]
    fn a_holiday_stays_a_holiday_and_its_work_is_overtime() {
        let plan = shift(8, 16);
        let holiday = Day {
            holiday: true,
            ..Day::of(&plan, FIRST, &[(12, 0), (16, 0)])
        };
        let (result, absent) = holiday.judged();
        assert_eq!((result.status, absent), (Holiday, 0));
        assert_eq!(result.unapproved_overtime_minutes, 240);
        let idle = Day {
            holiday: true,
            ..Day::of(&plan, FIRST, &[])
        };
        assert_eq!(idle.judged().0.status, Holiday);
    }

    #[test]
    fn a_day_that_cannot_be_cut_in_halves_stays_a_leave_day() {
        let stored = half_of(&shift(8, 16), FIRST);
        let unjudged = |plan: &DayPlan, punches: &[(u32, u32)]| {
            let day = Day {
                plan,
                half: Some(stored),
                punches,
                away: &[],
                holiday: false,
            };
            let (result, absent) = day.judged();
            assert_eq!(result.status, OnLeave, "{plan:?}");
            // Nothing is raised and nothing is taken: no absence, no late, early or short minutes.
            assert_eq!(absent, 0);
            assert_eq!(
                (
                    result.late_minutes,
                    result.early_leave_minutes,
                    result.short_minutes
                ),
                (0, 0, 0)
            );
        };
        // The roster changed after the approval: another start, an evening shift, a longer day. He is not
        // judged against hours he never took leave from, whatever he punched.
        for changed in [shift(9, 17), shift(14, 22), shift(8, 18)] {
            unjudged(&changed, &[]);
            unjudged(&changed, &[(13, 0), (15, 0)]);
        }
        // A rest day, an hours-only pattern (S1 refuses a half there), three periods.
        unjudged(&DayPlan::rest(), &[]);
        let mut open = shift(8, 16);
        open.kind = PlanKind::Open(OpenRule {
            mode: OpenMode::Daily,
            required_minutes: 480,
            earliest: None,
        });
        unjudged(&open, &[]);
        unjudged(&open, &[(9, 0), (10, 0)]);
        let three = with_periods(vec![period(8, 10, 0), period(11, 13, 0), period(14, 16, 0)]);
        unjudged(&three, &[]);
    }

    #[test]
    fn the_guard_of_the_day_itself_keeps_a_half_on_such_a_day_a_leave_day() {
        // Whoever gives hours of a half to a day without fixed work hours gets a leave day, not a judged one.
        let hours = [Away {
            from: at(8, 0),
            to: at(12, 0),
        }];
        let mut open = shift(8, 16);
        open.kind = PlanKind::Open(OpenRule {
            mode: OpenMode::Daily,
            required_minutes: 480,
            earliest: None,
        });
        for plan in [Some(&open), Some(&DayPlan::rest()), None] {
            let result = compute_day(&DayFacts {
                date: date(),
                employed: true,
                holiday: false,
                leave: false,
                exempt: false,
                plan,
                punches: &[],
                correction: None,
                away: &[],
                whole_day_away: false,
                leave_half: &hours,
                accepted: &[],
            });
            assert_eq!(result.status, OnLeave, "{plan:?}");
        }
    }

    #[test]
    fn a_forgotten_check_out_is_counted_until_the_leave_begins() {
        // The pattern counts a day without a check-out until its end.
        let mut plan = shift(8, 16);
        plan.tolerance.missing_out = MissingOutRule::UntilEnd;
        plan.overtime.mode = OvertimeMode::AfterTarget;
        plan.overtime.needs_assignment = false;
        let (result, _) = Day::of(&plan, SECOND, &[(8, 0)]).judged();
        // Until 12:00, where his day ended: four hours, and no overtime from hours he was on leave.
        assert_eq!(result.check_out, Some(at(12, 0)));
        assert_eq!(
            (
                result.worked_minutes,
                result.overtime_minutes,
                result.early_leave_minutes
            ),
            (240, 0, 0)
        );
    }

    #[test]
    fn the_punch_windows_move_with_the_leave_half() {
        // Check-in closes 60 minutes after the start, check-out opens 60 minutes before the end.
        let mut plan = shift(8, 16);
        plan.tolerance.check_in_closes_after = Some(60);
        plan.tolerance.check_out_opens_before = Some(60);
        // Back at 12:00 after the first half: a check-in, although the plain window closed at 09:00.
        assert_eq!(
            figures(&Day::of(&plan, FIRST, &[(12, 0), (16, 0)])),
            (Present, 0, 0, 0, 240)
        );
        // Leaving at 12:00 before the second half: a check-out, although the plain window opens at 15:00.
        assert_eq!(
            figures(&Day::of(&plan, SECOND, &[(8, 0), (12, 0)])),
            (Present, 0, 0, 0, 240)
        );
        // Without the leave the punch at 12:00 is between the windows: it is no check-in.
        let plain = Day {
            half: None,
            ..Day::of(&plan, FIRST, &[(12, 0), (16, 0)])
        };
        let (plain, _) = plain.judged();
        assert_eq!((plain.check_in, plain.missing_punch), (None, true));
        let (judged, _) = Day::of(&plan, FIRST, &[(12, 0), (16, 0)]).judged();
        assert_eq!(
            (judged.check_in, judged.missing_punch),
            (Some(at(12, 0)), false)
        );
    }
}
