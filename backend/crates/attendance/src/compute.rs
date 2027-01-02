//! The pure attendance arithmetic (no I/O, unit-tested). Card T-0120 decisions, extended by T-0144:
//! - Times of day are local Saudi time, UTC+03:00 all year (no daylight saving) — T-0120 D2;
//! - a day's punches are those inside its WINDOW: `check_in_opens_before` before the first period
//!   start to `check_out_closes_after` after the last period end (never more than 20 hours after the
//!   first start, so two days never share a punch). An OPEN day uses 24 hours from its earliest time
//!   (default midnight); a day without a schedule uses the local calendar day;
//! - a FIXED day with several periods splits its window at the middle of each gap between periods,
//!   so every punch belongs to exactly one period (several periods never count a minute twice);
//! - per period: check-in = the first IN punch, check-out = the last OUT punch after it; a device
//!   that labels every punch the same way still gives first / last when the period has two or more;
//!   a first punch later than `check_in_closes_after` after the start is no check-in (the period is
//!   missed unless corrected; NULL = no cut-off, the T-0120 rule);
//! - late = minutes after the period start: beyond the late grace counted IN FULL (PERIOD_START,
//!   the T-0120 rule) or only beyond it (AFTER_GRACE); early leave = minutes before the period end
//!   beyond the early-leave grace, in full — T-0120 D4, T-0144 D3;
//! - hours of an approved short absence ([`Away`], T-0207) are taken out first: the minutes he was late
//!   or left early outside them are judged with the same grace, a check-in is not too late when the
//!   absence reached up to it, and missing hours shrink by the hours he was really away;
//! - an approved short absence for the WHOLE day ([`DayFacts::whole_day_away`], T-0237): a day without a punch is
//!   still ABSENT, and excused ([`DayResult::absence_excused`]): nothing is deducted and nobody has to answer it;
//! - the hours of a half-day leave ([`DayFacts::leave_half`], T-0253 S2) are taken out the same way and by the
//!   same code: the day is judged on its other half only. What the leave covers is never counted as excused by a
//!   short absence, the half takes its share of the scheduled minutes and of the unpaid break, and a half that
//!   runs to the end of a flexible day moves with that end;
//! - unpaid breaks are not work time (R-WH-06); a period without a check-out is INCOMPLETE
//!   (missing punch, no worked minutes) or counted UNTIL_END;
//! - OPEN: no lateness; DAILY = missing minutes against the required hours (`short_minutes`);
//!   WEEKLY = judged per week by the report (a day without punches is not an absence);
//! - overtime (minutes only; pay is payroll's, T-0149/T-0150): after the last period end (AFTER_END)
//!   or beyond the required / scheduled minutes (AFTER_TARGET), at least `ot_min_minutes`; every
//!   worked minute on a rest day or public holiday (R-OT-04). With `ot_needs_assignment` the minutes
//!   are UNAPPROVED (HR review, never paid automatically, R-OT-06);
//! - status, first match wins: NOT_EMPLOYED, HOLIDAY, ON_LEAVE, NOT_SCHEDULED (no schedule, punch
//!   exempt, or an OPEN-weekly day without punches), WEEKEND (not a work day / rest day), ABSENT (no
//!   punch in any period), PRESENT.

use std::borrow::Cow;
use std::collections::BTreeMap;

use chrono::{
    DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveTime, Offset, TimeZone, Utc,
};
use serde::{Deserialize, Serialize};

/// Saudi Arabia: UTC+03:00, no daylight saving.
pub const SAUDI_OFFSET_SECONDS: i32 = 3 * 3600;
/// T-0120: punches up to this long before the shift start belong to the day.
pub const WINDOW_BEFORE_HOURS: i64 = 4;
/// T-0120: punches up to this long after the shift end belong to the day …
pub const WINDOW_AFTER_HOURS: i64 = 8;
/// … but never later than this after the first start.
pub const WINDOW_MAX_HOURS: i64 = 20;
/// Ramadan reduced hours: at most 6 a day (R-WH-02).
pub const RAMADAN_DAILY_MINUTES: i64 = 360;

pub fn saudi() -> FixedOffset {
    FixedOffset::east_opt(SAUDI_OFFSET_SECONDS).unwrap_or_else(|| Utc.fix())
}

/// The instant of a local Saudi date and time.
pub fn local_instant(date: NaiveDate, time: NaiveTime) -> DateTime<Utc> {
    local_instant_at(saudi(), date, time)
}

/// The instant of a local date and time at `offset` (the day's offset of a work location's time
/// zone, T-0249 S2; [`saudi`] for everybody else).
pub fn local_instant_at(offset: FixedOffset, date: NaiveDate, time: NaiveTime) -> DateTime<Utc> {
    let local = date.and_time(time);
    match offset.from_local_datetime(&local).single() {
        Some(instant) => instant.with_timezone(&Utc),
        None => Utc.from_utc_datetime(&local),
    }
}

/// The UTC offset of `zone` on `date`, read at local noon: one offset for the whole day, so that a
/// day that changes its clock (daylight saving) keeps one border at each end (T-0249 S2).
pub fn zone_offset(zone: &jiff::tz::TimeZone, date: NaiveDate) -> FixedOffset {
    let noon = i16::try_from(date.year()).ok().and_then(|year| {
        let month = i8::try_from(date.month()).ok()?;
        let day = i8::try_from(date.day()).ok()?;
        jiff::civil::Date::new(year, month, day)
            .ok()?
            .at(12, 0, 0, 0)
            .to_zoned(zone.clone())
            .ok()
    });
    noon.and_then(|zoned| FixedOffset::east_opt(zoned.offset().seconds()))
        .unwrap_or_else(saudi)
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

/// FIXED = clock-time periods; OPEN = hours only (no lateness, only missing hours).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PatternKind {
    Fixed,
    Open,
}

impl PatternKind {
    pub const fn db_value(self) -> &'static str {
        match self {
            PatternKind::Fixed => "FIXED",
            PatternKind::Open => "OPEN",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "FIXED" => Some(PatternKind::Fixed),
            "OPEN" => Some(PatternKind::Open),
            _ => None,
        }
    }
}

/// Beyond the grace, PERIOD_START counts every minute from the period start (the old rule);
/// AFTER_GRACE counts only the minutes beyond the grace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LateCountsFrom {
    PeriodStart,
    AfterGrace,
}

impl LateCountsFrom {
    pub const fn db_value(self) -> &'static str {
        match self {
            LateCountsFrom::PeriodStart => "PERIOD_START",
            LateCountsFrom::AfterGrace => "AFTER_GRACE",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "PERIOD_START" => Some(LateCountsFrom::PeriodStart),
            "AFTER_GRACE" => Some(LateCountsFrom::AfterGrace),
            _ => None,
        }
    }
}

/// A day without a check-out is INCOMPLETE (needs a correction, no silent pay) or counted UNTIL_END
/// of the period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MissingOutRule {
    Incomplete,
    UntilEnd,
}

impl MissingOutRule {
    pub const fn db_value(self) -> &'static str {
        match self {
            MissingOutRule::Incomplete => "INCOMPLETE",
            MissingOutRule::UntilEnd => "UNTIL_END",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "INCOMPLETE" => Some(MissingOutRule::Incomplete),
            "UNTIL_END" => Some(MissingOutRule::UntilEnd),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OpenMode {
    Daily,
    Weekly,
}

impl OpenMode {
    pub const fn db_value(self) -> &'static str {
        match self {
            OpenMode::Daily => "DAILY",
            OpenMode::Weekly => "WEEKLY",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "DAILY" => Some(OpenMode::Daily),
            "WEEKLY" => Some(OpenMode::Weekly),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OvertimeMode {
    None,
    AfterEnd,
    AfterTarget,
}

impl OvertimeMode {
    pub const fn db_value(self) -> &'static str {
        match self {
            OvertimeMode::None => "NONE",
            OvertimeMode::AfterEnd => "AFTER_END",
            OvertimeMode::AfterTarget => "AFTER_TARGET",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "NONE" => Some(OvertimeMode::None),
            "AFTER_END" => Some(OvertimeMode::AfterEnd),
            "AFTER_TARGET" => Some(OvertimeMode::AfterTarget),
            _ => None,
        }
    }
}

const MINUTES_PER_DAY: i32 = 24 * 60;

/// Why a day has no two halves (T-0253).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoHalves {
    /// A rest day, or a day without a period.
    NoShift,
    /// An open pattern: hours to work, no start and end.
    NoFixedTimes,
    /// Three work periods: two breaks, so no single place to cut.
    TooManyPeriods,
}

/// One work period of a weekday (local time; `end <= start` = it ends the next day).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeriodRule {
    pub start: NaiveTime,
    pub end: NaiveTime,
    pub unpaid_break_minutes: i64,
}

impl PeriodRule {
    pub fn ends_next_day(&self) -> bool {
        self.end <= self.start
    }

    /// Start and end of the period on `date`, Saudi time.
    pub fn bounds(&self, date: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
        self.bounds_at(date, saudi())
    }

    /// Start and end of the period on `date`, its times read at `offset`.
    pub fn bounds_at(
        &self,
        date: NaiveDate,
        offset: FixedOffset,
    ) -> (DateTime<Utc>, DateTime<Utc>) {
        let start = local_instant_at(offset, date, self.start);
        let end_date = if self.ends_next_day() {
            date.succ_opt().unwrap_or(date)
        } else {
            date
        };
        (start, local_instant_at(offset, end_date, self.end))
    }

    /// The period as minutes from the midnight of its day: (start, end), the end after the start (a period
    /// that ends at or before its start time ends on the next day).
    pub fn minute_span(&self) -> (i32, i32) {
        let minutes = |time: NaiveTime| {
            i32::try_from(chrono::Timelike::num_seconds_from_midnight(&time) / 60).unwrap_or(0)
        };
        let start = minutes(self.start);
        let mut length = (minutes(self.end) - start).rem_euclid(MINUTES_PER_DAY);
        if length == 0 {
            length = MINUTES_PER_DAY;
        }
        (start, start + length)
    }

    /// Length minus the unpaid break.
    pub fn net_minutes(&self) -> i64 {
        let span = (self.end - self.start).num_minutes();
        let span = if span <= 0 { span + 24 * 60 } else { span };
        (span - self.unpaid_break_minutes).max(0)
    }
}

/// How punches are judged against a FIXED period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tolerance {
    pub late_grace_minutes: i64,
    pub early_leave_grace_minutes: i64,
    pub late_counts_from: LateCountsFrom,
    pub check_in_opens_before: i64,
    /// `None` = no cut-off (T-0120).
    pub check_in_closes_after: Option<i64>,
    pub check_out_closes_after: i64,
    pub missing_out: MissingOutRule,
    /// T-0255: the minutes the start may move later; the end moves with it (make-up time), so the
    /// required hours stay the same. 0 = a fixed start. Read only on a day with ONE period
    /// ([`DayPlan::flexible_minutes`]).
    pub flexible_start_minutes: i64,
    /// T-0255: minutes before a period end from which a punch can be its check-out. `None` = no
    /// limit (every pattern before T-0255).
    pub check_out_opens_before: Option<i64>,
}

