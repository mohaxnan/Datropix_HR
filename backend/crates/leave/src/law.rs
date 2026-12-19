//! Saudi labour-law defaults and the pure leave arithmetic (no I/O, unit-tested).
//!
//! The defaults below are COPIED into each company's `leave_types` / `leave_holidays` rows on first
//! use (card T-0118 D1); from then on the rows are the data the engine reads — a law change is a new
//! `leave_types` row with a later `effective_from`, never a code change in the counting.
//! Sources: knowledge/saudi-labor-rules.md (T-0006) — Labor Law Art. 109 (annual 21 → 30 days after
//! 5 years), Art. 113 (marriage 5, bereavement 5, paternity 3), Art. 114 (hajj 10–15 days, once,
//! after 2 years), Art. 115 (exam), Art. 117 (sick: 30 full, 60 at 75 %, 30 unpaid within a year).

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, Months, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

/// Full pay in basis points.
pub const FULL_PAY_BP: i32 = 10_000;
/// Length of a sick year (Art. 117): it starts with the first sick day.
const SICK_YEAR_MONTHS: u32 = 12;
/// Days per year in the pro-rata accrual.
const DAYS_PER_YEAR: i64 = 365;

/// How a type's balance works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BalanceRule {
    /// Earned per day of service since the hire date (annual leave).
    Accrual,
    /// Pay tiers within a year that starts with the first day of such a leave (sick leave, Art. 117).
    SickTiers,
    /// No balance: per-request limits only.
    None,
}

impl BalanceRule {
    pub const fn db_value(self) -> &'static str {
        match self {
            BalanceRule::Accrual => "ACCRUAL",
            BalanceRule::SickTiers => "SICK_TIERS",
            BalanceRule::None => "NONE",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "ACCRUAL" => Some(BalanceRule::Accrual),
            "SICK_TIERS" => Some(BalanceRule::SickTiers),
            "NONE" => Some(BalanceRule::None),
            _ => None,
        }
    }
}

/// Which days of a leave count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DayCount {
    /// Every day from start to end.
    Calendar,
    /// Days that are neither a weekend day of the company nor a public holiday.
    Working,
}

impl DayCount {
    pub const fn db_value(self) -> &'static str {
        match self {
            DayCount::Calendar => "CALENDAR",
            DayCount::Working => "WORKING",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "CALENDAR" => Some(DayCount::Calendar),
            "WORKING" => Some(DayCount::Working),
            _ => None,
        }
    }
}

/// `days` paid at `pay_bp` (10000 = full pay).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayTier {
    pub days: i32,
    pub pay_bp: i32,
}

/// One default leave type (labour-law parameters).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDefault {
    pub code: &'static str,
    pub name_ar: &'static str,
    pub name_en: &'static str,
    pub balance_rule: BalanceRule,
    pub day_count: DayCount,
    /// ACCRUAL: (days per year, days per year after the threshold, threshold in years).
    pub accrual: Option<(i32, i32, i32)>,
    pub pay_tiers: &'static [PayTier],
    pub pay_bp: i32,
    pub min_days: Option<i32>,
    pub max_days: Option<i32>,
    pub once_per_employment: bool,
    pub min_service_days: i32,
    pub gender: Option<&'static str>,
}

/// The law version the defaults describe (the first `effective_from`).
pub const DEFAULTS_EFFECTIVE_FROM: (i32, u32, u32) = (2005, 1, 1);

const SICK_TIERS: &[PayTier] = &[
    PayTier {
        days: 30,
        pay_bp: FULL_PAY_BP,
    },
    PayTier {
        days: 60,
        pay_bp: 7_500,
    },
    PayTier {
        days: 30,
        pay_bp: 0,
    },
];

const fn simple(
    code: &'static str,
    name_ar: &'static str,
    name_en: &'static str,
    day_count: DayCount,
    pay_bp: i32,
) -> TypeDefault {
    TypeDefault {
        code,
        name_ar,
        name_en,
        balance_rule: BalanceRule::None,
        day_count,
        accrual: None,
        pay_tiers: &[],
        pay_bp,
        min_days: None,
        max_days: None,
        once_per_employment: false,
        min_service_days: 0,
        gender: None,
    }
}

