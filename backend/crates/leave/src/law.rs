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

/// Whether a request of a type carries the date of the event it belongs to (death, birth, marriage, exam).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EventRule {
    /// No event date: a date sent along is kept, nothing is checked.
    None,
    /// The event date may be given (marriage, exam).
    Optional,
    /// No request without it (death, birth).
    Required,
}

impl EventRule {
    pub const fn db_value(self) -> &'static str {
        match self {
            EventRule::None => "NONE",
            EventRule::Optional => "OPTIONAL",
            EventRule::Required => "REQUIRED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "NONE" => Some(EventRule::None),
            "OPTIONAL" => Some(EventRule::Optional),
            "REQUIRED" => Some(EventRule::Required),
            _ => None,
        }
    }
}

/// Where a leave type comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeaveOrigin {
    /// The labour law: seeded from [`default_types`], never below its [`floor`].
    Statutory,
    /// The company's own type (T-0178 slice 2).
    Company,
}

impl LeaveOrigin {
    pub const fn db_value(self) -> &'static str {
        match self {
            LeaveOrigin::Statutory => "STATUTORY",
            LeaveOrigin::Company => "COMPANY",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "STATUTORY" => Some(LeaveOrigin::Statutory),
            "COMPANY" => Some(LeaveOrigin::Company),
            _ => None,
        }
    }
}

/// The statutory codes the engine has rules for beyond the columns of a version (T-0178 R1–R7).
pub mod codes {
    pub const MARRIAGE: &str = "marriage";
    pub const BEREAVEMENT: &str = "bereavement";
    pub const PATERNITY: &str = "paternity";
    pub const EXAM: &str = "exam";
    pub const MATERNITY: &str = "maternity";
    pub const MATERNITY_UNPAID: &str = "maternity_unpaid";
    pub const NEWBORN_CARE: &str = "newborn_care";
    pub const NEWBORN_CARE_UNPAID: &str = "newborn_care_unpaid";
    pub const IDDAH: &str = "iddah";
    pub const IDDAH_SHORT: &str = "iddah_short";
    pub const IDDAH_UNPAID: &str = "iddah_unpaid";
    /// Unpaid leave (Art. 116): the only statutory type that may take a yearly limit (`max_days_per_year`), because
    /// the employer agrees to each one (`research/2026-12-24_T-0248_statutory-leave-limits.md`).
    pub const UNPAID: &str = "unpaid";
    /// The code every reader outside the employee and HR sees for a private type (R8).
    pub const PRIVATE: &str = "private";
}

// The numbers of the law, and the product readings of the open questions of card T-0178 (Q-L1..Q-L6). A reading
// that counsel answers otherwise changes HERE (the seed of a new company) and, for companies that exist, by a new
// version of the type (`POST /v1/leave/types/{code}/versions`).

/// Maternity leave: 12 weeks at full pay (Art. 151(1), from M/44).
pub const MATERNITY_DAYS: i32 = 84;
/// It starts at the earliest 4 weeks before the expected birth date (Art. 151(1)).
pub const MATERNITY_EARLIEST_BEFORE_DAYS: i64 = 28;
/// The 6 weeks after the birth are mandatory (Art. 151(1)).
pub const MATERNITY_MANDATORY_AFTER_DAYS: i64 = 42;
/// The unpaid extension of maternity leave: "one month" read as 30 days (Q-L3).
pub const MATERNITY_EXTENSION_DAYS: i64 = 30;
/// Care of a sick or disabled newborn, paid and then unpaid: "one month" each, read as 30 days (Q-L3).
pub const NEWBORN_CARE_DAYS: i32 = 30;
/// Iddah: "four months and ten days", read as 130 days, the longer reading that never pays her short (Q-L4).
pub const IDDAH_DAYS: i32 = 130;
/// Iddah of a worker who is not Muslim: 15 days (Art. 160).
pub const IDDAH_SHORT_DAYS: i32 = 15;
/// Paternity leave lies within the 7 days from the birth (Art. 113, M/44).
pub const PATERNITY_WINDOW_DAYS: i32 = 7;
/// Exam leave is asked for at least 15 days before (Art. 115).
pub const EXAM_NOTICE_DAYS: i32 = 15;
/// Product rule, not law: a maternity leave belongs to a birth when its (expected) birth date lies at most this many
/// days from the real one, so the unpaid extension and newborn care find the maternity they follow.
pub const SAME_BIRTH_DAYS: i64 = 84;

/// One default leave type (labour-law parameters).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDefault {
    pub code: &'static str,
    pub name_ar: &'static str,
    pub name_en: &'static str,
    /// The first day of the law version the default describes.
    pub effective_from: (i32, u32, u32),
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
    /// A paper must come with a request of more counted days than this (0 = always); `None` = never.
    pub paper_after_days: Option<i32>,
    pub event_rule: EventRule,
    pub event_window_days: Option<i32>,
    pub self_service: bool,
    pub private: bool,
    pub min_notice_days: i32,
    pub law_ref: Option<&'static str>,
}

/// The law version the defaults describe (the first `effective_from`).
pub const DEFAULTS_EFFECTIVE_FROM: (i32, u32, u32) = (2005, 1, 1);
/// The amendment of the labour law by Royal Decree M/44 (maternity 12 weeks, a brother's or sister's death, paternity
/// within 7 days of the birth).
pub const M44_EFFECTIVE_FROM: (i32, u32, u32) = (2025, 2, 19);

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
    law_ref: &'static str,
) -> TypeDefault {
    TypeDefault {
        code,
        name_ar,
        name_en,
        effective_from: DEFAULTS_EFFECTIVE_FROM,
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
        paper_after_days: None,
        event_rule: EventRule::None,
        event_window_days: None,
        self_service: true,
        private: false,
        min_notice_days: 0,
        law_ref: Some(law_ref),
    }
}

/// A type that needs the date of its event, `max_days` at most per request.
fn from_event(mut base: TypeDefault, max_days: Option<i32>) -> TypeDefault {
    base.max_days = max_days;
    base.event_rule = EventRule::Required;
    base
}