impl Tolerance {
    /// The T-0120 rule: one grace for both sides, 4 h / 8 h window, no cut-off.
    pub fn legacy(grace_minutes: i64) -> Self {
        Tolerance {
            late_grace_minutes: grace_minutes,
            early_leave_grace_minutes: grace_minutes,
            late_counts_from: LateCountsFrom::PeriodStart,
            check_in_opens_before: WINDOW_BEFORE_HOURS * 60,
            check_in_closes_after: None,
            check_out_closes_after: WINDOW_AFTER_HOURS * 60,
            missing_out: MissingOutRule::Incomplete,
            flexible_start_minutes: 0,
            check_out_opens_before: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OvertimeRule {
    pub mode: OvertimeMode,
    pub min_minutes: i64,
    pub needs_assignment: bool,
    pub daily_cap_minutes: i64,
}

impl Default for OvertimeRule {
    fn default() -> Self {
        OvertimeRule {
            mode: OvertimeMode::AfterEnd,
            min_minutes: 30,
            needs_assignment: true,
            daily_cap_minutes: 600,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenRule {
    pub mode: OpenMode,
    /// Per working day (DAILY) or per week (WEEKLY).
    pub required_minutes: i64,
    /// The day's punches count from this local time (default midnight).
    pub earliest: Option<NaiveTime>,
}

/// A pattern as the arithmetic needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShiftRule {
    pub kind: PatternKind,
    /// ISO weekdays with work.
    pub work_days: Vec<u8>,
    /// FIXED: periods per ISO weekday, in start order.
    pub periods: BTreeMap<u8, Vec<PeriodRule>>,
    /// FIXED: the Ramadan grid (empty = none).
    pub ramadan_periods: BTreeMap<u8, Vec<PeriodRule>>,
    pub tolerance: Tolerance,
    pub overtime: OvertimeRule,
    pub open: Option<OpenRule>,
}

impl ShiftRule {
    /// A T-0120 shift: one window on every work day, the old tolerance, overtime counted as
    /// unapproved minutes only.
    pub fn single(
        start: NaiveTime,
        end: NaiveTime,
        grace_minutes: i64,
        work_days: Vec<u8>,
    ) -> Self {
        let period = PeriodRule {
            start,
            end,
            unpaid_break_minutes: 0,
        };
        ShiftRule {
            kind: PatternKind::Fixed,
            periods: work_days.iter().map(|d| (*d, vec![period])).collect(),
            work_days,
            ramadan_periods: BTreeMap::new(),
            tolerance: Tolerance::legacy(grace_minutes),
            overtime: OvertimeRule::default(),
            open: None,
        }
    }

    pub fn works_on(&self, date: NaiveDate) -> bool {
        self.work_days.contains(&iso_weekday(date))
    }

    /// The plan of `date` (Ramadan grid when `ramadan` and the pattern has one).
    pub fn plan(&self, date: NaiveDate, ramadan: bool) -> DayPlan {
        let weekday = iso_weekday(date);
        let work_day = self.works_on(date);
        let kind = match (self.kind, self.open) {
            (PatternKind::Open, Some(open)) => {
                let mut open = open;
                if ramadan && open.mode == OpenMode::Daily {
                    open.required_minutes = open.required_minutes.min(RAMADAN_DAILY_MINUTES);
                }
                PlanKind::Open(open)
            }
            _ => {
                let grid = if ramadan && !self.ramadan_periods.is_empty() {
                    &self.ramadan_periods
                } else {
                    &self.periods
                };
                let mut periods = grid.get(&weekday).cloned().unwrap_or_default();
                periods.sort_by_key(|p| p.start);
                PlanKind::Fixed(periods)
            }
        };
        let work_day = work_day
            && match &kind {
                PlanKind::Fixed(periods) => !periods.is_empty(),
                PlanKind::Open(_) => true,
            };
        DayPlan {
            work_day,
            kind,
            reference: self.reference_periods(),
            tolerance: self.tolerance,
            overtime: self.overtime,
            offset: saudi(),
        }
    }

    /// The periods of the first work day: the punch window of a rest day (as in T-0120, where every
    /// day used the shift's one window).
    fn reference_periods(&self) -> Vec<PeriodRule> {
        let mut periods = self
            .work_days
            .iter()
            .find_map(|day| self.periods.get(day).filter(|p| !p.is_empty()))
            .cloned()
            .unwrap_or_default();
        periods.sort_by_key(|p| p.start);
        periods
    }

    /// Scheduled start and end of `date` (first period start, last period end).
    pub fn bounds(&self, date: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
        let plan = self.plan(date, false);
        plan.bounds(date).unwrap_or_else(|| {
            let start = local_instant_at(plan.offset, date, NaiveTime::MIN);
            (start, start + Duration::days(1))
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanKind {
    /// Periods in start order (may be empty on a rest day).
    Fixed(Vec<PeriodRule>),
    Open(OpenRule),
}

/// One person's schedule of one date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayPlan {
    /// False: a rest day of the pattern, or a temporary rest day.
    pub work_day: bool,
    pub kind: PlanKind,
    /// FIXED rest day: the pattern's usual periods, for the punch window only.
    pub reference: Vec<PeriodRule>,
    pub tolerance: Tolerance,
    pub overtime: OvertimeRule,
    /// The UTC offset the plan's local times are read at: Saudi time, or the day's offset of the
    /// employee's work location time zone (T-0249 S2, [`DayPlan::at_offset`]).
    pub offset: FixedOffset,
}

impl DayPlan {
    /// A temporary rest day.
    pub fn rest() -> Self {
        DayPlan {
            work_day: false,
            kind: PlanKind::Fixed(Vec::new()),
            reference: Vec::new(),
            tolerance: Tolerance::legacy(0),
            overtime: OvertimeRule::default(),
            offset: saudi(),
        }
    }

    /// The same plan with its local times read at `offset`.
    pub fn at_offset(self, offset: FixedOffset) -> Self {
        DayPlan { offset, ..self }
    }

    /// Scheduled start and end of `date`; none for an OPEN pattern.
    pub(crate) fn bounds(&self, date: NaiveDate) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
        match &self.kind {
            PlanKind::Fixed(periods) => {
                let periods = if periods.is_empty() {
                    &self.reference
                } else {
                    periods
                };
                let first = periods.first()?.bounds_at(date, self.offset).0;
                let last = periods
                    .iter()
                    .map(|p| p.bounds_at(date, self.offset).1)
                    .max()?;
                Some((first, last))
            }
            PlanKind::Open(_) => None,
        }
    }

    /// T-0253: the two halves of this work day, each as (start, end) in minutes from the midnight that starts
    /// the date; an end, and the second half of a night shift, may lie on the next day (1440 and above). A day
    /// of one period is cut at the midpoint of its span (a midpoint between two minutes at the earlier one, so
    /// the halves always meet); a day of two periods has them as its halves.
    pub fn halves(&self) -> Result<[(i32, i32); 2], NoHalves> {
        if !self.work_day {
            return Err(NoHalves::NoShift);
        }
        let PlanKind::Fixed(periods) = &self.kind else {
            return Err(NoHalves::NoFixedTimes);
        };
        match periods.as_slice() {
            [] => Err(NoHalves::NoShift),
            [only] => {
                let (start, end) = only.minute_span();
                let middle = start + (end - start) / 2;
                Ok([(start, middle), (middle, end)])
            }
            [first, second] => Ok([first.minute_span(), second.minute_span()]),
            _ => Err(NoHalves::TooManyPeriods),
        }
    }

    /// T-0255: the minutes the start of this day may move later. Only a FIXED work day with one
    /// period can move: several periods keep their clock times.
    pub fn flexible_minutes(&self) -> i64 {
        match &self.kind {
            PlanKind::Fixed(periods) if periods.len() == 1 => {
                self.tolerance.flexible_start_minutes.max(0)
            }
            _ => 0,
        }
    }

    /// T-0255: how far the end of a flexible day moved: the minutes between `start` and the
    /// check-in that he owes, at most the flexible minutes (0 on any other day). Minutes an approved
    /// absence covers are not owed (they would come back as early leave at the moved end), and
    /// minutes after the latest start are not counted here: they are late minutes already.
    fn moved_minutes(
        &self,
        start: DateTime<Utc>,
        check_in: Option<DateTime<Utc>>,
        away: &[Away],
    ) -> i64 {
        let flexible = self.flexible_minutes();
        if flexible == 0 {
            return 0;
        }
        let latest_start = start + Duration::minutes(flexible);
        check_in.map_or(0, |at| {
            uncovered(start, at.min(latest_start), away).clamp(0, flexible)
        })
    }

    /// T-0255: the minutes the end of `date` moved for a person with this check-in and these approved
    /// absences: [`Self::moved_minutes`] from the day's start, for a reader outside the day computation (the
    /// punch reminders). 0 on a day that is not flexible.
    pub fn end_moved_by(
        &self,
        date: NaiveDate,
        check_in: Option<DateTime<Utc>>,
        away: &[Away],
    ) -> i64 {
        self.bounds(date)
            .map_or(0, |(start, _)| self.moved_minutes(start, check_in, away))
    }

    /// T-0255: the hours of each period that are after its check-in window and before its
    /// check-out window (both ends exclusive): a punch there belongs to neither. Empty unless the
    /// pattern has both a check-in cut-off and a check-out opening, so every older pattern has none.
    /// An approved absence (`away`) moves both windows with it: the check-in window is counted from
    /// the end of an absence that covers the start ([`back_from`]), the check-out window opens
    /// before the start of an absence that runs to the end ([`leave_from`]). So coming back when the
    /// absence ends, and leaving when it begins, are never between the windows.
    pub fn gaps(&self, date: NaiveDate, away: &[Away]) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
        let (Some(closes), Some(opens)) = (
            self.tolerance.check_in_closes_after,
            self.tolerance.check_out_opens_before,
        ) else {
            return Vec::new();
        };
        let PlanKind::Fixed(periods) = &self.kind else {
            return Vec::new();
        };
        let flexible = self.flexible_minutes();
        periods
            .iter()
            .filter_map(|period| {
                let (start, end) = period.bounds_at(date, self.offset);
                let from = back_from(start, away) + Duration::minutes(flexible + closes);
                let to = leave_from(end, away) - Duration::minutes(opens);
                (from < to).then_some((from, to))
            })
            .collect()
    }

    /// Scheduled minutes net of breaks (FIXED) or the daily requirement (OPEN DAILY).
    pub fn target_minutes(&self) -> i64 {
        match &self.kind {
            PlanKind::Fixed(periods) => periods.iter().map(PeriodRule::net_minutes).sum(),
            PlanKind::Open(open) if open.mode == OpenMode::Daily => open.required_minutes,
            PlanKind::Open(_) => 0,
        }
    }
}

/// The punch window of `date` (start inclusive, end exclusive), Saudi time without a plan.
pub fn day_window(plan: Option<&DayPlan>, date: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
    day_window_at(plan, date, plan.map_or_else(saudi, |plan| plan.offset))
}

/// The punch window of `date`: the calendar day at `offset` without a plan, else the plan's window
/// read at the plan's own offset (T-0249 S2: the caller gives both the same one).
pub fn day_window_at(
    plan: Option<&DayPlan>,
    date: NaiveDate,
    offset: FixedOffset,
) -> (DateTime<Utc>, DateTime<Utc>) {
    let Some(plan) = plan else {
        let midnight = local_instant_at(offset, date, NaiveTime::MIN);
        return (midnight, midnight + Duration::days(1));
    };
    let midnight = local_instant_at(plan.offset, date, NaiveTime::MIN);
    match &plan.kind {
        PlanKind::Open(open) => {
            let start =
                local_instant_at(plan.offset, date, open.earliest.unwrap_or(NaiveTime::MIN));
            (start, start + Duration::days(1))
        }
        PlanKind::Fixed(periods) if periods.is_empty() && plan.reference.is_empty() => {
            // A temporary rest day: the calendar day.
            (midnight, midnight + Duration::days(1))
        }
        PlanKind::Fixed(_) => {
            let (start, end) = plan.bounds(date).unwrap_or((midnight, midnight));
            let tolerance = plan.tolerance;
            // A flexible day may end later by its flexible minutes (T-0255).
            let closes = plan.flexible_minutes() + tolerance.check_out_closes_after;
            let to =
                (end + Duration::minutes(closes)).min(start + Duration::hours(WINDOW_MAX_HOURS));
            (
                start - Duration::minutes(tolerance.check_in_opens_before),
                to,
            )
        }
    }
}

/// T-0255: where an instant stands against the punch windows of one day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowPlace {
    /// In the day's window and in a check-in or check-out window of a period.
    Inside,
    /// In the day's window, after a check-in window closed and before the check-out window opens.
    BetweenWindows,
    /// Not in the day's window at all.
    OutsideDay,
}

/// Where `at` stands against the day `date` with punch window `window` (the pair [`day_window_at`]
/// gave for `plan`) and the approved absences `away` of that day, read exactly as the judged day
/// reads them ([`DayPlan::gaps`]). Only a FIXED work day has windows inside the day.
pub fn window_place(
    plan: Option<&DayPlan>,
    date: NaiveDate,
    window: (DateTime<Utc>, DateTime<Utc>),
    away: &[Away],
    at: DateTime<Utc>,
) -> WindowPlace {
    if at < window.0 || at >= window.1 {
        return WindowPlace::OutsideDay;
    }
    let between = plan
        .filter(|plan| plan.work_day)
        .is_some_and(|plan| in_a_gap(&plan.gaps(date, away), at));
    if between {
        WindowPlace::BetweenWindows
    } else {
        WindowPlace::Inside
    }
}

fn in_a_gap(gaps: &[(DateTime<Utc>, DateTime<Utc>)], at: DateTime<Utc>) -> bool {
    gaps.iter().any(|(from, to)| at > *from && at < *to)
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

/// The hours of one approved short absence (T-0207). Those of one day never overlap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Away {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
}

impl Away {
    /// The minutes inside `from..to`.
    pub fn minutes_in(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> i64 {
        (self.to.min(to) - self.from.max(from)).num_minutes().max(0)
    }
}

/// The minutes of `from..to` that no approved absence covers (negative when `to` is before `from`).
fn uncovered(from: DateTime<Utc>, to: DateTime<Utc>, away: &[Away]) -> i64 {
    let covered: i64 = away.iter().map(|a| a.minutes_in(from, to)).sum();
    (to - from).num_minutes() - covered
}

/// The minutes he was approved to be away and was not at work.
pub fn away_minutes(
    away: &[Away],
    check_in: Option<DateTime<Utc>>,
    check_out: Option<DateTime<Utc>>,
) -> i64 {
    away.iter()
        .map(|a| {
            let worked = check_in
                .zip(check_out)
                .map_or(0, |(start, end)| a.minutes_in(start, end));
            (a.to - a.from).num_minutes() - worked
        })
        .sum()
}

/// What is known about one employee on one day.
#[derive(Debug, Clone)]
pub struct DayFacts<'a> {
    pub date: NaiveDate,
    pub employed: bool,
    pub holiday: bool,
    pub leave: bool,
    /// Exempt from punching (special case): not judged.
    pub exempt: bool,
    pub plan: Option<&'a DayPlan>,
    /// The punches inside the day's window, oldest first.
    pub punches: &'a [Punch],
    pub correction: Option<Correction>,
    /// The approved short absences of the day; none = the day as payroll reads it today.
    pub away: &'a [Away],
    /// T-0237: one of them was approved for the whole day, whatever its schedule is now.
    pub whole_day_away: bool,
    /// T-0253 S2: the hours of an approved half-day leave of the day ([`crate::half_leave::day_leave`]); the day
    /// is judged on the rest. Empty on every other day. Both halves are a leave day (`leave`), never given here.
    pub leave_half: &'a [Away],
    /// T-0255: the instants of the punches HR accepted for this day although they are outside
    /// every window. They are in `punches` too; here they only pass the window rules.
    pub accepted: &'a [DateTime<Utc>],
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
    /// PRESENT with only one of check-in / check-out in a period.
    pub missing_punch: bool,
    /// An approved correction changed the day.
    pub corrected: bool,
    /// Scheduled minutes not worked (OPEN missing hours, a missed FIXED period on a present day).
    pub short_minutes: i64,
    /// Overtime minutes of a pattern that does not need a prior assignment.
    pub overtime_minutes: i64,
    /// Overtime minutes waiting for HR review.
    pub unapproved_overtime_minutes: i64,
    /// Work above the daily cap.
    pub over_cap_minutes: i64,
    pub exempt: bool,
    /// Late, early-leave and missing minutes that [`DayFacts::away`] covers; the fields above are
    /// without them.
    pub excused_minutes: i64,
    /// ABSENT only, T-0237: he was allowed to be away the whole day. Nothing is deducted for it.
    pub absence_excused: bool,
}

impl DayResult {
    pub(crate) fn empty(status: DayStatus) -> Self {
        DayResult {
            status,
            check_in: None,
            check_out: None,
            late_minutes: 0,
            early_leave_minutes: 0,
            worked_minutes: 0,
            missing_punch: false,
            corrected: false,
            short_minutes: 0,
            overtime_minutes: 0,
            unapproved_overtime_minutes: 0,
            over_cap_minutes: 0,
            exempt: false,
            excused_minutes: 0,
            absence_excused: false,
        }
    }
}

/// Check-in and check-out from punches (oldest first).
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

/// `pick` with an approved correction on top (an out at or before the in is dropped).
fn corrected(
    (mut check_in, mut check_out): (Option<DateTime<Utc>>, Option<DateTime<Utc>>),
    correction_in: Option<DateTime<Utc>>,
    correction_out: Option<DateTime<Utc>>,
) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
    check_in = correction_in.or(check_in);
    check_out = correction_out.or(check_out);
    if let (Some(start), Some(end)) = (check_in, check_out)
        && end <= start
    {
        check_out = None;
    }
    (check_in, check_out)
}

fn span_minutes(check_in: Option<DateTime<Utc>>, check_out: Option<DateTime<Utc>>) -> i64 {
    match (check_in, check_out) {
        (Some(start), Some(end)) => (end - start).num_minutes().max(0),
        _ => 0,
    }
}

pub fn compute_day(facts: &DayFacts<'_>) -> DayResult {
    if !facts.employed {
        return DayResult::empty(DayStatus::NotEmployed);
    }
    let correction = facts.correction.unwrap_or_default();
    // The day as a whole (statuses without periods, and the T-0120 worked minutes).
    let (check_in, check_out) = corrected(
        pick(facts.punches),
        correction.check_in,
        correction.check_out,
    );
    let mut whole = DayResult {
        check_in,
        check_out,
        worked_minutes: span_minutes(check_in, check_out),
        corrected: facts.correction.is_some(),
        ..DayResult::empty(DayStatus::Present)
    };
    let off_day = |status: DayStatus, mut result: DayResult| {
        result.status = status;
        if let Some(plan) = facts.plan
            && plan.overtime.mode != OvertimeMode::None
            && result.worked_minutes >= plan.overtime.min_minutes
            && result.worked_minutes > 0
        {
            // R-OT-04: every worked minute on a rest day or public holiday is overtime.
            let worked = result.worked_minutes;
            book_overtime(&mut result, plan, worked);
        }
        result
    };
    if facts.holiday {
        return off_day(DayStatus::Holiday, whole);
    }
    // T-0253: half a day of leave needs a FIXED work day to say which hours are left. Any other day with one
    // stays a leave day (the caller gives a half only when its window fits the day, so this is a guard).
    let half_fits = facts
        .plan
        .is_some_and(|plan| plan.work_day && matches!(plan.kind, PlanKind::Fixed(_)));
    if facts.leave || (!facts.leave_half.is_empty() && !half_fits) {
        whole.status = DayStatus::OnLeave;
        return whole;
    }
    if facts.exempt {
        whole.status = DayStatus::NotScheduled;
        whole.exempt = true;
        return whole;
    }
    let Some(plan) = facts.plan else {
        whole.status = DayStatus::NotScheduled;
        return whole;
    };
    if !plan.work_day {
        return off_day(DayStatus::Weekend, whole);
    }
    // The hours he is not expected: the approved short absences and the leave half, as one list.
    let merged;
    let away: &[Away] = if facts.leave_half.is_empty() {
        facts.away
    } else {
        merged = union(facts.away, facts.leave_half);
        &merged
    };
    let mut result = match &plan.kind {
        PlanKind::Open(open) => open_day(facts, open, whole),
        PlanKind::Fixed(periods) => fixed_day(facts, plan, periods, correction, whole, away),
    };
    if result.status == DayStatus::Present {
        let extra = match (&plan.kind, plan.overtime.mode) {
            (_, OvertimeMode::None) => 0,
            (PlanKind::Fixed(periods), OvertimeMode::AfterEnd) => periods
                .last()
                .and_then(|last| {
                    let (start, end) = last.bounds_at(facts.date, plan.offset);
                    // A flexible day ends later by the minutes it started later (T-0255).
                    let moved = plan.moved_minutes(start, result.check_in, away);
                    let end = end + Duration::minutes(moved);
                    result.check_out.map(|out| (out - end).num_minutes().max(0))
                })
                .unwrap_or(0),
            (PlanKind::Open(open), _) if open.mode == OpenMode::Weekly => 0,
            // The leave half is not expected work: the target is what is left of the day.
            (PlanKind::Fixed(_), _) => {
                let on_leave = leave_minutes(facts, plan);
                (result.worked_minutes - (plan.target_minutes() - on_leave)).max(0)
            }
            _ => (result.worked_minutes - plan.target_minutes()).max(0),
        };
        if extra > 0 && extra >= plan.overtime.min_minutes {
            book_overtime(&mut result, plan, extra);
        }
        result.over_cap_minutes = (result.worked_minutes - plan.overtime.daily_cap_minutes).max(0);
    }
    if result.status == DayStatus::Absent && facts.whole_day_away {
        result.absence_excused = true;
        result.excused_minutes = match &plan.kind {
            PlanKind::Fixed(_) => plan.target_minutes() - leave_minutes(facts, plan),
            PlanKind::Open(open) => open.required_minutes,
        };
    }
    result
}

/// The scheduled minutes of a FIXED day that its half-day leave takes.
fn leave_minutes(facts: &DayFacts<'_>, plan: &DayPlan) -> i64 {
    let PlanKind::Fixed(periods) = &plan.kind else {
        return 0;
    };
    periods
        .iter()
        .map(|period| {
            let bounds = period.bounds_at(facts.date, plan.offset);
            leave_part(period.net_minutes(), bounds, facts.leave_half)
        })
        .sum()
}

fn book_overtime(result: &mut DayResult, plan: &DayPlan, minutes: i64) {
    if plan.overtime.needs_assignment {
        result.unapproved_overtime_minutes = minutes;
    } else {
        result.overtime_minutes = minutes;
    }
}

fn open_day(facts: &DayFacts<'_>, open: &OpenRule, whole: DayResult) -> DayResult {
    if whole.check_in.is_none() && whole.check_out.is_none() {
        return DayResult {
            status: if open.mode == OpenMode::Weekly {
                DayStatus::NotScheduled
            } else {
                DayStatus::Absent
            },
            ..whole
        };
    }
    let mut result = whole;
    result.missing_punch = result.check_in.is_none() || result.check_out.is_none();
    // T-0149 F5: with one punch the worked time is unknown; the day waits for the missing time and is
    // not short as well.
    if open.mode == OpenMode::Daily && !result.missing_punch {
        let short = (open.required_minutes - result.worked_minutes).max(0);
        let away = away_minutes(facts.away, result.check_in, result.check_out);
        result.short_minutes = (short - away).max(0);
        result.excused_minutes = short - result.short_minutes;
    }
    result
}

/// One period's judged values.
#[derive(Debug, Default, Clone, Copy)]
struct PeriodOutcome {
    check_in: Option<DateTime<Utc>>,
    check_out: Option<DateTime<Utc>>,
    late: i64,
    early: i64,
    worked: i64,
    missing_punch: bool,
    missed: bool,
    /// Minutes of a missed period, and what an approved absence covers of them and of late / early.
    short: i64,
    excused: i64,
}

fn fixed_day(
    facts: &DayFacts<'_>,
    plan: &DayPlan,
    periods: &[PeriodRule],
    correction: Correction,
    whole: DayResult,
    away: &[Away],
) -> DayResult {
    let date = facts.date;
    // T-0253: the hours of a half-day leave. They are in `away` too; here they say what is the leave's and not
    // a short absence's.
    let leave = facts.leave_half;
    let tolerance = plan.tolerance;
    let bounds: Vec<_> = periods
        .iter()
        .map(|p| p.bounds_at(date, plan.offset))
        .collect();
    // Split points: the middle of each gap between consecutive periods.
    let splits: Vec<DateTime<Utc>> = bounds
        .windows(2)
        .map(|pair| pair[0].1 + (pair[1].0 - pair[0].1) / 2)
        .collect();
    let last = periods.len().saturating_sub(1);
    // T-0255: a flexible start (one period only), the hours between the windows, and the punches
    // HR accepted, which pass both window rules.
    let flexible = plan.flexible_minutes();
    let gaps = plan.gaps(date, away);
    let accepted = |at: DateTime<Utc>| facts.accepted.contains(&at);
    let mut outcomes = Vec::with_capacity(periods.len());
    for (index, period) in periods.iter().enumerate() {
        let (start, end) = bounds[index];
        let latest_start = start + Duration::minutes(flexible);
        let lower = if index == 0 {
            None
        } else {
            Some(splits[index - 1])
        };
        let upper = splits.get(index).copied();
        let own: Vec<Punch> = facts
            .punches
            .iter()
            .filter(|p| lower.is_none_or(|l| p.at >= l) && upper.is_none_or(|u| p.at < u))
            .filter(|p| accepted(p.at) || !in_a_gap(&gaps, p.at))
            .copied()
            .collect();
        let mut picked = pick(&own);
        if let (Some(at), Some(limit)) = (picked.0, tolerance.check_in_closes_after)
            && at > back_from(start, away) + Duration::minutes(flexible + limit)
            && !accepted(at)
        {
            // Too late to be a check-in: the period is missed unless corrected.
            picked = (None, None);
        }
        let (check_in, mut check_out) = corrected(
            picked,
            (index == 0).then_some(correction.check_in).flatten(),
            (index == last).then_some(correction.check_out).flatten(),
        );
        let mut outcome = PeriodOutcome {
            check_in,
            check_out,
            ..PeriodOutcome::default()
        };
        if check_in.is_none() && check_out.is_none() {
            outcome.missed = true;
            // What was expected of him: the period without the part its leave half takes.
            let net = period.net_minutes();
            let expected = net - leave_part(net, (start, end), leave);
            let covered: i64 = away.iter().map(|a| a.minutes_in(start, end)).sum();
            let on_leave: i64 = leave.iter().map(|a| a.minutes_in(start, end)).sum();
            outcome.short = (expected - (covered - on_leave)).max(0);
            outcome.excused = expected - outcome.short;
            outcomes.push(outcome);
            continue;
        }
        // The end he owes: the period end, later by the minutes he started later (flexible only;
        // never the minutes of an approved absence).
        let moved = plan.moved_minutes(start, check_in, away);
        // A leave half that runs to the end of the period moves with a moved end: the minutes he started
        // later are owed before his leave begins, not after it is over.
        let (leave_then, away_then) = if leave.is_empty() || moved == 0 {
            (Cow::Borrowed(leave), Cow::Borrowed(away))
        } else {
            let moved_leave = leave_moved(leave, end, moved);
            let all = union(facts.away, &moved_leave);
            (Cow::Owned(moved_leave), Cow::Owned(all))
        };
        let nominal = (start, end);
        let end = end + Duration::minutes(moved);
        if check_out.is_none()
            && tolerance.missing_out == MissingOutRule::UntilEnd
            && check_in.is_some_and(|at| at < end)
        {
            // Counted until the end he was expected to: the start of a leave half that runs to it.
            let expected = leave_from(end, &leave_then);
            check_out = Some(if check_in.is_some_and(|at| at < expected) {
                expected
            } else {
                end
            });
            outcome.check_out = check_out;
        }
        if let Some(at) = check_in {
            let counted = |late: i64| match tolerance.late_counts_from {
                _ if late <= tolerance.late_grace_minutes => 0,
                LateCountsFrom::PeriodStart => late,
                LateCountsFrom::AfterGrace => late - tolerance.late_grace_minutes,
            };
            // Late is counted from the latest start of a flexible day (the start itself otherwise).
            outcome.late = counted(uncovered(latest_start, at, away));
            // Excused = what the short absences cover beyond the leave half (the leave's minutes were never his).
            outcome.excused += counted(uncovered(latest_start, at, leave)) - outcome.late;
        }
        if let Some(at) = check_out {
            let counted = |early: i64| {
                if early > tolerance.early_leave_grace_minutes {
                    early
                } else {
                    0
                }
            };
            outcome.early = counted(uncovered(at, end, &away_then));
            outcome.excused += counted(uncovered(at, end, &leave_then)) - outcome.early;
        }
        // The pattern keeps the length of the unpaid break, not its place: the leave half holds its share.
        let unpaid_break =
            period.unpaid_break_minutes - leave_part(period.unpaid_break_minutes, nominal, leave);
        outcome.worked = (span_minutes(check_in, check_out) - unpaid_break).max(0);
        outcome.missing_punch = check_in.is_none() || check_out.is_none();
        outcomes.push(outcome);
    }
    if outcomes.iter().all(|o| o.missed) {
        return DayResult {
            status: DayStatus::Absent,
            ..whole
        };
    }
    let mut result = DayResult {
        status: DayStatus::Present,
        check_in: outcomes.iter().find_map(|o| o.check_in),
        check_out: outcomes.iter().rev().find_map(|o| o.check_out),
        ..whole
    };
    result.late_minutes = outcomes.iter().map(|o| o.late).sum();
    result.early_leave_minutes = outcomes.iter().map(|o| o.early).sum();
    result.worked_minutes = outcomes.iter().map(|o| o.worked).sum();
    result.missing_punch = outcomes.iter().any(|o| o.missing_punch);
    result.short_minutes = outcomes.iter().map(|o| o.short).sum();
    result.excused_minutes = outcomes.iter().map(|o| o.excused).sum();
    result
}

/// The part of `whole` minutes of a period (its scheduled minutes, its unpaid break) that a half-day leave
/// takes: in proportion to the hours of the period the leave covers. 0 without a leave half.
fn leave_part(whole: i64, (start, end): (DateTime<Utc>, DateTime<Utc>), leave: &[Away]) -> i64 {
    let span = (end - start).num_minutes();
    if span <= 0 || leave.is_empty() {
        return 0;
    }
    let covered: i64 = leave.iter().map(|a| a.minutes_in(start, end)).sum();
    whole * covered.min(span) / span
}

/// `leave` on a day whose end moved by `moved` minutes: the half that runs to the period end `end` moves with it.
fn leave_moved(leave: &[Away], end: DateTime<Utc>, moved: i64) -> Vec<Away> {
    let by = Duration::minutes(moved);
    leave
        .iter()
        .map(|a| {
            if a.from < end && a.to >= end {
                Away {
                    from: a.from + by,
                    to: a.to + by,
                }
            } else {
                *a
            }
        })
        .collect()
}

/// Two lists of hours as one: in time order, hours that overlap or touch joined.
pub fn union(one: &[Away], other: &[Away]) -> Vec<Away> {
    let mut all: Vec<Away> = one.iter().chain(other).copied().collect();
    all.sort_by_key(|a| a.from);
    let mut joined: Vec<Away> = Vec::with_capacity(all.len());
    for next in all {
        match joined.last_mut() {
            Some(last) if next.from <= last.to => last.to = last.to.max(next.to),
            _ => joined.push(next),
        }
    }
    joined
}

/// When he was expected: the start of the period, or the end of the approved absence that covers it.
fn back_from(start: DateTime<Utc>, away: &[Away]) -> DateTime<Utc> {
    let mut expected = start;
    while let Some(next) = away.iter().find(|a| a.from <= expected && expected < a.to) {
        expected = next.to;
    }
    expected
}

/// Until when he was expected: the end of the period, or the start of the approved absence that
/// runs to it (the mirror of [`back_from`]).
fn leave_from(end: DateTime<Utc>, away: &[Away]) -> DateTime<Utc> {
    let mut expected = end;
    while let Some(next) = away.iter().find(|a| a.from < expected && expected <= a.to) {
        expected = next.from;
    }
    expected
}

/// Totals over a range of days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceTotals {
    /// Scheduled work days (present + absent).
    pub scheduled_days: i64,
    pub present_days: i64,
    /// Days with the status ABSENT. A day he missed beside a half-day leave is one of them: `absent_x100` counts
    /// it as half a day.
    pub absent_days: i64,
    /// The absence in hundredths of a day (T-0253 S2): 100 for an absent day, 50 for the other half of a
    /// half-day leave, 0 for a day he was allowed to be away (T-0237), as payroll deducts it. `absent_days` x 100
    /// without such a day. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub absent_x100: i64,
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
    /// Scheduled minutes not worked (T-0149). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub short_minutes: i64,
    /// Overtime the work pattern accepts by itself (T-0149). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub overtime_minutes: i64,
    /// Overtime waiting for a decision (T-0149). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub unapproved_overtime_minutes: i64,
}

impl AttendanceTotals {
    /// [`Self::add`] for a day that may have a half-day leave: an absence beside a judged half counts 50
    /// hundredths, the figure payroll deducts ([`crate::half_leave::absent_x100`]).
    pub fn add_beside(&mut self, day: &DayResult, half: Option<&crate::half_leave::HalfLeaveDay>) {
        let before = self.absent_x100;
        self.add(day);
        self.absent_x100 = before + crate::half_leave::absent_x100(day, half);
    }

    pub fn add(&mut self, day: &DayResult) {
        match day.status {
            DayStatus::Present => {
                self.scheduled_days += 1;
                self.present_days += 1;
            }
            DayStatus::Absent => {
                self.scheduled_days += 1;
                self.absent_days += 1;
                self.absent_x100 += crate::half_leave::absent_x100(day, None);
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
        self.short_minutes += day.short_minutes;
        self.overtime_minutes += day.overtime_minutes;
        self.unapproved_overtime_minutes += day.unapproved_overtime_minutes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    fn day_shift() -> ShiftRule {
        ShiftRule::single(time(8, 0), time(17, 0), 15, vec![7, 1, 2, 3, 4])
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

    fn facts<'a>(plan: &'a DayPlan, punches: &'a [Punch]) -> DayFacts<'a> {
        DayFacts {
            date: sunday(),
            employed: true,
            holiday: false,
            leave: false,
            exempt: false,
            plan: Some(plan),
            punches,
            correction: None,
            away: &[],
            whole_day_away: false,
            leave_half: &[],
            accepted: &[],
        }
    }

    fn run(rule: &ShiftRule, date: NaiveDate, punches: &[Punch]) -> DayResult {
        let plan = rule.plan(date, false);
        let (w0, w1) = day_window(Some(&plan), date);
        let inside: Vec<Punch> = punches
            .iter()
            .filter(|p| p.at >= w0 && p.at < w1)
            .copied()
            .collect();
        compute_day(&DayFacts {
            date,
            ..facts(&plan, &inside)
        })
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
        let result = run(
            &shift,
            d,
            &[
                punch(d, 8, 15, PunchDirection::In),
                punch(d, 17, 0, PunchDirection::Out),
            ],
        );
        assert_eq!(result.status, DayStatus::Present);
        assert_eq!((result.late_minutes, result.early_leave_minutes), (0, 0));
        assert_eq!(result.worked_minutes, 525);

        let result = run(
            &shift,
            d,
            &[
                punch(d, 8, 16, PunchDirection::In),
                punch(d, 16, 30, PunchDirection::Out),
            ],
        );
        assert_eq!(result.late_minutes, 16, "beyond the grace: counted in full");
        assert_eq!(result.early_leave_minutes, 30);
        assert!(!result.missing_punch);
    }

    #[test]
    fn absent_missing_punch_weekend_leave_holiday_and_employment() {
        let shift = day_shift();
        let d = sunday();
        let plan = shift.plan(d, false);
        assert_eq!(compute_day(&facts(&plan, &[])).status, DayStatus::Absent);

        let only_in = [punch(d, 7, 55, PunchDirection::In)];
        let result = compute_day(&facts(&plan, &only_in));
        assert_eq!(result.status, DayStatus::Present);
        assert!(result.missing_punch);
        assert_eq!(result.worked_minutes, 0);

        let friday = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
        let friday_plan = shift.plan(friday, false);
        let weekend = DayFacts {
            date: friday,
            ..facts(&friday_plan, &[])
        };
        assert_eq!(compute_day(&weekend).status, DayStatus::Weekend);

        let on_leave = DayFacts {
            leave: true,
            ..facts(&plan, &[])
        };
        assert_eq!(compute_day(&on_leave).status, DayStatus::OnLeave);
        let holiday = DayFacts {
            holiday: true,
            leave: true,
            ..facts(&plan, &[])
        };
        assert_eq!(compute_day(&holiday).status, DayStatus::Holiday);
        let no_shift = DayFacts {
            plan: None,
            ..facts(&plan, &[])
        };
        assert_eq!(compute_day(&no_shift).status, DayStatus::NotScheduled);
        let gone = DayFacts {
            employed: false,
            holiday: true,
            ..facts(&plan, &only_in)
        };
        let result = compute_day(&gone);
        assert_eq!(result.status, DayStatus::NotEmployed);
        assert_eq!(result.check_in, None);
    }

    #[test]
    fn devices_that_label_every_punch_alike_still_give_first_and_last() {
        let shift = day_shift();
        let d = sunday();
        let result = run(
            &shift,
            d,
            &[
                punch(d, 7, 50, PunchDirection::In),
                punch(d, 12, 0, PunchDirection::In),
                punch(d, 17, 5, PunchDirection::In),
            ],
        );
        assert_eq!(result.check_in, Some(at(d, 7, 50)));
        assert_eq!(result.check_out, Some(at(d, 17, 5)));
        let result = run(
            &shift,
            d,
            &[
                punch(d, 8, 30, PunchDirection::Out),
                punch(d, 17, 0, PunchDirection::Out),
            ],
        );
        assert_eq!(result.check_in, Some(at(d, 8, 30)));
        assert_eq!(result.check_out, Some(at(d, 17, 0)));
        assert_eq!(result.late_minutes, 30);
    }

    #[test]
    fn a_correction_replaces_one_side() {
        let shift = day_shift();
        let d = sunday();
        let plan = shift.plan(d, false);
        let only_in = [punch(d, 8, 40, PunchDirection::In)];
        let day = DayFacts {
            correction: Some(Correction {
                check_in: Some(at(d, 8, 0)),
                check_out: Some(at(d, 17, 0)),
            }),
            ..facts(&plan, &only_in)
        };
        let result = compute_day(&day);
        assert!(result.corrected);
        assert_eq!(result.late_minutes, 0);
        assert!(!result.missing_punch);
        assert_eq!(result.worked_minutes, 540);
    }

    #[test]
    fn a_whole_day_away_excuses_the_absence_and_nothing_else() {
        let plan = day_shift().plan(sunday(), false);
        let away = [Away {
            from: at(sunday(), 8, 0),
            to: at(sunday(), 17, 0),
        }];
        let hours_only = compute_day(&DayFacts {
            away: &away,
            ..facts(&plan, &[])
        });
        assert_eq!(hours_only.status, DayStatus::Absent);
        assert!(!hours_only.absence_excused);
        let allowed = compute_day(&DayFacts {
            away: &away,
            whole_day_away: true,
            ..facts(&plan, &[])
        });
        assert_eq!(allowed.status, DayStatus::Absent);
        assert!(allowed.absence_excused);
        assert_eq!(allowed.excused_minutes, 540);
        // A leave on the day wins: there is no absence to excuse.
        let on_leave = compute_day(&DayFacts {
            leave: true,
            away: &away,
            whole_day_away: true,
            ..facts(&plan, &[])
        });
        assert!(!on_leave.absence_excused);
    }

    #[test]
    fn overnight_shift_window_and_bounds() {
        let night = ShiftRule::single(time(22, 0), time(6, 0), 0, vec![1, 2, 3, 4, 5, 6, 7]);
        let d = sunday();
        let (start, end) = night.bounds(d);
        assert_eq!(end - start, Duration::hours(8));
        let plan = night.plan(d, false);
        let (from, to) = day_window(Some(&plan), d);
        assert_eq!(from, at(d, 18, 0));
        assert_eq!(to, at(d.succ_opt().unwrap(), 14, 0));
        let next_plan = night.plan(d.succ_opt().unwrap(), false);
        let next = day_window(Some(&next_plan), d.succ_opt().unwrap());
        assert!(next.0 >= to, "two days never share a punch");
        let day_plan = day_shift().plan(d, false);
        let (from, to) = day_window(Some(&day_plan), d);
        assert_eq!((from, to), (at(d, 4, 0), at(d.succ_opt().unwrap(), 1, 0)));
        // Around midnight: in 22:10, out 06:00 the next morning.
        let tomorrow = d.succ_opt().unwrap();
        let result = run(
            &night,
            d,
            &[
                punch(d, 22, 10, PunchDirection::In),
                punch(tomorrow, 6, 0, PunchDirection::Out),
            ],
        );
        assert_eq!(result.status, DayStatus::Present);
        assert_eq!(result.late_minutes, 10);
        assert_eq!(result.worked_minutes, 470);
        assert_eq!(result.early_leave_minutes, 0);
    }

    #[test]
    fn totals_add_up() {
        let shift = day_shift();
        let d = sunday();
        let mut totals = AttendanceTotals::default();
        totals.add(&run(
            &shift,
            d,
            &[
                punch(d, 8, 30, PunchDirection::In),
                punch(d, 17, 0, PunchDirection::Out),
            ],
        ));
        totals.add(&run(&shift, d, &[]));
        assert_eq!(totals.scheduled_days, 2);
        assert_eq!(totals.present_days, 1);
        assert_eq!(totals.absent_days, 1);
        assert_eq!((totals.late_days, totals.late_minutes), (1, 30));
        assert_eq!(totals.worked_minutes, 510);
    }

    /// T-0149 G3: short minutes and both kinds of overtime are in the totals.
    #[test]
    fn totals_hold_short_minutes_and_overtime() {
        let mut totals = AttendanceTotals::default();
        for (short, accepted, waiting) in [(30, 0, 60), (0, 45, 0), (10, 0, 5)] {
            totals.add(&DayResult {
                short_minutes: short,
                overtime_minutes: accepted,
                unapproved_overtime_minutes: waiting,
                ..DayResult::empty(DayStatus::Present)
            });
        }
        assert_eq!(totals.short_minutes, 40);
        assert_eq!(totals.overtime_minutes, 45);
        assert_eq!(totals.unapproved_overtime_minutes, 65);
    }

    // --- T-0144 table-driven checks (spec 07 §11) ----------------------------------------------

    fn period(sh: u32, sm: u32, eh: u32, em: u32) -> PeriodRule {
        PeriodRule {
            start: time(sh, sm),
            end: time(eh, em),
            unpaid_break_minutes: 0,
        }
    }

    fn fixed(periods: Vec<PeriodRule>, tolerance: Tolerance) -> ShiftRule {
        let days = vec![1, 2, 3, 4, 5, 6, 7];
        ShiftRule {
            kind: PatternKind::Fixed,
            periods: days.iter().map(|d| (*d, periods.clone())).collect(),
            work_days: days,
            ramadan_periods: BTreeMap::new(),
            tolerance,
            overtime: OvertimeRule {
                needs_assignment: false,
                ..OvertimeRule::default()
            },
            open: None,
        }
    }

    fn spec_tolerance() -> Tolerance {
        Tolerance {
            late_grace_minutes: 15,
            early_leave_grace_minutes: 0,
            late_counts_from: LateCountsFrom::PeriodStart,
            check_in_opens_before: 60,
            check_in_closes_after: Some(240),
            check_out_closes_after: 240,
            missing_out: MissingOutRule::Incomplete,
            flexible_start_minutes: 0,
            check_out_opens_before: None,
        }
    }

    /// (name, punches (h, m, dir), late, early, worked, short, missing punch, status)
    type Case = (
        &'static str,
        &'static [(u32, u32, PunchDirection)],
        i64,
        i64,
        i64,
        i64,
        bool,
        DayStatus,
    );

    #[test]
    fn two_period_fixed_day_table() {
        use PunchDirection::{In, Out};
        // Spec §11.1: 9–1 and 5–10, grace 15, full-minutes rule.
        let rule = fixed(
            vec![period(9, 0, 13, 0), period(17, 0, 22, 0)],
            spec_tolerance(),
        );
        let cases: &[Case] = &[
            (
                "check 1: 1:20 pm out = 0 early, 5:25 pm in = 25 late",
                &[(9, 0, In), (13, 20, Out), (17, 25, In), (22, 0, Out)],
                25,
                0,
                260 + 275,
                0,
                false,
                DayStatus::Present,
            ),
            (
                "within grace in both periods",
                &[(9, 10, In), (13, 0, Out), (17, 15, In), (22, 0, Out)],
                0,
                0,
                230 + 285,
                0,
                false,
                DayStatus::Present,
            ),
            (
                "second period missed: short, not absent",
                &[(9, 0, In), (13, 0, Out)],
                0,
                0,
                240,
                300,
                false,
                DayStatus::Present,
            ),
            (
                "left early in the evening",
                &[(9, 0, In), (13, 0, Out), (17, 0, In), (21, 0, Out)],
                0,
                60,
                240 + 240,
                0,
                false,
                DayStatus::Present,
            ),
            (
                "no check-out in the morning",
                &[(9, 0, In), (17, 0, In), (22, 0, Out)],
                0,
                0,
                300,
                0,
                true,
                DayStatus::Present,
            ),
            ("no punch at all", &[], 0, 0, 0, 0, false, DayStatus::Absent),
        ];
        let d = sunday();
        for (name, punches, late, early, worked, short, missing, status) in cases {
            let punches: Vec<Punch> = punches
                .iter()
                .map(|(h, m, dir)| punch(d, *h, *m, *dir))
                .collect();
            let result = run(&rule, d, &punches);
            assert_eq!(result.status, *status, "{name}");
            assert_eq!(result.late_minutes, *late, "{name}: late");
            assert_eq!(result.early_leave_minutes, *early, "{name}: early");
            assert_eq!(result.worked_minutes, *worked, "{name}: worked");
            assert_eq!(result.short_minutes, *short, "{name}: short");
            assert_eq!(result.missing_punch, *missing, "{name}: missing");
        }
    }

    #[test]
    fn several_periods_never_count_a_punch_twice() {
        use PunchDirection::{In, Out};
        let rule = fixed(
            vec![period(9, 0, 13, 0), period(17, 0, 22, 0)],
            spec_tolerance(),
        );
        let d = sunday();
        // One long presence 9:00 → 22:00 with no punch in the gap: the morning has an in only, the
        // evening an out only — never 13 hours of work.
        let result = run(&rule, d, &[punch(d, 9, 0, In), punch(d, 22, 0, Out)]);
        assert_eq!(result.worked_minutes, 0);
        assert!(result.missing_punch);
        assert!(result.worked_minutes <= rule.plan(d, false).target_minutes());
    }

    #[test]
    fn after_grace_rule_cut_off_and_until_end() {
        use PunchDirection::{In, Out};
        let d = sunday();
        let mut tolerance = spec_tolerance();
        tolerance.late_counts_from = LateCountsFrom::AfterGrace;
        let rule = fixed(vec![period(8, 0, 17, 0)], tolerance);
        let result = run(&rule, d, &[punch(d, 8, 25, In), punch(d, 17, 0, Out)]);
        assert_eq!(result.late_minutes, 10, "only beyond the grace");

        // Check-in more than 240 minutes after the start: the period is missed.
        let rule = fixed(vec![period(8, 0, 17, 0)], spec_tolerance());
        let result = run(&rule, d, &[punch(d, 12, 30, In), punch(d, 17, 0, Out)]);
        assert_eq!(result.status, DayStatus::Absent);

        let mut tolerance = spec_tolerance();
        tolerance.missing_out = MissingOutRule::UntilEnd;
        let rule = fixed(vec![period(8, 0, 17, 0)], tolerance);
        let result = run(&rule, d, &[punch(d, 8, 0, In)]);
        assert!(!result.missing_punch);
        assert_eq!(result.worked_minutes, 540);
    }

    #[test]
    fn breaks_and_overtime_and_cap() {
        use PunchDirection::{In, Out};
        let d = sunday();
        let mut morning = period(8, 0, 17, 0);
        morning.unpaid_break_minutes = 60;
        let mut rule = fixed(vec![morning], spec_tolerance());
        let result = run(&rule, d, &[punch(d, 8, 0, In), punch(d, 18, 0, Out)]);
        assert_eq!(result.worked_minutes, 540, "10 h minus the 60-minute break");
        assert_eq!(result.overtime_minutes, 60);
        assert_eq!(result.unapproved_overtime_minutes, 0);
        // Under the minimum: no overtime.
        let result = run(&rule, d, &[punch(d, 8, 0, In), punch(d, 17, 20, Out)]);
        assert_eq!(result.overtime_minutes, 0);
        // Needs an assignment: unapproved.
        rule.overtime.needs_assignment = true;
        rule.overtime.daily_cap_minutes = 500;
        let result = run(&rule, d, &[punch(d, 8, 0, In), punch(d, 18, 0, Out)]);
        assert_eq!(result.unapproved_overtime_minutes, 60);
        assert_eq!(result.over_cap_minutes, 40);
    }

    #[test]
    fn rest_day_and_holiday_hours_are_all_overtime() {
        use PunchDirection::{In, Out};
        let shift = day_shift();
        let friday = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
        let result = run(
            &shift,
            friday,
            &[punch(friday, 9, 0, In), punch(friday, 14, 0, Out)],
        );
        assert_eq!(result.status, DayStatus::Weekend);
        assert_eq!(result.unapproved_overtime_minutes, 300);
        let d = sunday();
        let plan = shift.plan(d, false);
        let worked = [punch(d, 8, 0, In), punch(d, 13, 0, Out)];
        let holiday = DayFacts {
            holiday: true,
            ..facts(&plan, &worked)
        };
        let result = compute_day(&holiday);
        assert_eq!(result.status, DayStatus::Holiday);
        assert_eq!(result.unapproved_overtime_minutes, 300, "R-OT-04");
        assert_eq!(result.late_minutes, 0);
    }

    fn open_rule(mode: OpenMode, required: i64) -> ShiftRule {
        let days = vec![7, 1, 2, 3, 4];
        ShiftRule {
            kind: PatternKind::Open,
            periods: BTreeMap::new(),
            work_days: days,
            ramadan_periods: BTreeMap::new(),
            tolerance: spec_tolerance(),
            overtime: OvertimeRule {
                mode: OvertimeMode::AfterTarget,
                ..OvertimeRule::default()
            },
            open: Some(OpenRule {
                mode,
                required_minutes: required,
                earliest: None,
            }),
        }
    }

    #[test]
    fn open_daily_counts_missing_hours_never_lateness() {
        use PunchDirection::{In, Out};
        let rule = open_rule(OpenMode::Daily, 480);
        let d = sunday();
        // Spec §11.2: 7 h 30 worked = 30 minutes short, never late.
        let result = run(&rule, d, &[punch(d, 11, 0, In), punch(d, 18, 30, Out)]);
        assert_eq!(result.status, DayStatus::Present);
        assert_eq!(result.late_minutes, 0);
        assert_eq!(result.early_leave_minutes, 0);
        assert_eq!(result.short_minutes, 30);
        let result = run(&rule, d, &[punch(d, 7, 0, In), punch(d, 16, 0, Out)]);
        assert_eq!(result.short_minutes, 0);
        assert_eq!(result.unapproved_overtime_minutes, 60);
        assert_eq!(run(&rule, d, &[]).status, DayStatus::Absent);
        // Ramadan reduced: at most 6 hours required.
        let plan = rule.plan(d, true);
        let worked = [punch(d, 9, 0, In), punch(d, 15, 0, Out)];
        assert_eq!(compute_day(&facts(&plan, &worked)).short_minutes, 0);
    }

    /// T-0149 F5: with one punch the worked time is unknown, so the day shows a missing punch and
    /// not a whole day of short hours as well.
    #[test]
    fn one_punch_on_an_hours_per_day_pattern_is_only_a_missing_punch() {
        use PunchDirection::{In, Out};
        let rule = open_rule(OpenMode::Daily, 480);
        let d = sunday();
        for only in [punch(d, 9, 0, In), punch(d, 17, 0, Out)] {
            let result = run(&rule, d, &[only]);
            assert_eq!(result.status, DayStatus::Present);
            assert!(result.missing_punch);
            assert_eq!(result.worked_minutes, 0);
            assert_eq!(result.short_minutes, 0, "judged when the time is completed");
        }
        // Completed by a correction: 6 hours worked, two hours short.
        let plan = rule.plan(d, false);
        let punches = [punch(d, 9, 0, In)];
        let completed = compute_day(&DayFacts {
            correction: Some(Correction {
                check_in: None,
                check_out: Some(at(d, 15, 0)),
            }),
            ..facts(&plan, &punches)
        });
        assert!(!completed.missing_punch);
        assert_eq!(completed.short_minutes, 120);
    }

    #[test]
    fn open_around_midnight_and_weekly() {
        use PunchDirection::{In, Out};
        let mut rule = open_rule(OpenMode::Daily, 480);
        if let Some(open) = rule.open.as_mut() {
            open.earliest = Some(time(18, 0));
        }
        let d = sunday();
        let next = d.succ_opt().unwrap();
        let result = run(&rule, d, &[punch(d, 20, 0, In), punch(next, 4, 0, Out)]);
        assert_eq!(result.worked_minutes, 480);
        assert_eq!(result.short_minutes, 0);
        let weekly = open_rule(OpenMode::Weekly, 2400);
        assert_eq!(run(&weekly, d, &[]).status, DayStatus::NotScheduled);
    }

    /// T-0207: what an approved absence covers is taken out, and only that.
    #[test]
    fn approved_hours_are_not_late_early_or_short() {
        use PunchDirection::{In, Out};
        let d = sunday();
        let away = |from: (u32, u32), to: (u32, u32)| Away {
            from: at(d, from.0, from.1),
            to: at(d, to.0, to.1),
        };
        let judge = |rule: &ShiftRule, punches: &[Punch], away: &[Away]| {
            let plan = rule.plan(d, false);
            let result = compute_day(&DayFacts {
                away,
                ..facts(&plan, punches)
            });
            (
                result.late_minutes,
                result.early_leave_minutes,
                result.short_minutes,
                result.excused_minutes,
            )
        };
        let shift = day_shift();
        let morning = [away((8, 0), (10, 0))];
        let came = |h, m| [punch(d, h, m, In), punch(d, 17, 0, Out)];
        assert_eq!(judge(&shift, &came(10, 0), &[]), (120, 0, 0, 0));
        assert_eq!(judge(&shift, &came(10, 0), &morning), (0, 0, 0, 120));
        // Back earlier than approved: less was used. Inside the grace after it: not late.
        assert_eq!(judge(&shift, &came(9, 0), &morning), (0, 0, 0, 60));
        assert_eq!(judge(&shift, &came(10, 10), &morning), (0, 0, 0, 130));
        // Later than approved: the rest counts.
        assert_eq!(judge(&shift, &came(10, 40), &morning), (40, 0, 0, 120));
        // Another part of the day covers no lateness.
        let noon = [away((12, 0), (14, 0))];
        assert_eq!(judge(&shift, &came(10, 0), &noon), (120, 0, 0, 0));
        assert_eq!(judge(&shift, &came(8, 0), &noon), (0, 0, 0, 0));
        // Two on one day: late and early.
        let both = [morning[0], away((15, 0), (17, 0))];
        let short_day = [punch(d, 10, 0, In), punch(d, 14, 30, Out)];
        assert_eq!(judge(&shift, &short_day, &both), (0, 30, 0, 240));
        // He did not come at all: an absence, whatever was approved.
        let plan = shift.plan(d, false);
        let nobody = compute_day(&DayFacts {
            away: &morning,
            ..facts(&plan, &[])
        });
        assert_eq!(
            (nobody.status, nobody.excused_minutes),
            (DayStatus::Absent, 0)
        );
        // Too late to be a check-in, unless the approved hours reached up to it.
        let mut strict = day_shift();
        strict.tolerance.check_in_closes_after = Some(60);
        let plan = strict.plan(d, false);
        let late = came(10, 30);
        let status = |away: &[Away]| {
            compute_day(&DayFacts {
                away,
                ..facts(&plan, &late)
            })
            .status
        };
        assert_eq!(status(&[]), DayStatus::Absent);
        assert_eq!(status(&morning), DayStatus::Present);
        // A missed period of two, and hours without fixed times.
        let split = fixed(
            vec![period(8, 0, 12, 0), period(13, 0, 17, 0)],
            spec_tolerance(),
        );
        let evening = [punch(d, 13, 0, In), punch(d, 17, 0, Out)];
        assert_eq!(judge(&split, &evening, &[]), (0, 0, 240, 0));
        assert_eq!(judge(&split, &evening, &morning), (0, 0, 120, 120));
        let open = open_rule(OpenMode::Daily, 480);
        let six_hours = [punch(d, 10, 0, In), punch(d, 16, 0, Out)];
        assert_eq!(judge(&open, &six_hours, &[]), (0, 0, 120, 0));
        assert_eq!(judge(&open, &six_hours, &morning), (0, 0, 0, 120));
        // Approved from 8 to 11, at work from 10: two hours away, not three.
        let long = [away((8, 0), (11, 0))];
        assert_eq!(judge(&open, &six_hours[..], &long), (0, 0, 0, 120));
        let five_hours = [punch(d, 10, 0, In), punch(d, 15, 0, Out)];
        assert_eq!(judge(&open, &five_hours, &long), (0, 0, 60, 120));
    }

    #[test]
    fn exempt_days_are_never_judged() {
        let shift = day_shift();
        let d = sunday();
        let plan = shift.plan(d, false);
        let exempt = DayFacts {
            exempt: true,
            ..facts(&plan, &[])
        };
        let result = compute_day(&exempt);
        assert_eq!(result.status, DayStatus::NotScheduled);
        assert!(result.exempt);
        assert_eq!((result.late_minutes, result.short_minutes), (0, 0));
    }

    #[test]
    fn ramadan_grid_replaces_the_normal_one() {
        let mut rule = fixed(vec![period(8, 0, 17, 0)], spec_tolerance());
        rule.ramadan_periods = rule
            .work_days
            .iter()
            .map(|d| (*d, vec![period(10, 0, 16, 0)]))
            .collect();
        let d = sunday();
        assert_eq!(rule.plan(d, false).target_minutes(), 540);
        assert_eq!(rule.plan(d, true).target_minutes(), 360);
    }

    /// T-0249 S2: a work location in another time zone shifts the day border and the shift times;
    /// without one nothing moves.
    #[test]
    fn a_location_zone_moves_the_day_border_and_the_shift() {
        let zone = |name: &str| jiff::tz::TimeZone::get(name).unwrap();
        let d = sunday();
        let utc = |h: u32, m: u32| Utc.from_utc_datetime(&d.and_time(time(h, m)));
        let dubai = zone_offset(&zone("Asia/Dubai"), d);
        assert_eq!(dubai.local_minus_utc(), 4 * 3600);
        assert_eq!(zone_offset(&zone("Asia/Riyadh"), d), saudi());
        // Europe/London: UTC+1 in summer, UTC+0 after the clocks go back (25 Oct 2026).
        let london = zone("Europe/London");
        let july = NaiveDate::from_ymd_opt(2026, 7, 1).unwrap();
        assert_eq!(zone_offset(&london, july).local_minus_utc(), 3600);
        assert_eq!(zone_offset(&london, d).local_minus_utc(), 0);

        // Without a plan: the calendar day at its own midnight.
        let (from, to) = day_window_at(None, d, dubai);
        let previous = d.pred_opt().unwrap();
        assert_eq!(from, Utc.from_utc_datetime(&previous.and_time(time(20, 0))));
        assert_eq!(to - from, Duration::days(1));
        assert_eq!(day_window_at(None, d, saudi()), day_window(None, d));
        // 20:30 UTC is 23:30 in Riyadh (still Sunday) but 00:30 Monday in Dubai.
        let late_evening = utc(20, 30);
        assert!(late_evening < day_window(None, d).1);
        assert!(late_evening >= to);

        // The 08:00 shift (15 minutes' grace) starts at 04:00 UTC in Dubai, 05:00 UTC in Riyadh.
        let shift = day_shift();
        let local = shift.plan(d, false);
        let away = shift.plan(d, false).at_offset(dubai);
        assert_eq!(local.bounds(d).map(|b| b.0), Some(utc(5, 0)));
        assert_eq!(away.bounds(d).map(|b| b.0), Some(utc(4, 0)));
        let punches = [
            Punch {
                at: utc(4, 20),
                direction: PunchDirection::In,
            },
            Punch {
                at: utc(13, 0),
                direction: PunchDirection::Out,
            },
        ];
        let judged = |plan: &DayPlan| {
            let (w0, w1) = day_window_at(Some(plan), d, plan.offset);
            let inside: Vec<Punch> = punches
                .iter()
                .filter(|p| p.at >= w0 && p.at < w1)
                .copied()
                .collect();
            compute_day(&facts(plan, &inside))
        };
        // Dubai: in 08:20 (late 20), out 17:00. Riyadh: in 07:20, out 16:00 (early 60).
        let there = judged(&away);
        assert_eq!((there.late_minutes, there.early_leave_minutes), (20, 0));
        let here = judged(&local);
        assert_eq!((here.late_minutes, here.early_leave_minutes), (0, 60));
    }

    // --- T-0255 S1: flexible start, check-out window, punches outside the windows ------------------

    /// 07:00-15:00 (8 hours), the start may move up to 09:00; no grace on either side.
    fn flexible_rule(late_grace: i64) -> ShiftRule {
        fixed(
            vec![period(7, 0, 15, 0)],
            Tolerance {
                late_grace_minutes: late_grace,
                flexible_start_minutes: 120,
                ..spec_tolerance()
            },
        )
    }

    /// The day judged with `accepted` punches passing the window rules.
    fn run_accepting(rule: &ShiftRule, punches: &[Punch], accepted: &[DateTime<Utc>]) -> DayResult {
        let d = sunday();
        let plan = rule.plan(d, false);
        compute_day(&DayFacts {
            accepted,
            ..facts(&plan, punches)
        })
    }

    #[test]
    fn a_flexible_start_moves_the_end_and_counts_late_after_the_latest_start() {
        use PunchDirection::{In, Out};
        let rule = flexible_rule(0);
        let d = sunday();
        // (in, out, late, early, worked): the card's cases first.
        let cases = [
            ((8, 30), (16, 30), 0, 0, 480),
            ((8, 30), (16, 0), 0, 30, 450),
            ((9, 10), (17, 0), 10, 0, 470),
            // Before the earliest start nothing moves: the end stays 15:00.
            ((6, 50), (15, 0), 0, 0, 490),
            ((7, 0), (14, 40), 0, 20, 460),
            // After the latest start the end moves by the flexible minutes only.
            ((10, 0), (17, 0), 60, 0, 420),
            ((10, 0), (16, 30), 60, 30, 390),
        ];
        for ((ih, im), (oh, om), late, early, worked) in cases {
            let result = run(&rule, d, &[punch(d, ih, im, In), punch(d, oh, om, Out)]);
            assert_eq!(
                (
                    result.late_minutes,
                    result.early_leave_minutes,
                    result.worked_minutes
                ),
                (late, early, worked),
                "in {ih}:{im:02} out {oh}:{om:02}"
            );
            assert_eq!(
                (result.status, result.short_minutes),
                (DayStatus::Present, 0)
            );
        }
    }

    #[test]
    fn the_late_grace_of_a_flexible_day_starts_at_the_latest_start() {
        use PunchDirection::{In, Out};
        let rule = flexible_rule(15);
        let d = sunday();
        let late = |h, m| run(&rule, d, &[punch(d, h, m, In), punch(d, 17, 0, Out)]).late_minutes;
        assert_eq!(late(9, 10), 0);
        assert_eq!(late(9, 15), 0);
        // PERIOD_START: beyond the grace every minute after the latest start.
        assert_eq!(late(9, 20), 20);
    }

    #[test]
    fn a_flexible_day_keeps_its_window_overtime_and_missing_out_at_the_moved_end() {
        use PunchDirection::{In, Out};
        let rule = flexible_rule(0);
        let d = sunday();
        let plan = rule.plan(d, false);
        assert_eq!(plan.flexible_minutes(), 120);
        // 06:00 (one hour before) to 15:00 + 2 h flexible + 4 h.
        assert_eq!(day_window(Some(&plan), d), (at(d, 6, 0), at(d, 21, 0)));
        // A first punch at 12:50 is still a check-in (09:00 + 4 h), at 13:10 it is not.
        let result = run(&rule, d, &[punch(d, 12, 50, In), punch(d, 17, 0, Out)]);
        assert_eq!(
            (result.status, result.late_minutes),
            (DayStatus::Present, 230)
        );
        let result = run(&rule, d, &[punch(d, 13, 10, In), punch(d, 17, 0, Out)]);
        assert_eq!(result.status, DayStatus::Absent);
        // Overtime after the end is measured from the moved end: 16:30, not 15:00.
        let result = run(&rule, d, &[punch(d, 8, 30, In), punch(d, 17, 30, Out)]);
        assert_eq!(result.overtime_minutes, 60);
        let result = run(&rule, d, &[punch(d, 8, 30, In), punch(d, 16, 50, Out)]);
        assert_eq!(result.overtime_minutes, 0);
        // UNTIL_END counts up to the moved end.
        let until_end = fixed(
            vec![period(7, 0, 15, 0)],
            Tolerance {
                missing_out: MissingOutRule::UntilEnd,
                flexible_start_minutes: 120,
                ..spec_tolerance()
            },
        );
        let result = run(&until_end, d, &[punch(d, 8, 30, In)]);
        assert_eq!(result.check_out, Some(at(d, 16, 30)));
        assert_eq!(
            (result.worked_minutes, result.early_leave_minutes),
            (480, 0)
        );
    }

    #[test]
    fn several_periods_or_no_flexible_minutes_keep_the_clock_times() {
        use PunchDirection::{In, Out};
        let d = sunday();
        let split = fixed(
            vec![period(9, 0, 13, 0), period(17, 0, 22, 0)],
            Tolerance {
                flexible_start_minutes: 120,
                ..spec_tolerance()
            },
        );
        assert_eq!(split.plan(d, false).flexible_minutes(), 0);
        let punches = [
            punch(d, 9, 30, In),
            punch(d, 13, 0, Out),
            punch(d, 17, 0, In),
            punch(d, 22, 0, Out),
        ];
        assert_eq!(run(&split, d, &punches).late_minutes, 30);
        // The same day on the pattern without the option: unchanged numbers.
        let plain = fixed(
            vec![period(9, 0, 13, 0), period(17, 0, 22, 0)],
            spec_tolerance(),
        );
        assert_eq!(run(&split, d, &punches), run(&plain, d, &punches));
    }

    /// 08:00-17:00: check-in 07:00-12:00, check-out 16:00-21:00.
    fn windowed_rule() -> ShiftRule {
        fixed(
            vec![period(8, 0, 17, 0)],
            Tolerance {
                check_out_opens_before: Some(60),
                ..spec_tolerance()
            },
        )
    }

    #[test]
    fn a_punch_between_the_windows_is_kept_out_until_it_is_accepted() {
        use PunchDirection::{In, Out};
        let rule = windowed_rule();
        let d = sunday();
        let plan = rule.plan(d, false);
        let window = day_window(Some(&plan), d);
        let place = |h, m| window_place(Some(&plan), d, window, &[], at(d, h, m));
        assert_eq!(place(6, 59), WindowPlace::OutsideDay);
        assert_eq!(place(7, 0), WindowPlace::Inside);
        assert_eq!(place(12, 0), WindowPlace::Inside);
        assert_eq!(place(12, 1), WindowPlace::BetweenWindows);
        assert_eq!(place(15, 59), WindowPlace::BetweenWindows);
        assert_eq!(place(16, 0), WindowPlace::Inside);
        assert_eq!(place(20, 59), WindowPlace::Inside);
        assert_eq!(place(21, 0), WindowPlace::OutsideDay);

        // He left at 14:00: the punch is between the windows, so the day waits for a check-out.
        let left_early = [punch(d, 8, 0, In), punch(d, 14, 0, Out)];
        let waiting = run_accepting(&rule, &left_early, &[]);
        assert_eq!(
            (waiting.status, waiting.check_out, waiting.missing_punch),
            (DayStatus::Present, None, true)
        );
        assert_eq!(waiting.early_leave_minutes, 0);
        // Accepted by HR: it is the check-out, three hours early.
        let judged = run_accepting(&rule, &left_early, &[at(d, 14, 0)]);
        assert_eq!(
            (
                judged.check_out,
                judged.missing_punch,
                judged.early_leave_minutes
            ),
            (Some(at(d, 14, 0)), false, 180)
        );

        // A first punch at 13:00 is no check-in; accepted, it is one, five hours late.
        let came_late = [punch(d, 13, 0, In), punch(d, 17, 0, Out)];
        let waiting = run_accepting(&rule, &came_late, &[]);
        assert_eq!(
            (waiting.check_in, waiting.check_out, waiting.missing_punch),
            (None, Some(at(d, 17, 0)), true)
        );
        let judged = run_accepting(&rule, &came_late, &[at(d, 13, 0)]);
        assert_eq!(
            (judged.check_in, judged.late_minutes, judged.missing_punch),
            (Some(at(d, 13, 0)), 300, false)
        );
    }

    #[test]
    fn a_pattern_without_a_check_out_opening_has_no_hours_between_its_windows() {
        use PunchDirection::{In, Out};
        let d = sunday();
        // The pattern editor's defaults (cut-off, no opening) and the T-0120 shift (neither).
        for rule in [
            fixed(vec![period(8, 0, 17, 0)], spec_tolerance()),
            day_shift(),
        ] {
            let plan = rule.plan(d, false);
            assert!(plan.gaps(d, &[]).is_empty());
            let window = day_window(Some(&plan), d);
            assert_eq!(
                window_place(Some(&plan), d, window, &[], at(d, 14, 0)),
                WindowPlace::Inside
            );
            let result = run(&rule, d, &[punch(d, 8, 0, In), punch(d, 14, 0, Out)]);
            assert_eq!(
                (result.check_out, result.early_leave_minutes),
                (Some(at(d, 14, 0)), 180)
            );
        }
        // A rest day and a day without a schedule have the day's window only.
        let rest = DayPlan::rest();
        let window = day_window(Some(&rest), d);
        assert_eq!(
            window_place(Some(&rest), d, window, &[], at(d, 14, 0)),
            WindowPlace::Inside
        );
        let window = day_window(None, d);
        assert_eq!(
            window_place(None, d, window, &[], at(d, 14, 0)),
            WindowPlace::Inside
        );
    }

    // --- T-0255 S1, review of #877: the new day rules and an approved short absence -----------------

    fn hours_away(from: (u32, u32), to: (u32, u32)) -> Away {
        let d = sunday();
        Away {
            from: at(d, from.0, from.1),
            to: at(d, to.0, to.1),
        }
    }

    /// The day judged with approved absences.
    fn run_away(rule: &ShiftRule, punches: &[Punch], away: &[Away]) -> DayResult {
        let d = sunday();
        let plan = rule.plan(d, false);
        compute_day(&DayFacts {
            away,
            ..facts(&plan, punches)
        })
    }

    /// Approved time away at the start of a flexible day does not move the end: it would come back
    /// as early leave and be deducted. 07:00-15:00, the start may move up to 09:00, no grace.
    #[test]
    fn approved_hours_do_not_move_the_end_of_a_flexible_day() {
        use PunchDirection::{In, Out};
        let rule = flexible_rule(0);
        let d = sunday();
        // (absence, in, out, late, early leave, worked)
        let cases = [
            // The two rows of the review: 90 and 120 minutes of early leave before the fix.
            (((7, 0), (8, 30)), (8, 30), (15, 0), 0, 0, 390),
            (((7, 0), (10, 0)), (10, 0), (15, 0), 0, 0, 300),
            // Part of the late start is covered: back at 08:00, in at 08:30 = 30 minutes owed.
            (((7, 0), (8, 0)), (8, 30), (15, 30), 0, 0, 420),
            (((7, 0), (8, 0)), (8, 30), (15, 0), 0, 30, 390),
            // In after the absence AND after the latest start: 60 minutes move the end (08:00 to
            // 09:00), the 30 after 09:00 are late and are not owed a second time at the end.
            (((7, 0), (8, 0)), (9, 30), (16, 0), 30, 0, 390),
            (((7, 0), (10, 0)), (10, 30), (15, 0), 30, 0, 270),
            // The absence begins inside the flexible hours: 07:00-08:30 is owed, 08:30-10:00 is not.
            (((8, 30), (10, 0)), (10, 0), (16, 30), 0, 0, 390),
            (((8, 30), (10, 0)), (10, 0), (15, 0), 0, 90, 300),
            // In the middle of the day: the end moves as without it (in 08:30 = end 16:30).
            (((11, 0), (12, 0)), (8, 30), (16, 30), 0, 0, 480),
            (((11, 0), (12, 0)), (8, 30), (16, 0), 0, 30, 450),
            // At the end of the clock shift: the moved end (16:30) is still owed after it.
            (((14, 0), (15, 0)), (8, 30), (14, 0), 0, 90, 330),
            (((14, 0), (15, 0)), (7, 0), (14, 0), 0, 0, 420),
        ];
        for ((from, to), (ih, im), (oh, om), late, early, worked) in cases {
            let away = [hours_away(from, to)];
            let punches = [punch(d, ih, im, In), punch(d, oh, om, Out)];
            let result = run_away(&rule, &punches, &away);
            assert_eq!(
                (
                    result.late_minutes,
                    result.early_leave_minutes,
                    result.worked_minutes
                ),
                (late, early, worked),
                "away {from:?}-{to:?} in {ih}:{im:02} out {oh}:{om:02}"
            );
            assert_eq!(result.status, DayStatus::Present);
        }
        // The same day with a fixed start: the flexible start must not cost more early leave.
        let fixed_start = fixed(
            vec![period(7, 0, 15, 0)],
            Tolerance {
                late_grace_minutes: 0,
                ..spec_tolerance()
            },
        );
        for (from, to) in [((7, 0), (8, 30)), ((7, 0), (10, 0))] {
            let away = [hours_away(from, to)];
            let punches = [punch(d, to.0, to.1, In), punch(d, 15, 0, Out)];
            let flexible = run_away(&rule, &punches, &away);
            let plain = run_away(&fixed_start, &punches, &away);
            assert_eq!(
                (flexible.early_leave_minutes, flexible.late_minutes),
                (plain.early_leave_minutes, plain.late_minutes)
            );
            assert_eq!(flexible.early_leave_minutes, 0);
        }
    }

    /// The other readers of the moved end follow the same rule: overtime after the end and UNTIL_END.
    #[test]
    fn overtime_and_until_end_read_the_end_without_the_approved_hours() {
        use PunchDirection::{In, Out};
        let d = sunday();
        let away = [hours_away((7, 0), (8, 30))];
        // Back at 08:30 from an approved absence: the end stays 15:00, so 16:00 is an hour more.
        let result = run_away(
            &flexible_rule(0),
            &[punch(d, 8, 30, In), punch(d, 16, 0, Out)],
            &away,
        );
        assert_eq!(result.overtime_minutes, 60);
        // Without the absence the same times are a moved day with 30 minutes missing.
        let result = run_away(
            &flexible_rule(0),
            &[punch(d, 8, 30, In), punch(d, 16, 0, Out)],
            &[],
        );
        assert_eq!(
            (result.overtime_minutes, result.early_leave_minutes),
            (0, 30)
        );
        let until_end = fixed(
            vec![period(7, 0, 15, 0)],
            Tolerance {
                missing_out: MissingOutRule::UntilEnd,
                flexible_start_minutes: 120,
                ..spec_tolerance()
            },
        );
        let result = run_away(&until_end, &[punch(d, 8, 30, In)], &away);
        assert_eq!(result.check_out, Some(at(d, 15, 0)));
        assert_eq!(result.early_leave_minutes, 0);
    }

    /// 08:00-17:00, check-in until 12:00, check-out from 16:00: an approved absence moves both
    /// windows with it, so coming back when it ends and leaving when it begins need no acceptance.
    #[test]
    fn approved_hours_move_the_two_windows_with_them() {
        use PunchDirection::{In, Out};
        let rule = windowed_rule();
        let d = sunday();
        let plan = rule.plan(d, false);
        let window = day_window(Some(&plan), d);
        let place = |away: &[Away], h, m| window_place(Some(&plan), d, window, away, at(d, h, m));

        // The rows of the review. Away 08:00-13:00, in 13:00, out 17:00.
        let morning = [hours_away((8, 0), (13, 0))];
        let result = run_away(
            &rule,
            &[punch(d, 13, 0, In), punch(d, 17, 0, Out)],
            &morning,
        );
        assert_eq!(
            (
                result.check_in,
                result.missing_punch,
                result.worked_minutes,
                result.late_minutes
            ),
            (Some(at(d, 13, 0)), false, 240, 0)
        );
        assert_eq!(place(&morning, 13, 0), WindowPlace::Inside);
        assert_eq!(place(&[], 13, 0), WindowPlace::BetweenWindows);
        // Away 14:00-17:00, in 08:00, out 14:00.
        let afternoon = [hours_away((14, 0), (17, 0))];
        let result = run_away(
            &rule,
            &[punch(d, 8, 0, In), punch(d, 14, 0, Out)],
            &afternoon,
        );
        assert_eq!(
            (
                result.check_out,
                result.missing_punch,
                result.worked_minutes,
                result.early_leave_minutes
            ),
            (Some(at(d, 14, 0)), false, 360, 0)
        );
        assert_eq!(place(&afternoon, 14, 0), WindowPlace::Inside);
        assert_eq!(place(&[], 14, 0), WindowPlace::BetweenWindows);
        // The check-out window opens its hour before the absence, not earlier.
        assert_eq!(place(&afternoon, 13, 0), WindowPlace::Inside);
        assert_eq!(place(&afternoon, 12, 30), WindowPlace::BetweenWindows);
        let result = run_away(
            &rule,
            &[punch(d, 8, 0, In), punch(d, 12, 30, Out)],
            &afternoon,
        );
        assert_eq!((result.check_out, result.missing_punch), (None, true));

        // Away 08:00-10:00: the check-in window closes four hours after he was expected (14:00).
        let short_morning = [hours_away((8, 0), (10, 0))];
        assert_eq!(place(&short_morning, 13, 0), WindowPlace::Inside);
        assert_eq!(place(&short_morning, 14, 30), WindowPlace::BetweenWindows);
        // An absence in the middle of the day touches neither window.
        let middle = [hours_away((12, 30), (13, 30))];
        assert_eq!(plan.gaps(d, &middle), plan.gaps(d, &[]));
        assert_eq!(plan.gaps(d, &[]), vec![(at(d, 12, 0), at(d, 16, 0))]);
    }

    /// q877-1: 02:00 after a 22:00-06:00 shift (check-in until 00:00, check-out from 04:00) is
    /// between the windows of the shift's day and in the calendar day of a rest day that follows.
    /// `outside::outside_of` lets the work day win.
    #[test]
    fn a_night_shift_punch_is_between_its_windows_and_in_the_next_calendar_day() {
        let night = fixed(
            vec![period(22, 0, 6, 0)],
            Tolerance {
                check_in_closes_after: Some(120),
                check_out_opens_before: Some(120),
                ..spec_tolerance()
            },
        );
        let d = sunday();
        let next = d.succ_opt().unwrap();
        let two = at(next, 2, 0);
        let plan = night.plan(d, false);
        assert_eq!(
            window_place(Some(&plan), d, day_window(Some(&plan), d), &[], two),
            WindowPlace::BetweenWindows
        );
        let rest = DayPlan::rest();
        assert_eq!(
            window_place(Some(&rest), next, day_window(Some(&rest), next), &[], two),
            WindowPlace::Inside
        );
    }
}
