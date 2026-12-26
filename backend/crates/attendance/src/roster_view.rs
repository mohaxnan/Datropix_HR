//! The planner's view of the roster (card T-0262 S1): grouping by org unit or work location and the
//! counters of each day. Pure: [`day_counts`] and [`group_key`] work on what [`crate::roster`] has
//! already resolved, so the counters are the grid's own days.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::CivilDate;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::book::ScheduleSource;
use crate::roster::ScheduleDay;

/// How the roster rows are grouped (and ordered: by group, then employee code).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RosterGroupBy {
    /// The employee's own org unit.
    OrgUnit,
    /// The work location on the employee's record.
    WorkLocation,
}

/// One group of the roster, in the order of the rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterGroup {
    /// The org unit or work location; null = employees without one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub id: Option<Uuid>,
    /// Employees of the group in the filter (all pages).
    pub employees: i64,
}

/// The counters of one date over every employee of the filter (all pages). Each employed person
/// counts once a day, in the first bucket that fits: on leave, unassigned, off, planned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterDayCount {
    pub date: CivilDate,
    /// A work day of a pattern.
    pub planned: i64,
    /// A rest day or a public holiday.
    pub off: i64,
    /// Approved leave.
    pub on_leave: i64,
    /// No pattern at all (no own, org unit or company default schedule).
    pub unassigned: i64,
}

/// Which counter a day goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DayBucket {
    Planned,
    Off,
    OnLeave,
    Unassigned,
}

pub(crate) fn bucket(day: &ScheduleDay) -> DayBucket {
    if day.leave {
        DayBucket::OnLeave
    } else if day.source == ScheduleSource::None {
        DayBucket::Unassigned
    } else if day.rest_day || day.holiday {
        DayBucket::Off
    } else {
        DayBucket::Planned
    }
}

/// The counters of `from..=to`; `days` holds the employed days of every employee.
pub(crate) fn day_counts<'a>(
    from: NaiveDate,
    to: NaiveDate,
    days: impl IntoIterator<Item = &'a ScheduleDay>,
) -> Vec<RosterDayCount> {
    let mut counts: BTreeMap<NaiveDate, RosterDayCount> = from
        .iter_days()
        .take_while(|d| *d <= to)
        .map(|d| {
            (
                d,
                RosterDayCount {
                    date: CivilDate::from_naive(d),
                    planned: 0,
                    off: 0,
                    on_leave: 0,
                    unassigned: 0,
                },
            )
        })
        .collect();
    for day in days {
        let Some(count) = counts.get_mut(&day.date.as_naive()) else {
            continue;
        };
        match bucket(day) {
            DayBucket::Planned => count.planned += 1,
            DayBucket::Off => count.off += 1,
            DayBucket::OnLeave => count.on_leave += 1,
            DayBucket::Unassigned => count.unassigned += 1,
        }
    }
    counts.into_values().collect()
}

/// The order key of a group: its id as 32 hex digits, employees without one last. Fixed length, so
/// `{key}_{employee code}` orders exactly as (group, code) and is a URL-safe cursor.
pub(crate) fn group_key(id: Option<Uuid>) -> String {
    id.map_or_else(|| "z".repeat(32), |id| id.simple().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(
        date: NaiveDate,
        source: ScheduleSource,
        rest: bool,
        holiday: bool,
        leave: bool,
    ) -> ScheduleDay {
        ScheduleDay {
            date: CivilDate::from_naive(date),
            source,
            assignment_id: None,
            temporary: false,
            shift_id: None,
            pattern_name_ar: None,
            pattern_name_en: None,
            color: None,
            pattern_kind: None,
            rest_day: rest,
            periods: Vec::new(),
            open_required_minutes: None,
            late_grace_minutes: None,
            check_in_opens_before: None,
            holiday,
            leave,
            leave_type_code: None,
            exempt: false,
            ramadan: false,
            note: None,
            draft: None,
        }
    }

    #[test]
    fn each_day_counts_once_in_the_first_bucket_that_fits() {
        let d1 = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let d2 = d1.succ_opt().unwrap();
        let days = [
            day(d1, ScheduleSource::Standing, false, false, false),
            day(d1, ScheduleSource::CompanyDefault, true, false, false),
            day(d1, ScheduleSource::OrgUnit, false, true, false),
            day(d1, ScheduleSource::Standing, false, false, true),
            day(d1, ScheduleSource::None, false, false, false),
            // Leave wins over no schedule; no schedule wins over a holiday.
            day(d2, ScheduleSource::None, false, false, true),
            day(d2, ScheduleSource::None, false, true, false),
        ];
        let counts = day_counts(d1, d2, &days);
        assert_eq!(counts.len(), 2);
        let first = &counts[0];
        assert_eq!(
            (first.planned, first.off, first.on_leave, first.unassigned),
            (1, 2, 1, 1)
        );
        let second = &counts[1];
        assert_eq!(
            (
                second.planned,
                second.off,
                second.on_leave,
                second.unassigned
            ),
            (0, 0, 1, 1)
        );
    }

    #[test]
    fn group_keys_order_like_ids_and_none_last() {
        let low = Uuid::from_u128(1);
        let high = Uuid::from_u128(u128::MAX - 1);
        assert!(group_key(Some(low)) < group_key(Some(high)));
        assert!(group_key(Some(high)) < group_key(None));
        assert_eq!(group_key(None).len(), group_key(Some(low)).len());
    }
}