/// The Saudi defaults (card T-0118 D3–D7, card T-0178 for the types of Art. 113 (2025), 151, 160 and Annex 1 Art. 42).
pub fn default_types() -> Vec<TypeDefault> {
    const FULL: i32 = FULL_PAY_BP;
    let mut marriage = simple(
        "marriage",
        "إجازة زواج",
        "Marriage leave",
        DayCount::Working,
        FULL,
        "Art. 113",
    );
    marriage.max_days = Some(5);
    marriage.event_rule = EventRule::Optional;
    let bereavement = from_event(
        simple(
            "bereavement",
            "إجازة وفاة",
            "Bereavement leave",
            DayCount::Working,
            FULL,
            "Art. 113",
        ),
        Some(5),
    );
    let mut sibling = from_event(
        simple(
            "bereavement_sibling",
            "إجازة وفاة أخ أو أخت",
            "Bereavement leave (brother or sister)",
            DayCount::Working,
            FULL,
            "Art. 113",
        ),
        Some(3),
    );
    sibling.effective_from = M44_EFFECTIVE_FROM;
    let mut paternity = from_event(
        simple(
            "paternity",
            "إجازة مولود",
            "Paternity leave",
            DayCount::Working,
            FULL,
            "Art. 113",
        ),
        Some(3),
    );
    paternity.gender = Some("MALE");
    paternity.event_window_days = Some(PATERNITY_WINDOW_DAYS);
    let female = |mut one: TypeDefault| {
        one.gender = Some("FEMALE");
        one
    };
    let mut maternity = female(from_event(
        simple(
            "maternity",
            "إجازة وضع",
            "Maternity leave",
            DayCount::Calendar,
            FULL,
            "Art. 151(1)",
        ),
        Some(MATERNITY_DAYS),
    ));
    maternity.effective_from = M44_EFFECTIVE_FROM;
    // A start before the birth needs a medical certificate (R-ML-01).
    maternity.paper_after_days = Some(0);
    let mut maternity_unpaid = female(from_event(
        simple(
            "maternity_unpaid",
            "تمديد إجازة الوضع بدون أجر",
            "Maternity extension (unpaid)",
            DayCount::Calendar,
            0,
            "Art. 151(1)",
        ),
        None,
    ));
    maternity_unpaid.effective_from = M44_EFFECTIVE_FROM;
    let mut newborn_care = female(from_event(
        simple(
            "newborn_care",
            "إجازة رعاية مولود مريض أو ذي إعاقة",
            "Care of a sick or disabled newborn",
            DayCount::Calendar,
            FULL,
            "Art. 151(2)",
        ),
        Some(NEWBORN_CARE_DAYS),
    ));
    newborn_care.paper_after_days = Some(0);
    newborn_care.private = true;
    let mut newborn_care_unpaid = female(from_event(
        simple(
            "newborn_care_unpaid",
            "تمديد رعاية المولود بدون أجر",
            "Newborn care extension (unpaid)",
            DayCount::Calendar,
            0,
            "Art. 151(2)",
        ),
        Some(NEWBORN_CARE_DAYS),
    ));
    newborn_care_unpaid.private = true;
    // Only HR records an Iddah leave (R6): there is no religion field, HR chooses the type per case.
    let iddah = |code, name_ar, name_en, pay_bp, max_days| {
        let mut one = female(from_event(
            simple(
                code,
                name_ar,
                name_en,
                DayCount::Calendar,
                pay_bp,
                "Art. 160",
            ),
            max_days,
        ));
        one.self_service = false;
        one.private = true;
        one
    };
    let mut hajj = simple(
        "hajj",
        "إجازة حج",
        "Hajj leave",
        DayCount::Calendar,
        FULL,
        "Art. 114",
    );
    hajj.min_days = Some(10);
    hajj.max_days = Some(15);
    hajj.once_per_employment = true;
    hajj.min_service_days = 730;
    let exam = |code, name_ar, name_en, pay_bp| {
        let mut one = simple(
            code,
            name_ar,
            name_en,
            DayCount::Working,
            pay_bp,
            "Art. 115",
        );
        one.event_rule = EventRule::Optional;
        one.min_notice_days = EXAM_NOTICE_DAYS;
        one
    };
    let mut dialysis = simple(
        "dialysis",
        "إجازة غسيل كلوي",
        "Kidney dialysis day",
        DayCount::Calendar,
        FULL,
        "Annex 1 Art. 42",
    );
    dialysis.paper_after_days = Some(0);
    dialysis.private = true;
    let mut annual = simple(
        "annual",
        "إجازة سنوية",
        "Annual leave",
        DayCount::Working,
        FULL,
        "Arts. 109-111",
    );
    annual.balance_rule = BalanceRule::Accrual;
    annual.accrual = Some((21, 30, 5));
    let mut sick = simple(
        "sick",
        "إجازة مرضية",
        "Sick leave",
        DayCount::Calendar,
        FULL,
        "Art. 117",
    );
    sick.balance_rule = BalanceRule::SickTiers;
    sick.pay_tiers = SICK_TIERS;
    // Every sick leave is proved by a paper (Art. 117, T-0229). Only a company that starts now gets it by itself.
    sick.paper_after_days = Some(0);
    vec![
        annual,
        sick,
        marriage,
        bereavement,
        paternity,
        hajj,
        exam("exam", "إجازة امتحان", "Exam leave", FULL),
        simple(
            "unpaid",
            "إجازة بدون راتب",
            "Unpaid leave",
            DayCount::Calendar,
            0,
            "Art. 116",
        ),
        sibling,
        maternity,
        maternity_unpaid,
        newborn_care,
        newborn_care_unpaid,
        iddah(
            "iddah",
            "إجازة عدة",
            "Iddah leave (4 months and 10 days)",
            FULL,
            Some(IDDAH_DAYS),
        ),
        iddah(
            "iddah_short",
            "إجازة عدة (15 يومًا)",
            "Iddah leave (15 days)",
            FULL,
            Some(IDDAH_SHORT_DAYS),
        ),
        iddah(
            "iddah_unpaid",
            "تمديد العدة بدون أجر",
            "Iddah extension (unpaid)",
            0,
            None,
        ),
        exam(
            "exam_unpaid",
            "إجازة امتحان بدون أجر",
            "Exam leave (unpaid)",
            0,
        ),
        dialysis,
    ]
}

/// The codes that existed before card T-0178 and gain an event rule, a window, a notice or a law reference: a company
/// that has them gets ONE new version from the day it first uses leave after this release (`ensure_setup`).
pub const UPGRADED_CODES: &[&str] = &[
    codes::MARRIAGE,
    codes::BEREAVEMENT,
    codes::PATERNITY,
    codes::EXAM,
];

/// The law version of a statutory code (`None` for any other code).
pub fn statutory(code: &str) -> Option<TypeDefault> {
    default_types().into_iter().find(|one| one.code == code)
}

/// A version of a statutory type as the floor compares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionTerms<'a> {
    pub enabled: bool,
    pub balance_rule: BalanceRule,
    pub day_count: DayCount,
    pub accrual: Option<(i32, i32, i32)>,
    pub pay_tiers: &'a [PayTier],
    pub pay_bp: i32,
    pub min_days: Option<i32>,
    pub max_days: Option<i32>,
    pub once_per_employment: bool,
    pub min_service_days: i32,
    pub gender: Option<&'a str>,
    pub paper_after_days: Option<i32>,
    pub event_window_days: Option<i32>,
    pub min_notice_days: i32,
    pub private: bool,
    pub event_rule: EventRule,
    pub self_service: bool,
    pub max_days_per_year: Option<i32>,
}

/// The statutory floor (T-0178 R9): the fields of `terms` that are less than the law gives for `code`, each to be
/// refused with `BELOW_STATUTORY_MINIMUM`. Empty for a code that is not statutory, and for a version as generous as
/// the law or more. A company may give more days and more pay, count working days where the law counts calendar
/// days, drop a window or a notice, and keep a type for HR to record (`self_service` false). It may not lower days or
/// pay, ask for more service, narrow the gender, ask for a paper the law does not ask for, shorten a window, lengthen
/// a notice, switch the type off, show a private type to everyone, drop the event date the law counts from
/// (REQUIRED, T-0248 q592-2), open a type only HR records to the employee (Iddah, R6, q592-3), or set a yearly limit
/// on a type the law grants per event (every statutory code except `unpaid`, T-0248 S2).
pub fn below_floor(code: &str, terms: &VersionTerms<'_>) -> Vec<&'static str> {
    let Some(law) = statutory(code) else {
        return Vec::new();
    };
    let mut fields = Vec::new();
    if !terms.enabled {
        fields.push("enabled");
    }
    if terms.balance_rule != law.balance_rule {
        fields.push("balance_rule");
    }
    if law.day_count == DayCount::Working && terms.day_count == DayCount::Calendar {
        fields.push("day_count");
    }
    if let (Some((per_year, after, threshold)), Some((own_year, own_after, own_threshold))) =
        (law.accrual, terms.accrual)
    {
        if own_year < per_year {
            fields.push("annual_days");
        }
        if own_after < after {
            fields.push("annual_days_after");
        }
        if own_threshold > threshold {
            fields.push("threshold_years");
        }
    }
    if !law.pay_tiers.is_empty() && !tiers_cover(terms.pay_tiers, law.pay_tiers) {
        fields.push("pay_tiers");
    }
    if terms.pay_bp < law.pay_bp {
        fields.push("pay_bp");
    }
    if terms.min_days.unwrap_or(1) > law.min_days.unwrap_or(1) {
        fields.push("min_days");
    }
    if !at_least(terms.max_days, law.max_days) {
        fields.push("max_days");
    }
    if terms.once_per_employment && !law.once_per_employment {
        fields.push("once_per_employment");
    }
    if terms.min_service_days > law.min_service_days {
        fields.push("min_service_days");
    }
    if terms.gender.is_some() && terms.gender != law.gender {
        fields.push("gender");
    }
    if !at_least(terms.paper_after_days, law.paper_after_days) {
        fields.push("paper_after_days");
    }
    if !at_least(terms.event_window_days, law.event_window_days) {
        fields.push("event_window_days");
    }
    if terms.min_notice_days > law.min_notice_days {
        fields.push("min_notice_days");
    }
    if law.private && !terms.private {
        fields.push("private");
    }
    if law.event_rule == EventRule::Required && terms.event_rule != EventRule::Required {
        fields.push("event_rule");
    }
    if !law.self_service && terms.self_service {
        fields.push("self_service");
    }
    if terms.max_days_per_year.is_some() && law.code != codes::UNPAID {
        fields.push("max_days_per_year");
    }
    fields
}

/// `None` = no limit. A limit of the company is at least the law's: none when the law has none, the same or more when
/// it has one.
fn at_least(own: Option<i32>, law: Option<i32>) -> bool {
    match (own, law) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(own), Some(law)) => own >= law,
    }
}

/// Every day of the law's tiers is paid at least as well by `own`, and `own` holds at least as many days.
fn tiers_cover(own: &[PayTier], law: &[PayTier]) -> bool {
    let per_day = |tiers: &[PayTier]| -> Vec<i32> {
        tiers
            .iter()
            .flat_map(|tier| {
                std::iter::repeat_n(tier.pay_bp, usize::try_from(tier.days).unwrap_or(0))
            })
            .collect()
    };
    let (own, law) = (per_day(own), per_day(law));
    own.len() >= law.len() && own.iter().zip(&law).all(|(own, law)| own >= law)
}

/// How many unpaid days the maternity extension of one birth may hold (R4, TC-ML-02): the month of Art. 151(1) plus
/// the days the 6 mandatory weeks after the birth lack, when the paid leave left after a late birth is shorter.
pub fn maternity_extension_cap(paid_days_from_birth: i64) -> i64 {
    MATERNITY_EXTENSION_DAYS + (MATERNITY_MANDATORY_AFTER_DAYS - paid_days_from_birth).max(0)
}