/// The Saudi defaults (card T-0118 D3–D7).
pub fn default_types() -> Vec<TypeDefault> {
    let mut marriage = simple(
        "marriage",
        "إجازة زواج",
        "Marriage leave",
        DayCount::Working,
        FULL_PAY_BP,
    );
    marriage.max_days = Some(5);
    let mut bereavement = simple(
        "bereavement",
        "إجازة وفاة",
        "Bereavement leave",
        DayCount::Working,
        FULL_PAY_BP,
    );
    bereavement.max_days = Some(5);
    let mut paternity = simple(
        "paternity",
        "إجازة مولود",
        "Paternity leave",
        DayCount::Working,
        FULL_PAY_BP,
    );
    paternity.max_days = Some(3);
    paternity.gender = Some("MALE");
    let mut hajj = simple(
        "hajj",
        "إجازة حج",
        "Hajj leave",
        DayCount::Calendar,
        FULL_PAY_BP,
    );
    hajj.min_days = Some(10);
    hajj.max_days = Some(15);
    hajj.once_per_employment = true;
    hajj.min_service_days = 730;
    vec![
        TypeDefault {
            code: "annual",
            name_ar: "إجازة سنوية",
            name_en: "Annual leave",
            balance_rule: BalanceRule::Accrual,
            day_count: DayCount::Working,
            accrual: Some((21, 30, 5)),
            pay_tiers: &[],
            pay_bp: FULL_PAY_BP,
            min_days: None,
            max_days: None,
            once_per_employment: false,
            min_service_days: 0,
            gender: None,
        },
        TypeDefault {
            code: "sick",
            name_ar: "إجازة مرضية",
            name_en: "Sick leave",
            balance_rule: BalanceRule::SickTiers,
            day_count: DayCount::Calendar,
            accrual: None,
            pay_tiers: SICK_TIERS,
            pay_bp: FULL_PAY_BP,
            min_days: None,
            max_days: None,
            once_per_employment: false,
            min_service_days: 0,
            gender: None,
        },
        marriage,
        bereavement,
        paternity,
        hajj,
        simple(
            "exam",
            "إجازة امتحان",
            "Exam leave",
            DayCount::Working,
            FULL_PAY_BP,
        ),
        simple(
            "unpaid",
            "إجازة بدون راتب",
            "Unpaid leave",
            DayCount::Calendar,
            0,
        ),
    ]
}

/// One default public holiday.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HolidayDefault {
    pub date: (i32, u32, u32),
    pub code: &'static str,
    pub name_ar: &'static str,
    pub name_en: &'static str,
}

const fn holiday(
    date: (i32, u32, u32),
    code: &'static str,
    name_ar: &'static str,
    name_en: &'static str,
) -> HolidayDefault {
    HolidayDefault {
        date,
        code,
        name_ar,
        name_en,
    }
}

const FITR: (&str, &str, &str) = ("EID_AL_FITR", "عيد الفطر", "Eid al-Fitr");
const ADHA: (&str, &str, &str) = ("EID_AL_ADHA", "عيد الأضحى", "Eid al-Adha");
const FOUNDING: (&str, &str, &str) = ("FOUNDING_DAY", "يوم التأسيس", "Founding Day");
const NATIONAL: (&str, &str, &str) = ("NATIONAL_DAY", "اليوم الوطني", "National Day");

