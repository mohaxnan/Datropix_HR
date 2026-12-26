//! The time zone each person's attendance is read in (T-0249 S2, hardening of PR #709): the own
//! zone of his work location, else Saudi time. Every "which day is it for him" question goes
//! through [`LocationZones`], so that the judged days, the live board, short absences, corrections,
//! self check-in and the sheet differences agree on one local date.
//!
//! A location without a zone keeps exactly the Saudi behaviour of before. A stored zone the bundled
//! database does not know (renamed or removed after an upgrade, d709-1) falls back to Saudi time
//! with a warning in the log; attendance never fails on it.

use std::collections::HashMap;

use chrono::{DateTime, Duration, FixedOffset, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use people::directory::EmployeeFacts;
use uuid::Uuid;

use crate::compute::{DayPlan, day_window_at, local_date, saudi, zone_offset};

/// The zones of the work locations of some employees.
#[derive(Debug, Clone, Default)]
pub(crate) struct LocationZones {
    zones: HashMap<Uuid, jiff::tz::TimeZone>,
}

impl LocationZones {
    pub(crate) async fn read(
        tx: &mut TenantTx,
        employees: &[EmployeeFacts],
    ) -> Result<Self, AppError> {
        let ids: Vec<Uuid> = employees.iter().map(|employee| employee.id).collect();
        Self::of(tx, &ids).await
    }

    pub(crate) async fn of(tx: &mut TenantTx, employees: &[Uuid]) -> Result<Self, AppError> {
        let names = people::work_locations::time_zones(tx, employees).await?;
        Ok(Self::from_names(names))
    }

    /// The known zones of `names` (employee → stored IANA id).
    pub(crate) fn from_names(names: HashMap<Uuid, String>) -> Self {
        let zones = names
            .into_iter()
            .filter_map(|(employee, name)| match jiff::tz::TimeZone::get(&name) {
                Ok(zone) => Some((employee, zone)),
                Err(_) => {
                    // The id only: never a person.
                    tracing::warn!(
                        time_zone = %name,
                        "work location time zone unknown to the bundled database; Saudi time is used"
                    );
                    None
                }
            })
            .collect();
        LocationZones { zones }
    }

    /// Whether the employee is read in a zone of his own (not Saudi time).
    pub(crate) fn zoned(&self, employee: Uuid) -> bool {
        self.zones.contains_key(&employee)
    }

    /// The UTC offset of the employee's day `date` (one offset per day, [`zone_offset`]).
    pub(crate) fn offset(&self, employee: Uuid, date: NaiveDate) -> FixedOffset {
        self.zones
            .get(&employee)
            .map_or_else(saudi, |zone| zone_offset(zone, date))
    }

    /// The employee's local date at the instant `at`.
    pub(crate) fn local_date(&self, employee: Uuid, at: DateTime<Utc>) -> NaiveDate {
        let Some(zone) = self.zones.get(&employee) else {
            return local_date(at);
        };
        jiff::Timestamp::from_second(at.timestamp())
            .ok()
            .and_then(|instant| FixedOffset::east_opt(zone.to_offset(instant).seconds()))
            .map_or_else(
                || local_date(at),
                |offset| at.with_timezone(&offset).date_naive(),
            )
    }

    /// The employee's local midnight starting `date`.
    pub(crate) fn midnight(&self, employee: Uuid, date: NaiveDate) -> DateTime<Utc> {
        crate::compute::local_instant_at(self.offset(employee, date), date, chrono::NaiveTime::MIN)
    }

    /// The plan of the employee's day `date` read in his zone, and the punch window of that day.
    pub(crate) fn day(
        &self,
        employee: Uuid,
        plan: Option<DayPlan>,
        date: NaiveDate,
    ) -> (Option<DayPlan>, (DateTime<Utc>, DateTime<Utc>)) {
        let offset = self.offset(employee, date);
        let plan = plan.map(|plan| plan.at_offset(offset));
        let window = day_window_at(plan.as_ref(), date, offset);
        (plan, window)
    }

    /// The instant `at` falls on work date `date` (or on the next day: overnight shifts), in the
    /// employee's own local dates.
    pub(crate) fn on_work_date(&self, employee: Uuid, at: DateTime<Utc>, date: NaiveDate) -> bool {
        let day = self.local_date(employee, at);
        day == date || date.succ_opt() == Some(day)
    }

    /// The last day of a person read in his own zone that is over at `now` (q709-2): the day before
    /// his local today. None for a person read in Saudi time: the callers' own "up to yesterday"
    /// (Saudi date) stays exactly as it was.
    pub(crate) fn last_over(&self, employee: Uuid, now: DateTime<Utc>) -> Option<NaiveDate> {
        self.zoned(employee)
            .then(|| self.local_date(employee, now) - Duration::days(1))
    }
}

/// Whether `at` can fall on work date `date` in ANY zone (UTC-12 to UTC+14 is at most one calendar
/// day from Saudi time): the check that needs no person yet. [`LocationZones::on_work_date`] is the
/// exact one, once the person is known.
pub(crate) fn may_be_on_work_date(at: DateTime<Utc>, date: NaiveDate) -> bool {
    let day = local_date(at);
    (date - Duration::days(1)..=date + Duration::days(2)).contains(&day)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn with(zone: Option<&str>) -> (LocationZones, Uuid) {
        let employee = Uuid::from_u128(7);
        let names = zone
            .map(|zone| HashMap::from([(employee, zone.to_owned())]))
            .unwrap_or_default();
        (LocationZones::from_names(names), employee)
    }

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
    }

    fn date(y: i32, mo: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, mo, d).unwrap()
    }

    #[test]
    fn the_local_date_follows_the_zone_and_saudi_time_without_one() {
        // 21:30 UTC on 1 Nov: 00:30 on 2 Nov in Riyadh, 01:30 in Dubai, 16:30 on 1 Nov in New York.
        let instant = at(2026, 11, 1, 21, 30);
        let (saudi_only, employee) = with(None);
        assert_eq!(saudi_only.local_date(employee, instant), date(2026, 11, 2));
        assert!(!saudi_only.zoned(employee));
        assert_eq!(saudi_only.last_over(employee, instant), None);
        let (dubai, employee) = with(Some("Asia/Dubai"));
        assert_eq!(dubai.local_date(employee, instant), date(2026, 11, 2));
        let (new_york, employee) = with(Some("America/New_York"));
        assert_eq!(new_york.local_date(employee, instant), date(2026, 11, 1));
        // In New York 1 Nov is still running: only 31 Oct is over.
        assert_eq!(
            new_york.last_over(employee, instant),
            Some(date(2026, 10, 31))
        );
    }

    #[test]
    fn an_unknown_stored_zone_falls_back_to_saudi_time() {
        // d709-1: a well-formed id the bundled database does not know.
        let (zones, employee) = with(Some("Mars/Olympus_Mons"));
        assert!(!zones.zoned(employee));
        let day = date(2026, 11, 1);
        assert_eq!(zones.offset(employee, day), saudi());
        assert_eq!(
            zones.local_date(employee, at(2026, 11, 1, 21, 30)),
            date(2026, 11, 2)
        );
    }

    #[test]
    fn the_work_date_check_reads_the_persons_own_date() {
        // 22:00 UTC on 1 Nov is 08:00 on 2 Nov in Tokyo, 01:00 on 2 Nov in Riyadh.
        let early_check_in = at(2026, 11, 1, 22, 0);
        let (tokyo, employee) = with(Some("Asia/Tokyo"));
        assert!(tokyo.on_work_date(employee, early_check_in, date(2026, 11, 2)));
        let (saudi_only, employee) = with(None);
        // In Riyadh it is still read as the night after 1 Nov, as before.
        assert!(saudi_only.on_work_date(employee, early_check_in, date(2026, 11, 1)));
        assert!(saudi_only.on_work_date(employee, early_check_in, date(2026, 11, 2)));
        assert!(may_be_on_work_date(early_check_in, date(2026, 11, 2)));
        assert!(!may_be_on_work_date(early_check_in, date(2026, 11, 5)));
        assert!(!may_be_on_work_date(early_check_in, date(2026, 10, 29)));
    }

    #[test]
    fn the_day_and_its_midnight_follow_the_zone() {
        let day = date(2026, 11, 1);
        let (dubai, employee) = with(Some("Asia/Dubai"));
        assert_eq!(dubai.midnight(employee, day), at(2026, 10, 31, 20, 0));
        let (plan, (from, to)) = dubai.day(employee, None, day);
        assert!(plan.is_none());
        assert_eq!(
            (from, to - from),
            (at(2026, 10, 31, 20, 0), Duration::days(1))
        );
        let (saudi_only, employee) = with(None);
        assert_eq!(saudi_only.midnight(employee, day), at(2026, 10, 31, 21, 0));
    }
}