/// The days of `start..=end` on or after `birth`.
pub fn days_from(birth: NaiveDate, start: NaiveDate, end: NaiveDate) -> i64 {
    calendar_days(start.max(birth), end)
}

/// One default public holiday: a range of days (inclusive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HolidayDefault {
    pub start: (i32, u32, u32),
    pub end: (i32, u32, u32),
    pub code: &'static str,
    pub name_ar: &'static str,
    pub name_en: &'static str,
}

const FITR: (&str, &str, &str) = ("EID_AL_FITR", "عيد الفطر", "Eid al-Fitr");
const ADHA: (&str, &str, &str) = ("EID_AL_ADHA", "عيد الأضحى", "Eid al-Adha");
const FOUNDING: (&str, &str, &str) = ("FOUNDING_DAY", "يوم التأسيس", "Founding Day");
const NATIONAL: (&str, &str, &str) = ("NATIONAL_DAY", "اليوم الوطني", "National Day");

/// Saudi official holidays 2025–2027, one range each: Founding Day (22 Feb), National Day (23 Sep), Eid al-Fitr
/// (4 days from the day after 29 Ramadan) and Eid al-Adha (4 days from the Day of Arafah). The Eid dates are the
/// Umm al-Qura projections: they are seeded as PROPOSED and apply once HR confirms (or corrects) them when the
/// official announcement is out (`/v1/leave/holidays`, T-0254 S4).
pub fn default_holidays() -> Vec<HolidayDefault> {
    let ymd = |day: NaiveDate| (day.year(), day.month(), day.day());
    let range = |(code, name_ar, name_en): (&'static str, &'static str, &'static str),
                 (y, m, d): (i32, u32, u32),
                 days: u64| {
        let first = NaiveDate::from_ymd_opt(y, m, d)?;
        let last = first.checked_add_days(chrono::Days::new(days - 1))?;
        Some(HolidayDefault {
            start: ymd(first),
            end: ymd(last),
            code,
            name_ar,
            name_en,
        })
    };
    let mut ranges: Vec<HolidayDefault> = (2025..=2027)
        .flat_map(|year| {
            [
                range(FOUNDING, (year, 2, 22), 1),
                range(NATIONAL, (year, 9, 23), 1),
            ]
        })
        .chain([
            range(FITR, (2025, 3, 30), 4),
            range(ADHA, (2025, 6, 5), 4),
            range(FITR, (2026, 3, 19), 4),
            range(ADHA, (2026, 5, 26), 4),
            range(FITR, (2027, 3, 9), 4),
            range(ADHA, (2027, 5, 15), 4),
        ])
        .flatten()
        .collect();
    ranges.sort_by_key(|range| range.start);
    ranges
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

/// The dates from `start` to `end` (inclusive) that are work days and not in `holidays` (T-0254 S2). `schedule` tells
/// whether the employee's own schedule makes a date a work day (`Some`), or that no schedule covers it (`None`): then a
/// date is a work day when it is not a `weekend` day (ISO 1 = Monday … 7 = Sunday), as in [`working_days`].
pub fn working_dates(
    start: NaiveDate,
    end: NaiveDate,
    weekend: &[u8],
    holidays: &BTreeSet<NaiveDate>,
    schedule: impl Fn(NaiveDate) -> Option<bool>,
) -> Vec<NaiveDate> {
    start
        .iter_days()
        .take_while(|day| *day <= end)
        .filter(|day| !holidays.contains(day))
        .filter(|day| {
            schedule(*day).unwrap_or_else(|| !weekend.contains(&iso_weekday(day.weekday())))
        })
        .collect()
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
/// - `approved` = (start date, hundredths of a day taken) of approved requests (a half day takes
///   50, T-0253); a request belongs to the service year its start date falls in;
/// - a negative balance is never raised, only a positive one above the cap is cut.
pub fn forfeited_x100(
    hire_date: NaiveDate,
    until: NaiveDate,
    accrual: Accrual,
    cap_x100: i64,
    opening_x100: i64,
    approved: &[(NaiveDate, i64)],
) -> i64 {
    forfeited_by_schedule_x100(
        hire_date,
        until,
        &RateSchedule::of_accrual(hire_date, accrual),
        cap_x100,
        opening_x100,
        approved,
    )
}

/// Hundredths of a day as the days of a message: 300 = "3", 250 = "2.5", 25 = "0.25".
pub fn days_text(x100: i64) -> String {
    let (whole, part) = (x100 / 100, (x100 % 100).abs());
    let sign = if x100 < 0 && whole == 0 { "-" } else { "" };
    match part {
        0 => format!("{whole}"),
        part if part % 10 == 0 => format!("{sign}{whole}.{}", part / 10),
        part => format!("{sign}{whole}.{part:02}"),
    }
}

/// [`forfeited_x100`] with the days earned read from a [`RateSchedule`] (T-0252 S1: the entitlement per employee).
pub fn forfeited_by_schedule_x100(
    hire_date: NaiveDate,
    until: NaiveDate,
    schedule: &RateSchedule,
    cap_x100: i64,
    opening_x100: i64,
    approved: &[(NaiveDate, i64)],
) -> i64 {
    year_ends(
        &YearEndInput {
            hire_date,
            until,
            schedule,
            year: BalanceYear::JoiningDate,
            cap_x100,
            opening_x100,
            approved,
        },
        &BTreeMap::new(),
    )
    .iter()
    .map(|one| one.lapsed_x100)
    .sum()
}

/// How the leave years of a balance are cut (T-0252 S3): from the hire date's anniversary (the service year, as the
/// carry-over cap counted before), from 1 January, or from a day of the year (`month` 1–12, `day` valid in that month,
/// at most 28 in February, so every year has it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BalanceYear {
    JoiningDate,
    Calendar,
    Custom { month: u32, day: u32 },
}

impl BalanceYear {
    /// A custom start the rule accepts (see [`BalanceYear`]).
    pub fn custom(month: u32, day: u32) -> Option<Self> {
        let last = match month {
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => return None,
        };
        (1..=last)
            .contains(&day)
            .then_some(BalanceYear::Custom { month, day })
    }

    /// The first day of the leave year after the one `day` falls in (the hire date for a day before it); the first
    /// year runs from the hire date to the first start after it. `NaiveDate::MAX` when out of range.
    pub fn next_start(self, hire_date: NaiveDate, day: NaiveDate) -> NaiveDate {
        if day < hire_date {
            return hire_date;
        }
        let (month, day_of_month) = match self {
            BalanceYear::JoiningDate => return next_service_year_start(hire_date, day),
            BalanceYear::Calendar => (1, 1),
            BalanceYear::Custom { month, day } => (month, day),
        };
        let this_year = NaiveDate::from_ymd_opt(day.year(), month, day_of_month);
        match this_year {
            Some(start) if start > day => start,
            _ => day
                .year()
                .checked_add(1)
                .and_then(|year| NaiveDate::from_ymd_opt(year, month, day_of_month))
                .unwrap_or(NaiveDate::MAX),
        }
    }
}

/// What happens to a balance at the end of its leave year (T-0252 S3): everything is carried, up to a number of days
/// is carried, or nothing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YearEndRule {
    CarryAll,
    CarryUpTo { days: u32 },
    Reset,
}

impl YearEndRule {
    /// The most a balance keeps at a year end, hundredths of a day.
    pub fn cap_x100(self) -> i64 {
        match self {
            YearEndRule::CarryAll => i64::MAX,
            YearEndRule::CarryUpTo { days } => i64::from(days) * 100,
            YearEndRule::Reset => 0,
        }
    }
}

/// The unit a balance walk counts in (T-0152 S2). Stored values, API fields and every `_x100` function are
/// [`DayUnit::Hundredths`]: the accrual is floored to a hundredth of a day. [`DayUnit::Exact`] keeps what that floor
/// drops: one unit is 1/36500 of a day (a hundredth of a day / 365), in which a day of service at any whole rate is
/// a whole number. Money that is paid for days (the leave encashment of a settlement) is calculated from the exact
/// days and rounded once, on the money.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayUnit {
    Hundredths,
    Exact,
}

impl DayUnit {
    /// How many of this unit make a hundredth of a day.
    pub const fn per_hundredth(self) -> i64 {
        match self {
            DayUnit::Hundredths => 1,
            DayUnit::Exact => DAYS_PER_YEAR,
        }
    }

    /// How many of this unit make a day.
    pub const fn per_day(self) -> i64 {
        100 * self.per_hundredth()
    }
}

