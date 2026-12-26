//! The conflict check of a roster before it is published (card T-0262 S1): the schedule of each
//! affected employee as if the drafts were published, read across days, in his own work location's
//! time zone (`zones::LocationZones`).
//!
//! | Code | Kind | Source |
//! |------|------|--------|
//! | `WEEKLY_HOURS_OVER_LEGAL` | legal: blocks publish | Labor Law Art. 98 (R-WH-01: 48 h a week; R-WH-02: 36 h in a Ramadan week for those with reduced hours); days on approved leave or public holidays are not worked and do not count |
//! | `SHORT_DAILY_REST` | warning | Art. 101 (R-WH-05) caps the time at work at 12 h a day; the law names no rest between two shifts, so less than the other 12 h is a warning only |
//! | `OVERLAPPING_SHIFTS` | warning | a shift starts before the one of an earlier day ends (an overnight shift) |
//! | `SHIFT_ON_LEAVE` | warning | a work day on an approved leave day (the leave wins on the day) |
//!
//! Legal conflicts block publishing unless the publisher records an approved exception (the law
//! allows some: Arts. 99, 100, 106, 108, which the system cannot see — spec ux/07 D7) with a reason.
//! The arithmetic is pure: [`conflicts_of`] takes one person's day plans.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use kernel::CivilDate;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::compute::{DayPlan, OpenMode, PlanKind};

/// Art. 98 (R-WH-01): at most 48 hours of actual work a week.
pub const LEGAL_WEEKLY_MINUTES: i64 = 48 * 60;
/// Art. 98 (R-WH-02): at most 36 hours a week in Ramadan, for those with reduced hours.
pub const LEGAL_RAMADAN_WEEKLY_MINUTES: i64 = 36 * 60;
/// Art. 101 (R-WH-05): at most 12 hours at the place of work a day; the rest of the day (12 hours)
/// is the shortest rest between two shifts that raises no warning. The law itself names no rest
/// between shifts: this is a warning, never a block.
pub const DAILY_REST_MINUTES: i64 = 24 * 60 - 12 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RosterConflictCode {
    /// A shift starts before the shift of an earlier day ends.
    OverlappingShifts,
    /// Less than 12 hours between the end of one shift and the start of the next.
    ShortDailyRest,
    /// More than the legal hours of the week (Art. 98).
    WeeklyHoursOverLegal,
    /// A work day on an approved leave day.
    ShiftOnLeave,
}

impl RosterConflictCode {
    /// The Labor Law article a legal conflict breaks; `None` for a warning.
    pub const fn law_article(self) -> Option<i32> {
        match self {
            RosterConflictCode::WeeklyHoursOverLegal => Some(98),
            _ => None,
        }
    }

    /// The code in an error detail.
    pub const fn as_str(self) -> &'static str {
        match self {
            RosterConflictCode::OverlappingShifts => "OVERLAPPING_SHIFTS",
            RosterConflictCode::ShortDailyRest => "SHORT_DAILY_REST",
            RosterConflictCode::WeeklyHoursOverLegal => "WEEKLY_HOURS_OVER_LEGAL",
            RosterConflictCode::ShiftOnLeave => "SHIFT_ON_LEAVE",
        }
    }
}

/// One conflict of the schedule of one employee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterConflict {
    pub employee_id: Uuid,
    /// The day of the later shift; for weekly hours the first day of the week inside the range.
    pub date: CivilDate,
    pub code: RosterConflictCode,
    /// True: breaks the law and blocks publishing unless an approved exception is recorded.
    pub blocking: bool,
    /// The Saudi Labor Law article of a legal conflict; null for a warning.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub law_article: Option<i32>,
    /// The measured minutes: the week's hours, the rest, or the overlap; null for a leave day.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub minutes: Option<i64>,
    /// The limit the minutes are measured against; null for an overlap or a leave day.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub limit_minutes: Option<i64>,
}

/// One date of one person: his plan as if the drafts were published (read at his zone's offset).
#[derive(Debug, Clone)]
pub(crate) struct PlannedDay {
    pub date: NaiveDate,
    pub plan: Option<DayPlan>,
    /// Ramadan reduced hours apply on the date.
    pub ramadan: bool,
    pub on_leave: bool,
    /// A public holiday.
    pub holiday: bool,
}

impl PlannedDay {
    fn work(&self) -> Option<&DayPlan> {
        self.plan.as_ref().filter(|plan| plan.work_day)
    }

    /// A work day that is really worked: not on approved leave, not a public holiday (q730-1).
    fn worked(&self) -> Option<&DayPlan> {
        self.work().filter(|_| !self.on_leave && !self.holiday)
    }