/// Saudi official holidays 2025–2027: Founding Day (22 Feb), National Day (23 Sep), Eid al-Fitr
/// (4 days from the day after 29 Ramadan) and Eid al-Adha (4 days from the Day of Arafah). The Eid
/// dates are the Umm al-Qura projections; a company corrects them when the official announcement
/// differs (`/v1/leave/holidays`).
pub fn default_holidays() -> Vec<HolidayDefault> {
    let mut days = Vec::new();
    let eid = |days: &mut Vec<HolidayDefault>,
               (code, ar, en): (&'static str, &'static str, &'static str),
               y,
               m,
               d| {
        if let Some(first) = NaiveDate::from_ymd_opt(y, m, d) {
            for offset in 0..4 {
                if let Some(day) = first.checked_add_days(chrono::Days::new(offset)) {
                    days.push(holiday((day.year(), day.month(), day.day()), code, ar, en));
                }
            }
        }
    };
    for year in 2025..=2027 {
        days.push(holiday((year, 2, 22), FOUNDING.0, FOUNDING.1, FOUNDING.2));
        days.push(holiday((year, 9, 23), NATIONAL.0, NATIONAL.1, NATIONAL.2));
    }
    eid(&mut days, FITR, 2025, 3, 30);
    eid(&mut days, ADHA, 2025, 6, 5);
    eid(&mut days, FITR, 2026, 3, 19);
    eid(&mut days, ADHA, 2026, 5, 26);
    eid(&mut days, FITR, 2027, 3, 9);
    eid(&mut days, ADHA, 2027, 5, 15);
    days.sort_by_key(|day| day.date);
    days
}

// --- arithmetic -------------------------------------------------------------------------------------

/// Days earned (hundredths of a day) from `hire_date` up to `as_of` (exclusive: the hire day
/// itself earns from the next day on): `per_year / 365` per day of service until the
/// `threshold_years` anniversary, `per_year_after / 365` per day after it. Integer floor.
pub fn accrued_x100(
    hire_date: NaiveDate,
    as_of: NaiveDate,
    per_year: i32,
    per_year_after: i32,
    threshold_years: i32,
) -> i64 {
    let service = (as_of - hire_date).num_days().max(0);
    let anniversary = u32::try_from(threshold_years)
        .ok()
        .and_then(|years| hire_date.checked_add_months(Months::new(years.saturating_mul(12))))
        .unwrap_or(NaiveDate::MAX);
    let before = (anniversary - hire_date).num_days().clamp(0, service);
    let after = service - before;
    (before * i64::from(per_year) * 100 + after * i64::from(per_year_after) * 100) / DAYS_PER_YEAR
}

/// The calendar days from `start` to `end`, both inclusive (0 when `end < start`).
pub fn calendar_days(start: NaiveDate, end: NaiveDate) -> i64 {
    ((end - start).num_days() + 1).max(0)
}

/// The days from `start` to `end` (inclusive) that are not a weekend day (ISO 1 = Monday … 7 =
/// Sunday) and not in `holidays`.
pub fn working_days(
    start: NaiveDate,
    end: NaiveDate,
    weekend: &[u8],
    holidays: &BTreeSet<NaiveDate>,
) -> i64 {
    let mut count = 0;
    let mut day = start;
    while day <= end {
        let iso = u8::try_from(day.weekday().number_from_monday()).unwrap_or(0);
        if !weekend.contains(&iso) && !holidays.contains(&day) {
            count += 1;
        }
        match day.succ_opt() {
            Some(next) => day = next,
            None => break,
        }
    }
    count
}

/// ISO number of a weekday (1 = Monday … 7 = Sunday).
pub fn iso_weekday(day: Weekday) -> u8 {
    u8::try_from(day.number_from_monday()).unwrap_or(0)
}

/// How `days` new sick days are paid when `already_used` days of the sick year are taken:
/// consecutive tiers, merged per pay rate. `None` when the tiers are exhausted.
pub fn allocate_tiers(tiers: &[PayTier], already_used: i64, days: i64) -> Option<Vec<PayTier>> {
    let total: i64 = tiers.iter().map(|tier| i64::from(tier.days)).sum();
    if already_used < 0 || days <= 0 || already_used + days > total {
        return None;
    }
    let mut skip = already_used;
    let mut left = days;
    let mut out: Vec<PayTier> = Vec::new();
    for tier in tiers {
        let size = i64::from(tier.days);
        let free = (size - skip).max(0);
        skip = (skip - size).max(0);
        let take = free.min(left);
        if take > 0 {
            left -= take;
            let take = i32::try_from(take).ok()?;
            match out.last_mut() {
                Some(last) if last.pay_bp == tier.pay_bp => last.days += take,
                _ => out.push(PayTier {
                    days: take,
                    pay_bp: tier.pay_bp,
                }),
            }
        }
        if left == 0 {
            break;
        }
    }
    (left == 0).then_some(out)
}

/// Sum of the tier days (the most a sick year can hold).
pub fn tiers_total(tiers: &[PayTier]) -> i64 {
    tiers.iter().map(|tier| i64::from(tier.days)).sum()
}

/// One leave of a type with pay tiers, as [`tier_days`] reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TieredLeave {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub day_count: DayCount,
    /// The tiers of the type version the request was counted with (empty: not tiered, the request
    /// only uses up the sick year).
    pub tiers: Vec<PayTier>,
}

/// One counted day of a leave with pay tiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TierDay {
    /// The place of its leave in the list [`tier_days`] was given.
    pub leave: usize,
    pub date: NaiveDate,
    /// The first day of its sick year.
    pub year: NaiveDate,
    /// How many counted days of that year came before it.
    pub place: i64,
}

/// The first day after the sick year that started on `first`.
pub fn after_sick_year(first: NaiveDate) -> NaiveDate {
    first
        .checked_add_months(Months::new(SICK_YEAR_MONTHS))
        .unwrap_or(NaiveDate::MAX)
}