/// The facts a year-end computation reads ([`year_ends`]).
#[derive(Debug, Clone, Copy)]
pub struct YearEndInput<'a> {
    pub hire_date: NaiveDate,
    /// Year ends up to and including this day count.
    pub until: NaiveDate,
    pub schedule: &'a RateSchedule,
    pub year: BalanceYear,
    pub cap_x100: i64,
    /// Counts at the hire date (adjustments, and used days that no request explains).
    pub opening_x100: i64,
    /// (start date, hundredths of a day taken) of approved requests (T-0253: a half day takes 50); a request belongs
    /// to the leave year its start falls in.
    pub approved: &'a [(NaiveDate, i64)],
}

/// One leave year end: what the balance held, and what lapsed (the rest was carried).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct YearEnd {
    /// The first day of the next leave year.
    pub date: NaiveDate,
    pub held_x100: i64,
    pub lapsed_x100: i64,
}

/// Every year end of a balance up to `until`, oldest first (T-0252 S3; the carry-over cap of T-0118b generalised).
/// At each one, whatever the balance holds above `cap_x100` lapses; a negative balance is never raised.
///
/// `recorded` = the year ends the daily job already wrote (date → lapsed hundredths): they are history. Their dates
/// cut the years up to the last of them, whatever the year setting says today, and their lapsed days stand as written
/// (a later change of the rule, the year or the entitlement never rewrites a written year end). After the last
/// recorded one, the years follow `year`.
pub fn year_ends(input: &YearEndInput<'_>, recorded: &BTreeMap<NaiveDate, i64>) -> Vec<YearEnd> {
    year_ends_in(input, recorded, DayUnit::Hundredths)
}

/// [`year_ends`] counted in `unit`: the same walk, the one implementation. The input and `recorded` stay in
/// hundredths of a day (they are stored so); `held_x100` and `lapsed_x100` of the result are in `unit`. With
/// [`DayUnit::Hundredths`] this is [`year_ends`] itself.
pub fn year_ends_in(
    input: &YearEndInput<'_>,
    recorded: &BTreeMap<NaiveDate, i64>,
    unit: DayUnit,
) -> Vec<YearEnd> {
    let scale = unit.per_hundredth();
    let cap = input.cap_x100.saturating_mul(scale);
    let accrued_to = |date: NaiveDate| input.schedule.accrued_in(unit, input.hire_date, date);
    let mut out = Vec::new();
    let mut held = input.opening_x100 * scale;
    let mut year_start = input.hire_date;
    loop {
        let next = recorded
            .range((
                std::ops::Bound::Excluded(year_start),
                std::ops::Bound::Unbounded,
            ))
            .next()
            .map_or_else(
                || input.year.next_start(input.hire_date, year_start),
                |(date, _)| *date,
            );
        if next > input.until || next == NaiveDate::MAX || next <= year_start {
            break;
        }
        let used: i64 = input
            .approved
            .iter()
            .filter(|(start, _)| *start >= year_start && *start < next)
            .map(|(_, taken_x100)| *taken_x100)
            .sum();
        held += accrued_to(next) - accrued_to(year_start) - used * scale;
        let lapsed = recorded.get(&next).map_or_else(
            || if held > cap { held - cap } else { 0 },
            |written| *written * scale,
        );
        out.push(YearEnd {
            date: next,
            held_x100: held,
            lapsed_x100: lapsed,
        });
        held -= lapsed;
        year_start = next;
    }
    out
}

/// The anniversary `years` after `hire_date` (`NaiveDate::MAX` when out of range or negative).
fn anniversary(hire_date: NaiveDate, years: i32) -> NaiveDate {
    u32::try_from(years)
        .ok()
        .and_then(|years| hire_date.checked_add_months(Months::new(years.saturating_mul(12))))
        .unwrap_or(NaiveDate::MAX)
}

/// The first day of the service year after the one `day` falls in: the first anniversary of `hire_date` later than
/// `day` (the hire date itself for a day before it). `NaiveDate::MAX` when out of range. The leave year of the
/// carry-over cap ([`forfeited_x100`]) and of T-0252 S2 `FULL_YEAR`.
pub fn next_service_year_start(hire_date: NaiveDate, day: NaiveDate) -> NaiveDate {
    if day < hire_date {
        return hire_date;
    }
    let mut years = (day.year() - hire_date.year()).max(0);
    loop {
        let next = anniversary(hire_date, years);
        if next > day {
            return next;
        }
        if next == NaiveDate::MAX {
            return next;
        }
        years += 1;
    }
}

/// The annual leave the law gives (Art. 109): 21 days a year, 30 from the fifth anniversary of the hire date on. Read
/// from the statutory default of `annual`, so the floor and the seeded type can never disagree.
pub fn annual_floor() -> Accrual {
    let (per_year, per_year_after, threshold_years) = statutory("annual")
        .and_then(|annual| annual.accrual)
        .unwrap_or((21, 30, 5));
    Accrual {
        per_year,
        per_year_after,
        threshold_years,
    }
}

/// The days a year an accrual gives on `day` of the service that started on `hire_date`.
pub fn accrual_rate_on(hire_date: NaiveDate, accrual: Accrual, day: NaiveDate) -> i32 {
    if day >= anniversary(hire_date, accrual.threshold_years) {
        accrual.per_year_after
    } else {
        accrual.per_year
    }
}

/// The annual entitlement an employee holds from `from` on (T-0252 S1): a number of days a year, raised to
/// `upgrade_days` from the `upgrade_after_years` anniversary of the hire date on, when the company's upgrade by service
/// applies to him.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeldEntitlement {
    pub from: NaiveDate,
    pub days_per_year: i32,
    /// (after years, days a year).
    pub upgrade: Option<(i32, i32)>,
}

impl HeldEntitlement {
    /// The days a year this entitlement gives on `day`, before the legal floor.
    pub fn days_on(&self, hire_date: NaiveDate, day: NaiveDate) -> i32 {
        match self.upgrade {
            Some((years, days)) if day >= anniversary(hire_date, years) => days,
            _ => self.days_per_year,
        }
    }

    /// Below the law on `day` (Art. 109): fewer days a year than the floor gives for the service on that day.
    pub fn below_floor_on(&self, hire_date: NaiveDate, day: NaiveDate) -> bool {
        self.days_on(hire_date, day) < accrual_rate_on(hire_date, annual_floor(), day)
    }
}

/// The days a year earned on every day of a service (T-0252 S1): `pieces[i].1` from `pieces[i].0` up to the next piece,
/// the first piece starting on the hire date. Sorted by date, one piece per date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateSchedule {
    pieces: Vec<(NaiveDate, i32)>,
}

impl RateSchedule {
    /// One accrual of a type version: `per_year` until the threshold anniversary, `per_year_after` from it on.
    pub fn of_accrual(hire_date: NaiveDate, accrual: Accrual) -> Self {
        let mut pieces = vec![(hire_date, accrual.per_year)];
        let from = anniversary(hire_date, accrual.threshold_years);
        if from != NaiveDate::MAX {
            pieces.push((from.max(hire_date), accrual.per_year_after));
        }
        RateSchedule::normalized(pieces)
    }

    /// The annual leave of an employee with his entitlements (`held`, any order): before the first one (or with none)
    /// the type version (`type_accrual`), as before T-0252; from an entitlement on its days a year, never fewer than the
    /// law gives for the service on that day ([`annual_floor`]). An entitlement dated before the hire date counts from
    /// the hire date; of two on the same day the later in `held` wins.
    pub fn of_entitlements(
        hire_date: NaiveDate,
        type_accrual: Accrual,
        held: &[HeldEntitlement],
    ) -> Self {
        if held.is_empty() {
            return RateSchedule::of_accrual(hire_date, type_accrual);
        }
        let floor = annual_floor();
        let mut held: Vec<HeldEntitlement> = held
            .iter()
            .map(|one| HeldEntitlement {
                from: one.from.max(hire_date),
                ..*one
            })
            .collect();
        held.sort_by_key(|one| one.from);
        let mut breaks = vec![
            hire_date,
            anniversary(hire_date, type_accrual.threshold_years),
            anniversary(hire_date, floor.threshold_years),
        ];
        for one in &held {
            breaks.push(one.from);
            if let Some((years, _)) = one.upgrade {
                breaks.push(anniversary(hire_date, years));
            }
        }
        breaks.retain(|day| *day != NaiveDate::MAX && *day >= hire_date);
        breaks.sort_unstable();
        breaks.dedup();
        let pieces = breaks
            .into_iter()
            .map(|day| {
                let rate = match held.iter().rev().find(|one| one.from <= day) {
                    None => accrual_rate_on(hire_date, type_accrual, day),
                    Some(one) => one
                        .days_on(hire_date, day)
                        .max(accrual_rate_on(hire_date, floor, day)),
                };
                (day, rate)
            })
            .collect();
        RateSchedule::normalized(pieces)
    }

    /// Sorted, one piece per date (the last one given wins), neighbours with the same rate merged.
    fn normalized(mut pieces: Vec<(NaiveDate, i32)>) -> Self {
        pieces.sort_by_key(|(day, _)| *day);
        let mut out: Vec<(NaiveDate, i32)> = Vec::with_capacity(pieces.len());
        for (day, rate) in pieces {
            match out.last_mut() {
                Some(last) if last.0 == day => last.1 = rate,
                _ => out.push((day, rate)),
            }
        }
        out.dedup_by(|next, previous| next.1 == previous.1);
        RateSchedule { pieces: out }
    }