    /// First start and last end of a FIXED day that is worked.
    fn span(&self) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
        let plan = self.worked()?;
        let PlanKind::Fixed(periods) = &plan.kind else {
            return None;
        };
        let start = periods.first()?.bounds_at(self.date, plan.offset).0;
        let end = periods
            .iter()
            .map(|p| p.bounds_at(self.date, plan.offset).1)
            .max()?;
        Some((start, end))
    }
}

/// The first day of the week of `date` (`week_start`: 1 = Monday … 7 = Sunday).
pub(crate) fn week_of(date: NaiveDate, week_start: u8) -> NaiveDate {
    crate::overtime_request::week_of(date, week_start)
}

/// The dates whose plans [`conflicts_of`] needs for `from..=to`: whole weeks, and the day before.
pub(crate) fn needed_range(
    from: NaiveDate,
    to: NaiveDate,
    week_start: u8,
) -> (NaiveDate, NaiveDate) {
    let first = week_of(from, week_start).min(from - Duration::days(1));
    let last = week_of(to, week_start) + Duration::days(6);
    (first, last)
}

/// The conflicts of one employee whose day lies in `from..=to`. `days` are consecutive dates in
/// order and cover [`needed_range`].
pub(crate) fn conflicts_of(
    employee: Uuid,
    days: &[PlannedDay],
    from: NaiveDate,
    to: NaiveDate,
    week_start: u8,
) -> Vec<RosterConflict> {
    let in_range = |date: NaiveDate| (from..=to).contains(&date);
    let conflict = |date: NaiveDate,
                    code: RosterConflictCode,
                    minutes: Option<i64>,
                    limit: Option<i64>| RosterConflict {
        employee_id: employee,
        date: CivilDate::from_naive(date),
        code,
        blocking: code.law_article().is_some(),
        law_article: code.law_article(),
        minutes,
        limit_minutes: limit,
    };
    let mut out = Vec::new();
    // Across days: overlap and rest against the latest end of the earlier work days.
    let mut latest_end: Option<DateTime<Utc>> = None;
    for day in days {
        let Some((start, end)) = day.span() else {
            continue;
        };
        if let Some(before) = latest_end
            && in_range(day.date)
        {
            let gap = (start - before).num_minutes();
            if gap < 0 {
                out.push(conflict(
                    day.date,
                    RosterConflictCode::OverlappingShifts,
                    Some(-gap),
                    None,
                ));
            } else if gap < DAILY_REST_MINUTES {
                out.push(conflict(
                    day.date,
                    RosterConflictCode::ShortDailyRest,
                    Some(gap),
                    Some(DAILY_REST_MINUTES),
                ));
            }
        }
        latest_end = Some(latest_end.map_or(end, |before| before.max(end)));
    }
    for day in days {
        if day.on_leave && day.work().is_some() && in_range(day.date) {
            out.push(conflict(
                day.date,
                RosterConflictCode::ShiftOnLeave,
                None,
                None,
            ));
        }
    }
    // Weekly hours, whole weeks that start inside the range or hold its first day.
    let mut week = week_of(from, week_start);
    while week <= to {
        let of_week: Vec<&PlannedDay> = days
            .iter()
            .filter(|d| (week..week + Duration::days(7)).contains(&d.date))
            .collect();
        let mut minutes = 0;
        let mut open_weekly = 0;
        for day in &of_week {
            let Some(plan) = day.worked() else {
                continue;
            };
            minutes += plan.target_minutes();
            if let PlanKind::Open(open) = &plan.kind
                && open.mode == OpenMode::Weekly
            {
                open_weekly = open_weekly.max(open.required_minutes);
            }
        }
        minutes += open_weekly;
        let ramadan_week = of_week.len() == 7 && of_week.iter().all(|d| d.ramadan);
        let limit = if ramadan_week {
            LEGAL_RAMADAN_WEEKLY_MINUTES
        } else {
            LEGAL_WEEKLY_MINUTES
        };
        if minutes > limit {
            out.push(conflict(
                week.max(from),
                RosterConflictCode::WeeklyHoursOverLegal,
                Some(minutes),
                Some(limit),
            ));
        }
        week += Duration::days(7);
    }
    out.sort_by_key(|c| (c.date, c.code.as_str()));
    out
}

#[cfg(test)]
mod tests {
    use chrono::NaiveTime;

    use super::*;
    use crate::compute::{OpenRule, PeriodRule};

    const SUNDAY: u8 = 7;