/// Every counted day of `leaves` (one employee, one leave type, ALL of them since the first one) with
/// its place in its sick year, in date order.
///
/// Art. 117 counts the tiers "within one year", and that year starts with the first sick leave
/// (R-SL-02, T-0228): 12 months from the first sick day. The next year starts with the first sick day
/// after it, whenever that is. It is neither the calendar year nor the days before each leave.
/// - A leave over the end of a year is split: each of its days belongs to the year it falls in.
/// - The years follow from the leaves alone. One that is taken back, or an older one that is entered
///   later, can move the start of every year after it.
/// - A type counted in working days skips the weekend and the holidays. A date that two leaves cover
///   (imported history) counts once.
pub fn tier_days(
    leaves: &[TieredLeave],
    weekend: &[u8],
    holidays: &BTreeSet<NaiveDate>,
) -> Vec<TierDay> {
    let mut ordered: Vec<(usize, &TieredLeave)> = leaves.iter().enumerate().collect();
    ordered.sort_by_key(|(_, leave)| (leave.start, leave.end));
    let mut days: Vec<TierDay> = Vec::new();
    for (index, leave) in ordered {
        for date in leave
            .start
            .iter_days()
            .take_while(|date| *date <= leave.end)
        {
            let counts = match leave.day_count {
                DayCount::Calendar => true,
                DayCount::Working => working_days(date, date, weekend, holidays) > 0,
            };
            let before = days.last().copied();
            if !counts || before.is_some_and(|before| date <= before.date) {
                continue;
            }
            let (year, place) = match before {
                Some(before) if date < after_sick_year(before.year) => {
                    (before.year, before.place + 1)
                }
                _ => (date, 0),
            };
            days.push(TierDay {
                leave: index,
                date,
                year,
                place,
            });
        }
    }
    days
}

/// The days of `leaves` (as for [`tier_days`]) inside `from..=to`, per pay rate, best paid first (card
/// T-0169).
pub fn tier_days_in(
    leaves: &[TieredLeave],
    from: NaiveDate,
    to: NaiveDate,
    weekend: &[u8],
    holidays: &BTreeSet<NaiveDate>,
) -> Vec<PayTier> {
    let mut days = tier_days(leaves, weekend, holidays);
    days.retain(|day| from <= day.date && day.date <= to);
    per_rate(leaves, &days, holidays)
}

/// How `days` of `leaves` are paid, per pay rate, best paid first.
/// - An official holiday keeps its place but is paid in full (R-SL-05: regulations Art. 24).
/// - A day beyond the last tier (possible only when an older leave was approved later) takes the
///   last tier's rate.
pub fn per_rate(
    leaves: &[TieredLeave],
    days: &[TierDay],
    holidays: &BTreeSet<NaiveDate>,
) -> Vec<PayTier> {
    let mut per_rate: BTreeMap<i32, i32> = BTreeMap::new();
    for day in days {
        let tiers = leaves
            .get(day.leave)
            .map_or(&[][..], |leave| leave.tiers.as_slice());
        let Some(lowest) = tiers.last() else {
            continue;
        };
        let pay_bp = if holidays.contains(&day.date) {
            FULL_PAY_BP
        } else {
            allocate_tiers(tiers, day.place, 1)
                .and_then(|tiers| tiers.first().map(|tier| tier.pay_bp))
                .unwrap_or(lowest.pay_bp)
        };
        *per_rate.entry(pay_bp).or_default() += 1;
    }
    per_rate
        .into_iter()
        .rev()
        .map(|(pay_bp, days)| PayTier { days, pay_bp })
        .collect()
}

/// The first day of the sick year `on` falls in, out of the [`tier_days`] of the leaves; `None` when the
/// last one is over and no new one has started.
pub fn sick_year_on(days: &[TierDay], on: NaiveDate) -> Option<NaiveDate> {
    let last = days.iter().rfind(|day| day.date <= on)?;
    (on < after_sick_year(last.year)).then_some(last.year)
}

/// The accrual parameters of one ACCRUAL type version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accrual {
    pub per_year: i32,
    pub per_year_after: i32,
    pub threshold_years: i32,
}