    /// The days a year earned on `day` (0 before the first piece).
    pub fn rate_on(&self, day: NaiveDate) -> i32 {
        self.pieces
            .iter()
            .rev()
            .find(|(from, _)| *from <= day)
            .map_or(0, |(_, rate)| *rate)
    }

    /// Does this schedule earn fewer days a year than `other` on any day from `from` on? Both are steps, so the start
    /// of every piece of either (and `from`) is checked (T-0252 q651-4).
    pub fn below_on_or_after(&self, other: &RateSchedule, from: NaiveDate) -> bool {
        std::iter::once(from)
            .chain(
                self.pieces
                    .iter()
                    .chain(&other.pieces)
                    .map(|(day, _)| *day)
                    .filter(|day| *day > from),
            )
            .any(|day| self.rate_on(day) < other.rate_on(day))
    }

    /// Days earned (hundredths) from `hire_date` up to `as_of`, exclusive, as [`accrued_x100`] counts them: every
    /// day of service at its rate / 365, one integer floor at the end. For [`RateSchedule::of_accrual`] the result
    /// equals [`accrued_x100`].
    pub fn accrued_x100(&self, hire_date: NaiveDate, as_of: NaiveDate) -> i64 {
        self.accrued_in(DayUnit::Hundredths, hire_date, as_of)
    }

