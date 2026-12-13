//! The company's clock (D8): due dates count calendar days in the company's timezone
//! (`general.timezone`, IANA id resolved with `chrono-tz`; an unknown id falls back to Asia/Riyadh).

use chrono::{DateTime, Datelike, Days, NaiveDate, Timelike, Utc};
use chrono_tz::Tz;

/// The zone of `name` (an IANA id); Asia/Riyadh when unknown.
pub fn company_zone(name: &str) -> Tz {
    name.parse().unwrap_or(chrono_tz::Asia::Riyadh)
}

/// The civil date in `zone` at `now`.
pub fn local_today(now: DateTime<Utc>, zone: Tz) -> NaiveDate {
    now.with_timezone(&zone).date_naive()
}

/// The hour (0–23) in `zone` at `now`.
pub(crate) fn local_hour(now: DateTime<Utc>, zone: Tz) -> u32 {
    now.with_timezone(&zone).hour()
}

pub(crate) fn add_days(date: NaiveDate, days: i64) -> NaiveDate {
    let shifted = if days >= 0 {
        date.checked_add_days(Days::new(days.unsigned_abs()))
    } else {
        date.checked_sub_days(Days::new(days.unsigned_abs()))
    };
    shifted.unwrap_or(date)
}

/// `day` of the month of `year`/`month`, or the month's last day when it is shorter.
pub(crate) fn day_in_month(year: i32, month: u32, day: u32) -> Option<NaiveDate> {
    (1..=day.min(31))
        .rev()
        .find_map(|d| NaiveDate::from_ymd_opt(year, month, d))
}

/// ISO weekday number 1 (Monday) … 7 (Sunday).
pub(crate) fn iso_weekday(date: NaiveDate) -> i32 {
    i32::try_from(date.weekday().number_from_monday()).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn the_company_day_follows_its_zone() {
        // 22:30 UTC on 31 Dec is already 1 Jan in Riyadh (UTC+3) but still 31 Dec in London.
        let now = Utc.with_ymd_and_hms(2026, 12, 31, 22, 30, 0).unwrap();
        assert_eq!(
            local_today(now, company_zone("Asia/Riyadh")),
            NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()
        );
        assert_eq!(
            local_today(now, company_zone("Europe/London")),
            NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()
        );
        assert_eq!(company_zone("Not/AZone"), chrono_tz::Asia::Riyadh);
        assert_eq!(local_hour(now, company_zone("Asia/Riyadh")), 1);
    }

    #[test]
    fn short_months_use_their_last_day() {
        assert_eq!(
            day_in_month(2027, 2, 31),
            NaiveDate::from_ymd_opt(2027, 2, 28)
        );
        assert_eq!(
            day_in_month(2028, 2, 30),
            NaiveDate::from_ymd_opt(2028, 2, 29)
        );
        assert_eq!(
            day_in_month(2027, 1, 1),
            NaiveDate::from_ymd_opt(2027, 1, 1)
        );
        assert_eq!(
            add_days(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(), -1),
            NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()
        );
        assert_eq!(
            iso_weekday(NaiveDate::from_ymd_opt(2026, 12, 13).unwrap()),
            7
        );
    }
}