    fn ymd(d: u32) -> NaiveDate {
        // December 2026: Sunday 6, 13, 20.
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    fn hm(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    fn fixed(periods: &[(u32, u32, i64)]) -> DayPlan {
        DayPlan {
            work_day: true,
            kind: PlanKind::Fixed(
                periods
                    .iter()
                    .map(|(start, end, unpaid)| PeriodRule {
                        start: hm(*start, 0),
                        end: hm(*end, 0),
                        unpaid_break_minutes: *unpaid,
                    })
                    .collect(),
            ),
            ..DayPlan::rest()
        }
    }

    /// Days 5..=26 Dec: `plan(date)` for each.
    fn days(plan: impl Fn(NaiveDate) -> Option<DayPlan>) -> Vec<PlannedDay> {
        (5..=26)
            .map(|d| PlannedDay {
                date: ymd(d),
                plan: plan(ymd(d)),
                ramadan: false,
                on_leave: false,
                holiday: false,
            })
            .collect()
    }

    fn office(date: NaiveDate) -> Option<DayPlan> {
        // 08:00-16:00 with one unpaid hour, Sunday to Thursday: 35 h a week.
        let weekday = date.format("%u").to_string();
        Some(if matches!(weekday.as_str(), "5" | "6") {
            DayPlan::rest()
        } else {
            fixed(&[(8, 16, 60)])
        })
    }

    fn codes(found: &[RosterConflict]) -> Vec<(u32, RosterConflictCode)> {
        use chrono::Datelike;
        found
            .iter()
            .map(|c| (c.date.as_naive().day(), c.code))
            .collect()
    }

    #[test]
    fn a_plain_office_week_has_no_conflict() {
        let found = conflicts_of(Uuid::nil(), &days(office), ymd(6), ymd(19), SUNDAY);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn an_overnight_shift_into_a_morning_shift_overlaps() {
        // Tue 8 off; Wed 9: 22:00-06:00; Thu 10: 05:00-13:00 (starts an hour before the night ends).
        let plans = days(|date| match date {
            d if d == ymd(8) => Some(DayPlan::rest()),
            d if d == ymd(9) => Some(fixed(&[(22, 6, 0)])),
            d if d == ymd(10) => Some(fixed(&[(5, 13, 0)])),
            d => office(d),
        });
        let found = conflicts_of(Uuid::nil(), &plans, ymd(6), ymd(19), SUNDAY);
        assert_eq!(
            codes(&found),
            vec![(10, RosterConflictCode::OverlappingShifts)]
        );
        assert_eq!(found[0].minutes, Some(60));
        assert!(!found[0].blocking);
        assert_eq!(found[0].law_article, None);
    }

    #[test]
    fn less_than_twelve_hours_between_shifts_warns() {
        // Mon 7: 14:00-23:00; Tue 8: 08:00-16:00 -> 9 hours of rest.
        let plans = days(|date| match date {
            d if d == ymd(7) => Some(fixed(&[(14, 23, 60)])),
            d => office(d),
        });
        let found = conflicts_of(Uuid::nil(), &plans, ymd(6), ymd(19), SUNDAY);
        assert_eq!(codes(&found), vec![(8, RosterConflictCode::ShortDailyRest)]);
        assert_eq!(found[0].minutes, Some(9 * 60));
        assert_eq!(found[0].limit_minutes, Some(DAILY_REST_MINUTES));
        assert!(!found[0].blocking);
        // Exactly 12 hours is enough.
        let plans = days(|date| match date {
            d if d == ymd(7) => Some(fixed(&[(10, 20, 60)])),
            d => office(d),
        });
        assert!(conflicts_of(Uuid::nil(), &plans, ymd(6), ymd(19), SUNDAY).is_empty());
    }

    #[test]
    fn more_than_48_hours_in_a_week_blocks_with_the_article() {
        // Sun 13 to Thu 17: 10 net hours a day = 50 h.
        let plans = days(|date| match office(date) {
            Some(plan) if plan.work_day && (ymd(13)..=ymd(17)).contains(&date) => {
                Some(fixed(&[(7, 17, 0)]))
            }
            other => other,
        });
        let found = conflicts_of(Uuid::nil(), &plans, ymd(6), ymd(19), SUNDAY);
        assert_eq!(
            codes(&found),
            vec![(13, RosterConflictCode::WeeklyHoursOverLegal)]
        );
        let weekly = &found[0];
        assert!(weekly.blocking);
        assert_eq!(weekly.law_article, Some(98));
        assert_eq!(weekly.minutes, Some(50 * 60));
        assert_eq!(weekly.limit_minutes, Some(LEGAL_WEEKLY_MINUTES));
        // 48 hours exactly is lawful.
        let plans = days(|date| match office(date) {
            Some(plan) if plan.work_day && (ymd(13)..=ymd(16)).contains(&date) => {
                Some(fixed(&[(6, 18, 0)]))
            }
            Some(plan) if plan.work_day && date == ymd(17) => None,
            other => other,
        });
        assert!(
            conflicts_of(Uuid::nil(), &plans, ymd(6), ymd(19), SUNDAY)
                .iter()
                .all(|c| c.code != RosterConflictCode::WeeklyHoursOverLegal)
        );
    }

    #[test]
    fn a_week_partly_before_the_range_is_judged_whole() {
        // Range starts Wed 16; the 50-hour week starts Sun 13: reported on the 16th.
        let plans = days(|date| match office(date) {
            Some(plan) if plan.work_day && (ymd(13)..=ymd(17)).contains(&date) => {
                Some(fixed(&[(7, 17, 0)]))
            }
            other => other,
        });
        let found = conflicts_of(Uuid::nil(), &plans, ymd(16), ymd(19), SUNDAY);
        assert_eq!(
            codes(&found),
            vec![(16, RosterConflictCode::WeeklyHoursOverLegal)]
        );
        assert_eq!(needed_range(ymd(16), ymd(19), SUNDAY), (ymd(13), ymd(19)));
        assert_eq!(needed_range(ymd(13), ymd(13), SUNDAY), (ymd(12), ymd(19)));
    }

    #[test]
    fn a_ramadan_week_has_the_36_hour_limit() {
        // 8 net hours, five days = 40 h: lawful, but not in a full Ramadan week.
        let plans: Vec<PlannedDay> = days(|date| match office(date) {
            Some(plan) if plan.work_day => Some(fixed(&[(8, 16, 0)])),
            other => other,
        })
        .into_iter()
        .map(|mut day| {
            day.ramadan = (ymd(13)..=ymd(19)).contains(&day.date);
            day
        })
        .collect();
        let found = conflicts_of(Uuid::nil(), &plans, ymd(6), ymd(19), SUNDAY);
        assert_eq!(
            codes(&found),
            vec![(13, RosterConflictCode::WeeklyHoursOverLegal)]
        );
        assert_eq!(found[0].limit_minutes, Some(LEGAL_RAMADAN_WEEKLY_MINUTES));
    }

    #[test]
    fn open_weekly_hours_count_once_a_week() {
        let open = |required| DayPlan {
            work_day: true,
            kind: PlanKind::Open(OpenRule {
                mode: OpenMode::Weekly,
                required_minutes: required,
                earliest: None,
            }),
            ..DayPlan::rest()
        };
        let lawful = days(|_| Some(open(40 * 60)));
        assert!(conflicts_of(Uuid::nil(), &lawful, ymd(6), ymd(12), SUNDAY).is_empty());
        let over = days(|_| Some(open(50 * 60)));
        let found = conflicts_of(Uuid::nil(), &over, ymd(6), ymd(12), SUNDAY);
        assert_eq!(
            codes(&found),
            vec![(6, RosterConflictCode::WeeklyHoursOverLegal)]
        );
    }

    #[test]
    fn a_work_day_on_approved_leave_warns_a_rest_day_does_not() {
        let plans: Vec<PlannedDay> = days(office)
            .into_iter()
            .map(|mut day| {
                // Thu 10 (work) and Fri 11 (rest) are leave days.
                day.on_leave = day.date == ymd(10) || day.date == ymd(11);
                day
            })
            .collect();
        let found = conflicts_of(Uuid::nil(), &plans, ymd(6), ymd(19), SUNDAY);
        assert_eq!(codes(&found), vec![(10, RosterConflictCode::ShiftOnLeave)]);
        assert!(!found[0].blocking);
    }

    #[test]
    fn leave_and_holidays_are_not_worked_hours() {
        // 10 h a day, Sun 13 to Thu 17 = 50 h; Tue 15 is leave and Wed 16 a holiday: 30 h worked.
        let plans: Vec<PlannedDay> = days(|date| match office(date) {
            Some(plan) if plan.work_day && (ymd(13)..=ymd(17)).contains(&date) => {
                Some(fixed(&[(7, 17, 0)]))
            }
            other => other,
        })
        .into_iter()
        .map(|mut day| {
            day.on_leave = day.date == ymd(15);
            day.holiday = day.date == ymd(16);
            day
        })
        .collect();
        let found = conflicts_of(Uuid::nil(), &plans, ymd(6), ymd(19), SUNDAY);
        assert_eq!(codes(&found), vec![(15, RosterConflictCode::ShiftOnLeave)]);
    }

    #[test]
    fn conflicts_outside_the_range_are_left_out() {
        // The short rest falls on Tue 8; the range starts Wed 9.
        let plans = days(|date| match date {
            d if d == ymd(7) => Some(fixed(&[(14, 23, 60)])),
            d => office(d),
        });
        assert!(conflicts_of(Uuid::nil(), &plans, ymd(9), ymd(19), SUNDAY).is_empty());
    }
}