    /// [`RateSchedule::accrued_x100`] counted in `unit`: [`DayUnit::Exact`] is the same sum before its floor
    /// (days × rate × 100, in 1/36500 of a day), so `accrued_in(Exact) / 365`, floored, is `accrued_x100`.
    pub fn accrued_in(&self, unit: DayUnit, hire_date: NaiveDate, as_of: NaiveDate) -> i64 {
        let mut numerator = 0i64;
        for (i, (from, rate)) in self.pieces.iter().enumerate() {
            let to = self.pieces.get(i + 1).map_or(as_of, |(next, _)| *next);
            let start = (*from).max(hire_date);
            let end = to.min(as_of);
            let days = (end - start).num_days().max(0);
            numerator += days * i64::from(*rate) * 100;
        }
        match unit {
            DayUnit::Hundredths => numerator / DAYS_PER_YEAR,
            DayUnit::Exact => numerator,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    /// T-0152 S2: the exact unit is the same walk before its floor. Over many hire dates and days: the exact
    /// accrual floored to a hundredth is the accrual everybody reads; a year-end walk without a cap gives the
    /// same lapses (none) and a held amount that floors to the hundredths; with a cap, what is held after the cut
    /// is the cap in both units.
    #[test]
    fn the_exact_unit_floors_to_the_hundredths() {
        let per_hundredth = DayUnit::Exact.per_hundredth();
        assert_eq!(
            (DayUnit::Hundredths.per_day(), DayUnit::Exact.per_day()),
            (100, 36_500)
        );
        let recorded = BTreeMap::new();
        let mut checked = 0;
        for hire_step in 0..40 {
            let hire = date(2015, 1, 1) + chrono::Days::new(hire_step * 97);
            let schedule = RateSchedule::of_accrual(hire, annual_floor());
            for step in 0..120 {
                let as_of = hire + chrono::Days::new(step * 37 + hire_step);
                let exact = schedule.accrued_in(DayUnit::Exact, hire, as_of);
                let x100 = schedule.accrued_x100(hire, as_of);
                assert_eq!(schedule.accrued_in(DayUnit::Hundredths, hire, as_of), x100);
                assert_eq!(exact.div_euclid(per_hundredth), x100, "{hire} {as_of}");
                for cap_x100 in [i64::MAX, 3_000] {
                    let input = YearEndInput {
                        hire_date: hire,
                        until: as_of,
                        schedule: &schedule,
                        year: BalanceYear::JoiningDate,
                        cap_x100,
                        opening_x100: 250,
                        approved: &[(hire + chrono::Days::new(200), 700)],
                    };
                    let hundredths = year_ends_in(&input, &recorded, DayUnit::Hundredths);
                    assert_eq!(hundredths, year_ends(&input, &recorded));
                    let exact = year_ends_in(&input, &recorded, DayUnit::Exact);
                    assert_eq!(exact.len(), hundredths.len());
                    for (e, h) in exact.iter().zip(&hundredths) {
                        assert_eq!(e.date, h.date);
                        if cap_x100 == i64::MAX {
                            assert_eq!((e.lapsed_x100, h.lapsed_x100), (0, 0));
                            assert_eq!(e.held_x100.div_euclid(per_hundredth), h.held_x100);
                        } else if h.lapsed_x100 > 0 {
                            assert_eq!(h.held_x100 - h.lapsed_x100, cap_x100);
                            assert_eq!(e.held_x100 - e.lapsed_x100, cap_x100 * per_hundredth);
                        }
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 1_000);
    }

    /// What is written at a year end stands in both units (it is stored in hundredths).
    #[test]
    fn a_recorded_lapse_is_the_same_days_in_the_exact_unit() {
        let hire = date(2020, 1, 1);
        let schedule = RateSchedule::of_accrual(hire, annual_floor());
        let input = YearEndInput {
            hire_date: hire,
            until: date(2022, 6, 1),
            schedule: &schedule,
            year: BalanceYear::JoiningDate,
            cap_x100: 3_000,
            opening_x100: 0,
            approved: &[],
        };
        let first = year_ends(&input, &BTreeMap::new())[0].date;
        let recorded = BTreeMap::from([(first, 123)]);
        let exact = year_ends_in(&input, &recorded, DayUnit::Exact);
        assert_eq!(exact[0].lapsed_x100, 123 * DayUnit::Exact.per_hundredth());
        assert_eq!(year_ends(&input, &recorded)[0].lapsed_x100, 123);
    }

    #[test]
    fn a_schedule_of_one_accrual_counts_as_before() {
        let hire = date(2019, 3, 17);
        let accrual = Accrual {
            per_year: 21,
            per_year_after: 30,
            threshold_years: 5,
        };
        let schedule = RateSchedule::of_accrual(hire, accrual);
        for as_of in [
            date(2019, 3, 17),
            date(2019, 1, 1),
            date(2020, 3, 17),
            date(2024, 3, 16),
            date(2024, 3, 17),
            date(2024, 3, 18),
            date(2031, 7, 1),
        ] {
            assert_eq!(
                schedule.accrued_x100(hire, as_of),
                accrued_x100(hire, as_of, 21, 30, 5),
                "{as_of}"
            );
        }
        // Without entitlements, the employee schedule is the type's.
        assert_eq!(RateSchedule::of_entitlements(hire, accrual, &[]), schedule);
    }

    #[test]
    fn leave_years_start_on_the_anniversary_on_1_january_or_on_a_chosen_day() {
        let hire = date(2024, 6, 10);
        let custom = BalanceYear::custom(4, 1).unwrap();
        assert_eq!(BalanceYear::custom(2, 29), None);
        assert_eq!(BalanceYear::custom(13, 1), None);
        assert_eq!(BalanceYear::custom(4, 31), None);
        for (year, day, next) in [
            (
                BalanceYear::JoiningDate,
                date(2024, 6, 10),
                date(2025, 6, 10),
            ),
            (BalanceYear::Calendar, date(2024, 6, 10), date(2025, 1, 1)),
            (BalanceYear::Calendar, date(2025, 1, 1), date(2026, 1, 1)),
            (BalanceYear::Calendar, date(2025, 12, 31), date(2026, 1, 1)),
            (custom, date(2024, 6, 10), date(2025, 4, 1)),
            (custom, date(2025, 3, 31), date(2025, 4, 1)),
            (custom, date(2025, 4, 1), date(2026, 4, 1)),
            (BalanceYear::Calendar, date(2024, 1, 1), hire),
        ] {
            assert_eq!(year.next_start(hire, day), next, "{year:?} {day}");
        }
    }

    #[test]
    fn year_ends_carry_up_to_a_cap_reset_or_carry_all_and_keep_what_was_written() {
        let hire = date(2024, 1, 1);
        let schedule = RateSchedule::of_accrual(hire, annual_floor());
        let approved = [(date(2024, 3, 1), 500)];
        let input = |year, cap_x100| YearEndInput {
            hire_date: hire,
            until: date(2026, 6, 30),
            schedule: &schedule,
            year,
            cap_x100,
            opening_x100: 0,
            approved: &approved,
        };
        let none = BTreeMap::new();
        // Calendar years from a 1 January hire: 2025-01-01 and 2026-01-01. 2024 has 366 days: 21 × 366 / 365.
        let earned_2024 = schedule.accrued_x100(hire, date(2025, 1, 1));
        let earned_2025 = schedule.accrued_x100(hire, date(2026, 1, 1)) - earned_2024;
        let up_to_10 = year_ends(
            &input(
                BalanceYear::Calendar,
                YearEndRule::CarryUpTo { days: 10 }.cap_x100(),
            ),
            &none,
        );
        assert_eq!(up_to_10.len(), 2);
        assert_eq!(up_to_10[0].date, date(2025, 1, 1));
        assert_eq!(up_to_10[0].held_x100, earned_2024 - 500);
        assert_eq!(up_to_10[0].lapsed_x100, earned_2024 - 500 - 1000);
        assert_eq!(up_to_10[1].held_x100, 1000 + earned_2025);
        assert_eq!(up_to_10[1].lapsed_x100, earned_2025);
        let reset = year_ends(
            &input(BalanceYear::Calendar, YearEndRule::Reset.cap_x100()),
            &none,
        );
        assert_eq!(reset[0].lapsed_x100, earned_2024 - 500);
        assert_eq!(reset[1].lapsed_x100, earned_2025);
        let all = year_ends(
            &input(BalanceYear::Calendar, YearEndRule::CarryAll.cap_x100()),
            &none,
        );
        assert!(all.iter().all(|one| one.lapsed_x100 == 0));
        // A written year end stands: its date and its lapsed days, even after the company moved to calendar years.
        let written = BTreeMap::from([(date(2025, 1, 1), 300)]);
        let kept = year_ends(&input(BalanceYear::JoiningDate, 0), &written);
        assert_eq!(kept[0].lapsed_x100, 300);
        assert_eq!(kept[1].date, date(2026, 1, 1));
        assert_eq!(kept[1].held_x100, earned_2024 - 500 - 300 + earned_2025);
        // The joining-date year is what the carry-over cap counted before (T-0118b).
        let by_service = year_ends(&input(BalanceYear::JoiningDate, 1000), &none);
        assert_eq!(
            by_service.iter().map(|one| one.lapsed_x100).sum::<i64>(),
            forfeited_by_schedule_x100(
                hire,
                date(2026, 6, 30),
                &schedule,
                1000,
                0,
                &[(date(2024, 3, 1), 500)]
            )
        );
    }

    #[test]
    fn the_next_service_year_starts_on_the_first_later_anniversary() {
        let hire = date(2019, 3, 17);
        assert_eq!(next_service_year_start(hire, date(2019, 1, 1)), hire);
        assert_eq!(next_service_year_start(hire, hire), date(2020, 3, 17));
        assert_eq!(
            next_service_year_start(hire, date(2026, 3, 16)),
            date(2026, 3, 17)
        );
        assert_eq!(
            next_service_year_start(hire, date(2026, 3, 17)),
            date(2027, 3, 17)
        );
        assert_eq!(
            next_service_year_start(hire, date(2026, 12, 31)),
            date(2027, 3, 17)
        );
        // 29 February: the anniversary falls on 28 February in a common year (as the carry-over cap counts).
        let leap = date(2024, 2, 29);
        assert_eq!(
            next_service_year_start(leap, date(2025, 1, 10)),
            date(2025, 2, 28)
        );
    }

    #[test]
    fn a_schedule_below_another_is_found_on_any_later_step() {
        let hire = date(2019, 3, 17);
        let from = date(2026, 1, 1);
        let generous_type = RateSchedule::of_accrual(
            hire,
            Accrual {
                per_year: 30,
                per_year_after: 30,
                threshold_years: 5,
            },
        );
        let law_type = RateSchedule::of_accrual(hire, annual_floor());
        let held = |days, upgrade| {
            RateSchedule::of_entitlements(
                hire,
                annual_floor(),
                &[HeldEntitlement {
                    from,
                    days_per_year: days,
                    upgrade,
                }],
            )
        };
        // 21 days (raised to the law's 30 after five years) is not below a type of 30 from day one: equal from `from`.
        assert!(!held(21, None).below_on_or_after(&generous_type, from));
        // A newcomer: 21 days until his fifth year is below a type of 30 from day one.
        let newcomer = date(2025, 6, 1);
        let generous_for_newcomer = RateSchedule::of_accrual(
            newcomer,
            Accrual {
                per_year: 30,
                per_year_after: 30,
                threshold_years: 5,
            },
        );
        let default_for_newcomer = RateSchedule::of_entitlements(
            newcomer,
            annual_floor(),
            &[HeldEntitlement {
                from,
                days_per_year: 21,
                upgrade: None,
            }],
        );
        assert!(default_for_newcomer.below_on_or_after(&generous_for_newcomer, from));
        // 26 days (raised to the law's 30 after five years) is never below the law's type.
        assert!(!held(26, None).below_on_or_after(&law_type, from));
        // Before `from` does not count: the type's earlier days are not compared.
        assert!(!held(35, None).below_on_or_after(&generous_type, from));
        // A later step of the other is found: 40 a year against a type that rises to 45 after ten years.
        let rising_type = RateSchedule::of_accrual(
            hire,
            Accrual {
                per_year: 30,
                per_year_after: 45,
                threshold_years: 10,
            },
        );
        assert!(held(40, None).below_on_or_after(&rising_type, from));
    }

    #[test]
    fn an_entitlement_counts_from_its_date_and_never_below_the_law() {
        let hire = date(2020, 1, 1);
        let law = annual_floor();
        assert_eq!(
            (law.per_year, law.per_year_after, law.threshold_years),
            (21, 30, 5)
        );
        // 26 days from 2022-01-01; the law's 30 from the fifth anniversary (2025-01-01) on.
        let held = [HeldEntitlement {
            from: date(2022, 1, 1),
            days_per_year: 26,
            upgrade: None,
        }];
        let schedule = RateSchedule::of_entitlements(hire, law, &held);
        assert_eq!(schedule.rate_on(date(2021, 6, 1)), 21);
        assert_eq!(schedule.rate_on(date(2022, 1, 1)), 26);
        assert_eq!(schedule.rate_on(date(2024, 12, 31)), 26);
        assert_eq!(schedule.rate_on(date(2025, 1, 1)), 30);
        let first = (date(2022, 1, 1) - hire).num_days();
        let second = (date(2023, 1, 1) - date(2022, 1, 1)).num_days();
        assert_eq!(
            schedule.accrued_x100(hire, date(2023, 1, 1)),
            (first * 2100 + second * 2600) / 365
        );
        // Dated before the hire date: from the hire date.
        let early = [HeldEntitlement {
            from: date(2010, 1, 1),
            days_per_year: 26,
            upgrade: None,
        }];
        assert_eq!(
            RateSchedule::of_entitlements(hire, law, &early).rate_on(hire),
            26
        );
    }

    #[test]
    fn the_upgrade_by_service_starts_on_its_anniversary() {
        let hire = date(2020, 1, 1);
        let held = [HeldEntitlement {
            from: hire,
            days_per_year: 21,
            upgrade: Some((3, 30)),
        }];
        let schedule = RateSchedule::of_entitlements(hire, annual_floor(), &held);
        assert_eq!(schedule.rate_on(date(2022, 12, 31)), 21);
        assert_eq!(schedule.rate_on(date(2023, 1, 1)), 30);
        assert!(!held[0].below_floor_on(hire, date(2026, 1, 1)));
        // 26 without an upgrade is below the law after five years.
        let plain = HeldEntitlement {
            from: hire,
            days_per_year: 26,
            upgrade: None,
        };
        assert!(!plain.below_floor_on(hire, date(2024, 12, 31)));
        assert!(plain.below_floor_on(hire, date(2025, 1, 1)));
        // A later entitlement replaces an earlier one; same day: the last one given.
        let two = [
            plain,
            HeldEntitlement {
                from: date(2021, 1, 1),
                days_per_year: 35,
                upgrade: None,
            },
        ];
        let schedule = RateSchedule::of_entitlements(hire, annual_floor(), &two);
        assert_eq!(schedule.rate_on(date(2020, 6, 1)), 26);
        assert_eq!(schedule.rate_on(date(2021, 6, 1)), 35);
        assert_eq!(schedule.rate_on(date(2030, 6, 1)), 35);
    }

    #[test]
    fn forfeiture_by_schedule_equals_the_type_accrual() {
        let hire = date(2018, 5, 2);
        let accrual = annual_floor();
        let approved = [(date(2019, 7, 1), 1000), (date(2023, 2, 1), 500)];
        assert_eq!(
            forfeited_by_schedule_x100(
                hire,
                date(2026, 12, 1),
                &RateSchedule::of_accrual(hire, accrual),
                1000,
                500,
                &approved
            ),
            forfeited_x100(hire, date(2026, 12, 1), accrual, 1000, 500, &approved)
        );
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
    fn working_dates_follow_the_schedule_and_fall_back_to_the_weekend() {
        // 2026-03-14 is a Saturday, 2026-03-21 the next Saturday; Saudi weekend Friday (5) + Saturday (6).
        let weekend = [5, 6];
        let none = BTreeSet::new();
        let days = |from: u32, to: u32| (from..=to).map(|d| date(2026, 3, d)).collect::<Vec<_>>();
        // No schedule at all: the weekend rule, the same as `working_days`.
        let plain = working_dates(
            date(2026, 3, 14),
            date(2026, 3, 21),
            &weekend,
            &none,
            |_| None,
        );
        assert_eq!(plain, days(15, 19));
        assert_eq!(
            i64::try_from(plain.len()).unwrap(),
            working_days(date(2026, 3, 14), date(2026, 3, 21), &weekend, &none)
        );
        // A six-day schedule (Saturday to Thursday): Saturdays count, Friday does not.
        let six = |day: NaiveDate| Some(iso_weekday(day.weekday()) != 5);
        let mut expected = days(14, 19);
        expected.push(date(2026, 3, 21));
        assert_eq!(
            working_dates(date(2026, 3, 14), date(2026, 3, 21), &weekend, &none, six),
            expected
        );
        // The schedule covers only 14–16: the other dates follow the weekend rule; a holiday never counts.
        let partial =
            |day: NaiveDate| (day <= date(2026, 3, 16)).then(|| iso_weekday(day.weekday()) != 5);
        let eid: BTreeSet<_> = [date(2026, 3, 18)].into_iter().collect();
        assert_eq!(
            working_dates(
                date(2026, 3, 14),
                date(2026, 3, 21),
                &weekend,
                &eid,
                partial
            ),
            vec![
                date(2026, 3, 14),
                date(2026, 3, 15),
                date(2026, 3, 16),
                date(2026, 3, 17),
                date(2026, 3, 19)
            ]
        );
        // A rest day of the schedule on a weekday does not count.
        let rest = |day: NaiveDate| Some(day != date(2026, 3, 17));
        assert_eq!(
            working_dates(date(2026, 3, 16), date(2026, 3, 17), &weekend, &none, rest),
            vec![date(2026, 3, 16)]
        );
        assert!(
            working_dates(
                date(2026, 3, 21),
                date(2026, 3, 20),
                &weekend,
                &none,
                |_| None
            )
            .is_empty()
        );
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
                "unpaid",
                "bereavement_sibling",
                "maternity",
                "maternity_unpaid",
                "newborn_care",
                "newborn_care_unpaid",
                "iddah",
                "iddah_short",
                "iddah_unpaid",
                "exam_unpaid",
                "dialysis",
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
        assert_eq!(holidays.len(), 3 * 2 + 6, "one range per holiday and year");
        let days: BTreeSet<_> = holidays
            .iter()
            .flat_map(|h| {
                let day = |(y, m, d)| NaiveDate::from_ymd_opt(y, m, d).unwrap();
                day(h.start)
                    .iter_days()
                    .take_while(move |date| *date <= day(h.end))
            })
            .collect();
        assert_eq!(days.len(), 3 * 2 + 6 * 4, "no day in two ranges");
        let ymd = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        assert!(days.contains(&ymd(2026, 3, 22)) && days.contains(&ymd(2026, 9, 23)));
        let fitr = holidays
            .iter()
            .find(|h| h.code == "EID_AL_FITR" && h.start.0 == 2026)
            .unwrap();
        assert_eq!((fitr.start, fitr.end), ((2026, 3, 19), (2026, 3, 22)));
    }

    /// One row per statutory type (card T-0178 "one test per type"): days per request, pay, day count, who, event.
    #[test]
    fn every_statutory_type_has_the_days_and_pay_of_the_law() {
        use EventRule::{None as NoEvent, Optional, Required};
        type Row = (
            &'static str,
            Option<i32>,
            i32,
            DayCount,
            Option<&'static str>,
            EventRule,
            bool,
            bool,
        );
        let full = FULL_PAY_BP;
        let rows: [Row; 18] = [
            // code, max days, pay, day count, gender, event, self service, private
            (
                "annual",
                None,
                full,
                DayCount::Working,
                None,
                NoEvent,
                true,
                false,
            ),
            (
                "sick",
                None,
                full,
                DayCount::Calendar,
                None,
                NoEvent,
                true,
                false,
            ),
            (
                "marriage",
                Some(5),
                full,
                DayCount::Working,
                None,
                Optional,
                true,
                false,
            ),
            (
                "bereavement",
                Some(5),
                full,
                DayCount::Working,
                None,
                Required,
                true,
                false,
            ),
            (
                "paternity",
                Some(3),
                full,
                DayCount::Working,
                Some("MALE"),
                Required,
                true,
                false,
            ),
            (
                "hajj",
                Some(15),
                full,
                DayCount::Calendar,
                None,
                NoEvent,
                true,
                false,
            ),
            (
                "exam",
                None,
                full,
                DayCount::Working,
                None,
                Optional,
                true,
                false,
            ),
            (
                "unpaid",
                None,
                0,
                DayCount::Calendar,
                None,
                NoEvent,
                true,
                false,
            ),
            (
                "bereavement_sibling",
                Some(3),
                full,
                DayCount::Working,
                None,
                Required,
                true,
                false,
            ),
            (
                "maternity",
                Some(84),
                full,
                DayCount::Calendar,
                Some("FEMALE"),
                Required,
                true,
                false,
            ),
            (
                "maternity_unpaid",
                None,
                0,
                DayCount::Calendar,
                Some("FEMALE"),
                Required,
                true,
                false,
            ),
            (
                "newborn_care",
                Some(30),
                full,
                DayCount::Calendar,
                Some("FEMALE"),
                Required,
                true,
                true,
            ),
            (
                "newborn_care_unpaid",
                Some(30),
                0,
                DayCount::Calendar,
                Some("FEMALE"),
                Required,
                true,
                true,
            ),
            (
                "iddah",
                Some(130),
                full,
                DayCount::Calendar,
                Some("FEMALE"),
                Required,
                false,
                true,
            ),
            (
                "iddah_short",
                Some(15),
                full,
                DayCount::Calendar,
                Some("FEMALE"),
                Required,
                false,
                true,
            ),
            (
                "iddah_unpaid",
                None,
                0,
                DayCount::Calendar,
                Some("FEMALE"),
                Required,
                false,
                true,
            ),
            (
                "exam_unpaid",
                None,
                0,
                DayCount::Working,
                None,
                Optional,
                true,
                false,
            ),
            (
                "dialysis",
                None,
                full,
                DayCount::Calendar,
                None,
                NoEvent,
                true,
                true,
            ),
        ];
        assert_eq!(rows.len(), default_types().len());
        for (code, max_days, pay_bp, day_count, gender, event_rule, self_service, private) in rows {
            let one = statutory(code).unwrap_or_else(|| panic!("{code} is seeded"));
            assert_eq!(
                (
                    one.max_days,
                    one.pay_bp,
                    one.day_count,
                    one.gender,
                    one.event_rule
                ),
                (max_days, pay_bp, day_count, gender, event_rule),
                "{code}"
            );
            assert_eq!(
                (one.self_service, one.private),
                (self_service, private),
                "{code}"
            );
            assert!(
                one.law_ref
                    .is_some_and(|text| (1..=60).contains(&text.len())),
                "{code}"
            );
        }
        let get = |code| statutory(code).unwrap();
        assert_eq!(get("paternity").event_window_days, Some(7));
        assert_eq!(
            (
                get("exam").min_notice_days,
                get("exam_unpaid").min_notice_days
            ),
            (15, 15)
        );
        for code in ["maternity", "newborn_care", "dialysis", "sick"] {
            assert_eq!(get(code).paper_after_days, Some(0), "{code}: paper always");
        }
        for code in ["bereavement_sibling", "maternity", "maternity_unpaid"] {
            assert_eq!(get(code).effective_from, M44_EFFECTIVE_FROM, "{code}");
        }
        assert_eq!(get("annual").effective_from, DEFAULTS_EFFECTIVE_FROM);
        // Every statutory default is at its own floor.
        for one in default_types() {
            assert_eq!(
                below_floor(one.code, &terms_of(&one)),
                Vec::<&str>::new(),
                "{}",
                one.code
            );
        }
    }

    fn terms_of(one: &TypeDefault) -> VersionTerms<'static> {
        VersionTerms {
            enabled: true,
            balance_rule: one.balance_rule,
            day_count: one.day_count,
            accrual: one.accrual,
            pay_tiers: one.pay_tiers,
            pay_bp: one.pay_bp,
            min_days: one.min_days,
            max_days: one.max_days,
            once_per_employment: one.once_per_employment,
            min_service_days: one.min_service_days,
            gender: one.gender,
            paper_after_days: one.paper_after_days,
            event_window_days: one.event_window_days,
            min_notice_days: one.min_notice_days,
            private: one.private,
            event_rule: one.event_rule,
            self_service: one.self_service,
            max_days_per_year: None,
        }
    }

    /// R9, per field: each change below the law is refused on that field, each change above it is allowed.
    #[test]
    fn the_statutory_floor_refuses_less_than_the_law() {
        fn law(code: &str) -> VersionTerms<'static> {
            terms_of(&statutory(code).unwrap())
        }
        let below = |code: &str, change: &dyn Fn(&mut VersionTerms<'static>)| {
            let mut terms = law(code);
            change(&mut terms);
            below_floor(code, &terms)
        };
        // Lowering `bereavement_sibling` to 2 days (the card's acceptance case).
        assert_eq!(
            below("bereavement_sibling", &|t| t.max_days = Some(2)),
            ["max_days"]
        );
        assert_eq!(
            below("bereavement_sibling", &|t| t.max_days = Some(4)),
            Vec::<&str>::new()
        );
        assert_eq!(
            below("bereavement_sibling", &|t| t.max_days = None),
            Vec::<&str>::new()
        );
        assert_eq!(below("unpaid", &|t| t.max_days = Some(300)), ["max_days"]);
        assert_eq!(below("maternity", &|t| t.pay_bp = 5_000), ["pay_bp"]);
        assert_eq!(
            below("marriage", &|t| t.day_count = DayCount::Calendar),
            ["day_count"]
        );
        assert_eq!(
            below("maternity", &|t| t.day_count = DayCount::Working),
            Vec::<&str>::new()
        );
        assert_eq!(
            below("annual", &|t| t.accrual = Some((20, 30, 5))),
            ["annual_days"]
        );
        assert_eq!(
            below("annual", &|t| t.accrual = Some((21, 28, 5))),
            ["annual_days_after"]
        );
        assert_eq!(
            below("annual", &|t| t.accrual = Some((21, 30, 6))),
            ["threshold_years"]
        );
        assert_eq!(
            below("annual", &|t| t.accrual = Some((30, 30, 2))),
            Vec::<&str>::new()
        );
        assert_eq!(
            below("annual", &|t| t.balance_rule = BalanceRule::None),
            ["balance_rule"]
        );
        const LOWER: &[PayTier] = &[
            PayTier {
                days: 30,
                pay_bp: FULL_PAY_BP,
            },
            PayTier {
                days: 60,
                pay_bp: 5_000,
            },
            PayTier {
                days: 30,
                pay_bp: 0,
            },
        ];
        const SHORTER: &[PayTier] = &[
            PayTier {
                days: 30,
                pay_bp: FULL_PAY_BP,
            },
            PayTier {
                days: 60,
                pay_bp: 7_500,
            },
        ];
        const BETTER: &[PayTier] = &[
            PayTier {
                days: 90,
                pay_bp: FULL_PAY_BP,
            },
            PayTier {
                days: 60,
                pay_bp: 0,
            },
        ];
        assert_eq!(below("sick", &|t| t.pay_tiers = LOWER), ["pay_tiers"]);
        assert_eq!(below("sick", &|t| t.pay_tiers = SHORTER), ["pay_tiers"]);
        assert_eq!(below("sick", &|t| t.pay_tiers = BETTER), Vec::<&str>::new());
        assert_eq!(below("hajj", &|t| t.min_days = Some(12)), ["min_days"]);
        assert_eq!(below("hajj", &|t| t.min_days = Some(5)), Vec::<&str>::new());
        assert_eq!(
            below("hajj", &|t| t.min_service_days = 1000),
            ["min_service_days"]
        );
        assert_eq!(
            below("hajj", &|t| t.min_service_days = 365),
            Vec::<&str>::new()
        );
        assert_eq!(
            below("exam", &|t| t.once_per_employment = true),
            ["once_per_employment"]
        );
        assert_eq!(below("marriage", &|t| t.gender = Some("MALE")), ["gender"]);
        assert_eq!(
            below("paternity", &|t| t.gender = Some("FEMALE")),
            ["gender"]
        );
        assert_eq!(below("paternity", &|t| t.gender = None), Vec::<&str>::new());
        assert_eq!(
            below("marriage", &|t| t.paper_after_days = Some(3)),
            ["paper_after_days"]
        );
        assert_eq!(
            below("maternity", &|t| t.paper_after_days = Some(3)),
            Vec::<&str>::new()
        );
        assert_eq!(
            below("paternity", &|t| t.event_window_days = Some(5)),
            ["event_window_days"]
        );
        assert_eq!(
            below("paternity", &|t| t.event_window_days = None),
            Vec::<&str>::new()
        );
        assert_eq!(
            below("exam", &|t| t.min_notice_days = 30),
            ["min_notice_days"]
        );
        assert_eq!(
            below("exam", &|t| t.min_notice_days = 0),
            Vec::<&str>::new()
        );
        assert_eq!(below("iddah", &|t| t.private = false), ["private"]);
        assert_eq!(below("iddah", &|t| t.max_days = Some(128)), ["max_days"]);
        assert_eq!(below("sick", &|t| t.enabled = false), ["enabled"]);
        // Several at once: every field is named.
        assert_eq!(
            below("maternity", &|t| {
                t.max_days = Some(70);
                t.pay_bp = 0;
            }),
            ["pay_bp", "max_days"]
        );
        // T-0248 q592-2: the event date the law counts from stays REQUIRED.
        for code in ["maternity", "iddah", "paternity"] {
            assert_eq!(
                below(code, &|t| t.event_rule = EventRule::None),
                ["event_rule"],
                "{code}"
            );
            assert_eq!(
                below(code, &|t| t.event_rule = EventRule::Optional),
                ["event_rule"],
                "{code}"
            );
        }
        assert_eq!(
            below("marriage", &|t| t.event_rule = EventRule::None),
            Vec::<&str>::new()
        );
        assert_eq!(
            below("annual", &|t| t.event_rule = EventRule::Required),
            Vec::<&str>::new()
        );
        // T-0248 q592-3: the Iddah types stay with HR (R6); another type may still become HR-only (Q-L5 open).
        for code in ["iddah", "iddah_short", "iddah_unpaid"] {
            assert_eq!(
                below(code, &|t| t.self_service = true),
                ["self_service"],
                "{code}"
            );
        }
        assert_eq!(
            below("maternity", &|t| t.self_service = false),
            Vec::<&str>::new()
        );
        // T-0248 S2: a yearly limit only on unpaid leave (Art. 116); every other statutory leave is per event.
        assert_eq!(
            below("unpaid", &|t| t.max_days_per_year = Some(20)),
            Vec::<&str>::new()
        );
        for one in default_types().iter().filter(|one| one.code != "unpaid") {
            assert_eq!(
                below(one.code, &|t| t.max_days_per_year = Some(366)),
                ["max_days_per_year"],
                "{}",
                one.code
            );
        }
        // A code that is not statutory has no floor.
        assert_eq!(
            below_floor("co_event_day", &law("unpaid")),
            Vec::<&str>::new()
        );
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
        let taken = [(date(2022, 3, 1), 1000)];
        assert_eq!(forfeited_x100(hire, until, annual, 3000, 0, &taken), 200);
        // A request starting ON the anniversary belongs to the new year.
        let on_anniversary = [(date(2022, 1, 1), 500)];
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
        let used = [(date(2026, 12, 13), 200)];
        let forfeited = forfeited_x100(hire, until, annual, 3000, 1000, &used);
        assert_eq!(forfeited, 17_513);
        assert_eq!(accrued + 1000 - 200 - forfeited, 2800);
    }

    #[test]
    fn half_days_sum_without_drift_over_a_year() {
        // T-0253: 24 half days in a leave year take exactly 12 days, and 2 halves equal 1 whole day at a year end.
        let hire = date(2024, 1, 1);
        let schedule = RateSchedule::of_accrual(hire, annual_floor());
        let ends = |approved: &[(NaiveDate, i64)]| {
            year_ends(
                &YearEndInput {
                    hire_date: hire,
                    until: date(2025, 1, 1),
                    schedule: &schedule,
                    year: BalanceYear::JoiningDate,
                    cap_x100: 0,
                    opening_x100: 0,
                    approved,
                },
                &BTreeMap::new(),
            )
        };
        let none = ends(&[])[0].held_x100;
        let halves: Vec<(NaiveDate, i64)> = (1..=12)
            .flat_map(|month| [(date(2024, month, 5), 50), (date(2024, month, 20), 50)])
            .collect();
        assert_eq!(ends(&halves)[0].held_x100, none - 1200);
        let two_halves = [(date(2024, 3, 3), 50), (date(2024, 3, 3), 50)];
        let one_day = [(date(2024, 3, 3), 100)];
        assert_eq!(ends(&two_halves), ends(&one_day));
        assert_eq!(ends(&[(date(2024, 3, 3), 50)])[0].held_x100, none - 50);
    }

    #[test]
    fn days_text_shows_halves() {
        assert_eq!(days_text(300), "3");
        assert_eq!(days_text(250), "2.5");
        assert_eq!(days_text(50), "0.5");
        assert_eq!(days_text(25), "0.25");
        assert_eq!(days_text(0), "0");
    }
}