/// Days (hundredths) lost to the carry-over cap (card T-0118b): the leave year is the SERVICE year
/// (hire date + k years, Art. 109 counts per year of service). At the end of every completed
/// service year up to `until`, whatever the employee still holds above `cap_x100` is forfeited.
///
/// - `opening_x100` counts at the hire date (adjustments, and used days that no request explains);
/// - `approved` = (start date, counted days) of approved requests; a request belongs to the
///   service year its start date falls in;
/// - a negative balance is never raised, only a positive one above the cap is cut.
pub fn forfeited_x100(
    hire_date: NaiveDate,
    until: NaiveDate,
    accrual: Accrual,
    cap_x100: i64,
    opening_x100: i64,
    approved: &[(NaiveDate, i64)],
) -> i64 {
    let accrued_to = |date: NaiveDate| {
        accrued_x100(
            hire_date,
            date,
            accrual.per_year,
            accrual.per_year_after,
            accrual.threshold_years,
        )
    };
    let mut held = opening_x100;
    let mut forfeited = 0;
    let mut year_start = hire_date;
    for years in 1u32.. {
        let Some(year_end) = hire_date.checked_add_months(Months::new(years.saturating_mul(12)))
        else {
            break;
        };
        if year_end > until {
            break;
        }
        let used: i64 = approved
            .iter()
            .filter(|(start, _)| *start >= year_start && *start < year_end)
            .map(|(_, days)| days * 100)
            .sum();
        held += accrued_to(year_end) - accrued_to(year_start) - used;
        if held > cap_x100 {
            forfeited += held - cap_x100;
            held = cap_x100;
        }
        year_start = year_end;
    }
    forfeited
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn accrual_is_21_a_year_then_30_after_five_years() {
        let hire = date(2020, 1, 1);
        // One year of service (2020 is a leap year: 366 days → a little over 21).
        assert_eq!(
            accrued_x100(hire, date(2021, 1, 1), 21, 30, 5),
            366 * 2100 / 365
        );
        assert_eq!(
            accrued_x100(hire, date(2020, 12, 31), 21, 30, 5),
            365 * 2100 / 365
        );
        assert_eq!(accrued_x100(hire, date(2020, 12, 31), 21, 30, 5), 2100);
        // Exactly five years: 1827 days at 21/365.
        let five = date(2025, 1, 1);
        let before = (five - hire).num_days();
        assert_eq!(accrued_x100(hire, five, 21, 30, 5), before * 2100 / 365);
        // One more year at 30/365.
        assert_eq!(
            accrued_x100(hire, date(2026, 1, 1), 21, 30, 5),
            (before * 2100 + 365 * 3000) / 365
        );
        // Before the hire date: nothing.
        assert_eq!(accrued_x100(hire, date(2019, 6, 1), 21, 30, 5), 0);
        assert_eq!(accrued_x100(hire, hire, 21, 30, 5), 0);
    }

    #[test]
    fn working_days_skip_weekend_and_holidays() {
        // 2026-03-15 is a Sunday; Saudi weekend Friday (5) + Saturday (6).
        let weekend = [5, 6];
        let none = BTreeSet::new();
        assert_eq!(
            working_days(date(2026, 3, 15), date(2026, 3, 21), &weekend, &none),
            5
        );
        assert_eq!(calendar_days(date(2026, 3, 15), date(2026, 3, 21)), 7);
        let eid: BTreeSet<_> = (19..=22).map(|d| date(2026, 3, d)).collect();
        // Sun–Thu 15–19 minus Thu 19 (Eid): 4 working days.
        assert_eq!(
            working_days(date(2026, 3, 15), date(2026, 3, 21), &weekend, &eid),
            4
        );
        assert_eq!(
            working_days(date(2026, 3, 20), date(2026, 3, 21), &weekend, &none),
            0
        );
        assert_eq!(
            working_days(date(2026, 3, 21), date(2026, 3, 20), &weekend, &none),
            0
        );
        assert_eq!(iso_weekday(date(2026, 3, 20).weekday()), 5);
    }

    #[test]
    fn sick_tiers_continue_where_the_window_left_off() {
        assert_eq!(
            allocate_tiers(SICK_TIERS, 0, 10),
            Some(vec![PayTier {
                days: 10,
                pay_bp: 10_000
            }])
        );
        assert_eq!(
            allocate_tiers(SICK_TIERS, 25, 10),
            Some(vec![
                PayTier {
                    days: 5,
                    pay_bp: 10_000
                },
                PayTier {
                    days: 5,
                    pay_bp: 7_500
                }
            ])
        );
        assert_eq!(
            allocate_tiers(SICK_TIERS, 85, 10),
            Some(vec![
                PayTier {
                    days: 5,
                    pay_bp: 7_500
                },
                PayTier { days: 5, pay_bp: 0 }
            ])
        );
        assert_eq!(
            allocate_tiers(SICK_TIERS, 115, 5),
            Some(vec![PayTier { days: 5, pay_bp: 0 }])
        );
        assert_eq!(allocate_tiers(SICK_TIERS, 115, 6), None);
        assert_eq!(allocate_tiers(SICK_TIERS, 0, 0), None);
        assert_eq!(tiers_total(SICK_TIERS), 120);
    }

    /// A calendar-day sick leave with the default tiers.
    fn sick(start: NaiveDate, end: NaiveDate) -> TieredLeave {
        TieredLeave {
            start,
            end,
            day_count: DayCount::Calendar,
            tiers: SICK_TIERS.to_vec(),
        }
    }

    /// (days, pay_bp) of the sick days inside a period.
    fn tiers_in(leaves: &[TieredLeave], from: NaiveDate, to: NaiveDate) -> Vec<(i32, i32)> {
        tier_days_in(leaves, from, to, &[5, 6], &BTreeSet::new())
            .into_iter()
            .map(|tier| (tier.days, tier.pay_bp))
            .collect()
    }

    #[test]
    fn a_long_sick_leave_is_split_between_the_months_once() {
        // 120 days from 11 January 2026: 30 full (to 9 Feb), 60 at 75 % (to 10 Apr), 30 unpaid
        // (to 10 May).
        let leaves = [sick(date(2026, 1, 11), date(2026, 5, 10))];
        let month = |m, last| tiers_in(&leaves, date(2026, m, 1), date(2026, m, last));
        assert_eq!(month(1, 31), vec![(21, 10_000)]);
        assert_eq!(month(2, 28), vec![(9, 10_000), (19, 7_500)]);
        assert_eq!(month(3, 31), vec![(31, 7_500)]);
        assert_eq!(month(4, 30), vec![(10, 7_500), (20, 0)]);
        assert_eq!(month(5, 31), vec![(10, 0)]);
        assert_eq!(month(6, 30), vec![]);
        // The months together are the whole leave: no day lost, none counted twice.
        assert_eq!(
            tiers_in(&leaves, date(2026, 1, 1), date(2026, 12, 31)),
            vec![(30, 10_000), (60, 7_500), (30, 0)]
        );
    }

    #[test]
    fn the_tier_boundaries_fall_on_day_30_and_day_90() {
        let leaves = [sick(date(2026, 1, 1), date(2026, 4, 30))];
        let day = |m, d| tiers_in(&leaves, date(2026, m, d), date(2026, m, d));
        assert_eq!(day(1, 30), vec![(1, 10_000)]); // day 30
        assert_eq!(day(1, 31), vec![(1, 7_500)]); // day 31
        assert_eq!(day(3, 31), vec![(1, 7_500)]); // day 90
        assert_eq!(day(4, 1), vec![(1, 0)]); // day 91
        assert_eq!(day(4, 30), vec![(1, 0)]); // day 120
    }

    /// TC-SL-05: the year starts with the first sick leave, so the leave of January 2027 is paid in
    /// full. The 365 days before it would have put it at 75 %.
    #[test]
    fn the_sick_year_starts_with_the_first_sick_leave() {
        let leaves = [
            sick(date(2027, 1, 12), date(2027, 1, 21)),
            sick(date(2026, 1, 10), date(2026, 1, 19)),
            sick(date(2026, 11, 1), date(2026, 12, 10)),
        ];
        assert_eq!(
            tiers_in(&leaves, date(2026, 1, 1), date(2026, 12, 31)),
            vec![(30, 10_000), (20, 7_500)]
        );
        assert_eq!(
            tiers_in(&leaves, date(2027, 1, 1), date(2027, 1, 31)),
            vec![(10, 10_000)]
        );
    }

    #[test]
    fn a_sick_year_ends_the_day_before_its_anniversary() {
        let leaves = [
            sick(date(2025, 3, 1), date(2025, 3, 30)), // 30 days
            sick(date(2026, 2, 28), date(2026, 2, 28)),
            sick(date(2026, 3, 1), date(2026, 3, 2)),
        ];
        assert_eq!(
            tiers_in(&leaves, date(2026, 2, 1), date(2026, 2, 28)),
            vec![(1, 7_500)]
        );
        assert_eq!(
            tiers_in(&leaves, date(2026, 3, 1), date(2026, 3, 31)),
            vec![(2, 10_000)]
        );
        // From 29 February: the year ends with 27 February.
        assert_eq!(after_sick_year(date(2028, 2, 29)), date(2029, 2, 28));
    }

    /// The next year starts with the next sick day, not on the anniversary of the first one.
    #[test]
    fn the_next_sick_year_starts_with_the_next_sick_leave() {
        let leaves = [
            sick(date(2024, 1, 10), date(2024, 1, 10)),
            sick(date(2025, 6, 1), date(2025, 6, 30)), // opens the second year
            sick(date(2026, 2, 1), date(2026, 2, 2)),
            sick(date(2026, 6, 1), date(2026, 6, 3)), // opens the third
        ];
        let in_month = |y, m, last| tiers_in(&leaves, date(y, m, 1), date(y, m, last));
        assert_eq!(in_month(2025, 6, 30), vec![(30, 10_000)]);
        assert_eq!(in_month(2026, 2, 28), vec![(2, 7_500)]);
        assert_eq!(in_month(2026, 6, 30), vec![(3, 10_000)]);
        let days = tier_days(&leaves, &[5, 6], &BTreeSet::new());
        let year_on = |y, m, d| sick_year_on(&days, date(y, m, d));
        assert_eq!(year_on(2024, 1, 9), None);
        assert_eq!(year_on(2025, 1, 9), Some(date(2024, 1, 10)));
        assert_eq!(year_on(2025, 1, 10), None);
        assert_eq!(year_on(2026, 5, 31), Some(date(2025, 6, 1)));
        assert_eq!(year_on(2026, 12, 31), Some(date(2026, 6, 1)));
    }

    #[test]
    fn a_sick_leave_over_the_end_of_the_year_is_split() {
        // The year from 10 January 2026 already has 30 days; 5–14 January 2027 lies over its end.
        let first = sick(date(2026, 1, 10), date(2026, 2, 8));
        let over = sick(date(2027, 1, 5), date(2027, 1, 14));
        let (from, to) = (date(2027, 1, 1), date(2027, 1, 31));
        let leaves = [first, over.clone()];
        assert_eq!(tiers_in(&leaves, from, to), vec![(5, 10_000), (5, 7_500)]);
        // The second year runs from 10 January 2027 and has used five days.
        let days = tier_days(&leaves, &[5, 6], &BTreeSet::new());
        let last = days.last().unwrap();
        assert_eq!((last.year, last.place), (date(2027, 1, 10), 4));
        // With the first leave taken back, the year starts on 5 January 2027: full pay.
        assert_eq!(tiers_in(&[over], from, to), vec![(10, 10_000)]);
    }

    #[test]
    fn a_day_two_imported_leaves_cover_counts_once() {
        let leaves = [
            sick(date(2026, 1, 1), date(2026, 1, 30)),
            sick(date(2026, 1, 30), date(2026, 2, 1)),
        ];
        assert_eq!(
            tiers_in(&leaves, date(2026, 1, 1), date(2026, 2, 28)),
            vec![(30, 10_000), (2, 7_500)]
        );
    }

    #[test]
    fn a_holiday_inside_a_sick_leave_is_paid_in_full_but_keeps_its_place() {
        // 40 days from 1 March 2026; the last ten (31 March to 9 April) are at 75 %.
        let leaves = [sick(date(2026, 3, 1), date(2026, 4, 9))];
        let holidays = BTreeSet::from([date(2026, 4, 2), date(2026, 4, 3)]);
        assert_eq!(
            tier_days_in(
                &leaves,
                date(2026, 4, 1),
                date(2026, 4, 30),
                &[5, 6],
                &holidays
            ),
            vec![
                PayTier {
                    days: 2,
                    pay_bp: FULL_PAY_BP
                },
                PayTier {
                    days: 7,
                    pay_bp: 7_500
                }
            ]
        );
    }

    #[test]
    fn days_beyond_the_tiers_and_working_day_types() {
        // 120 days, then 2 more: beyond the last tier, at its rate.
        let long = sick(date(2026, 1, 1), date(2026, 4, 30));
        let more = sick(date(2026, 5, 4), date(2026, 5, 5));
        let may = (date(2026, 5, 1), date(2026, 5, 31));
        assert_eq!(tiers_in(&[long, more], may.0, may.1), vec![(2, 0)]);
        // A type that counts working days: Friday and Saturday take no tier day (one full day).
        let mut working = sick(date(2026, 3, 15), date(2026, 3, 22)); // Sunday to Sunday
        working.day_count = DayCount::Working;
        working.tiers = vec![
            PayTier {
                days: 1,
                pay_bp: FULL_PAY_BP,
            },
            PayTier {
                days: 10,
                pay_bp: 7_500,
            },
        ];
        assert_eq!(
            tiers_in(&[working], date(2026, 3, 1), date(2026, 3, 31)),
            vec![(1, 10_000), (5, 7_500)]
        );
    }

    #[test]
    fn defaults_are_the_saudi_rules() {
        let types = default_types();
        let codes: Vec<_> = types.iter().map(|t| t.code).collect();
        assert_eq!(
            codes,
            [
                "annual",
                "sick",
                "marriage",
                "bereavement",
                "paternity",
                "hajj",
                "exam",
                "unpaid"
            ]
        );
        let get = |code: &str| types.iter().find(|t| t.code == code).unwrap();
        assert_eq!(get("annual").accrual, Some((21, 30, 5)));
        assert_eq!(get("marriage").max_days, Some(5));
        assert_eq!(get("bereavement").max_days, Some(5));
        assert_eq!(get("paternity").max_days, Some(3));
        let hajj = get("hajj");
        assert_eq!(
            (hajj.min_days, hajj.max_days, hajj.once_per_employment),
            (Some(10), Some(15), true)
        );
        assert_eq!(get("unpaid").pay_bp, 0);
        // Every code fits the DB check `^[a-z][a-z0-9_]{0,30}$`.
        assert!(types.iter().all(|t| crate::is_type_code(t.code)));

        let holidays = default_holidays();
        assert_eq!(holidays.len(), 3 * 2 + 6 * 4);
        let dates: BTreeSet<_> = holidays.iter().map(|h| h.date).collect();
        assert_eq!(dates.len(), holidays.len(), "no duplicate date");
        assert!(dates.contains(&(2026, 3, 22)) && dates.contains(&(2026, 9, 23)));
    }

    #[test]
    fn carry_over_cap_cuts_at_each_service_year_end() {
        let annual = Accrual {
            per_year: 21,
            per_year_after: 30,
            threshold_years: 5,
        };
        let hire = date(2021, 1, 1);
        let until = date(2023, 6, 1);
        // Before the first anniversary nothing is lost.
        assert_eq!(
            forfeited_x100(hire, date(2021, 12, 31), annual, 0, 0, &[]),
            0
        );
        // Two full years at 21 days = 42 held at the end of year 2; cap 30 → 12 lost.
        assert_eq!(forfeited_x100(hire, until, annual, 3000, 0, &[]), 1200);
        // The cap is checked at EVERY year end: cap 0 loses both years.
        assert_eq!(forfeited_x100(hire, until, annual, 0, 0, &[]), 4200);
        // Days taken in year 2 reduce what is held.
        let taken = [(date(2022, 3, 1), 10)];
        assert_eq!(forfeited_x100(hire, until, annual, 3000, 0, &taken), 200);
        // A request starting ON the anniversary belongs to the new year.
        let on_anniversary = [(date(2022, 1, 1), 5)];
        assert_eq!(
            forfeited_x100(hire, date(2022, 6, 1), annual, 1000, 0, &on_anniversary),
            1100
        );
        assert_eq!(
            forfeited_x100(hire, date(2023, 1, 1), annual, 1000, 0, &on_anniversary),
            1100 + (1000 + 2100 - 500 - 1000)
        );
        // The opening balance counts from the hire date; a negative balance is never raised.
        assert_eq!(forfeited_x100(hire, until, annual, 3000, 1000, &[]), 2200);
        assert_eq!(forfeited_x100(hire, until, annual, 3000, -5000, &[]), 0);
        // A big cap loses nothing.
        assert_eq!(forfeited_x100(hire, until, annual, 36_600, 0, &[]), 0);
    }

    /// T-0140 (UAT L12): the live card showed accrued 195.13 + 10 adjustment − 2 used = 28
    /// available. Reproduced: 8 years of service (21 days, 30 after 5 years) end on the as-of day,
    /// the default cap of 30 days keeps 30 at that anniversary, the 2 days start in the new service
    /// year — so 175.13 days are not counted (carry-over cap) and 28 remain. EOS encashment reads
    /// the same `available` (leave::payroll::annual_available_x100), so it pays 28 days too.
    #[test]
    fn the_uat_balance_is_the_carry_over_cap() {
        let annual = Accrual {
            per_year: 21,
            per_year_after: 30,
            threshold_years: 5,
        };
        let hire = date(2018, 12, 13);
        let until = date(2026, 12, 13);
        let accrued = accrued_x100(hire, until, 21, 30, 5);
        assert_eq!(accrued, 19_513);
        let used = [(date(2026, 12, 13), 2)];
        let forfeited = forfeited_x100(hire, until, annual, 3000, 1000, &used);
        assert_eq!(forfeited, 17_513);
        assert_eq!(accrued + 1000 - 200 - forfeited, 2800);
    }
}
