//! Civil-date types (CONSTRAINTS §6). Instants live in [`crate::instant`].
//!
//! - Civil dates (birth, contract start, iqama expiry, leave day) are [`CivilDate`], stored as DATE.
//! - When the source document is Hijri, the Hijri value is ALSO kept as entered, with
//!   [`CalendarSource::Hijri`] ([`RecordedDate`]). It is never derived by round-trip conversion.
//!
//! Wire format (decided in T-0010, published in contracts/openapi.yaml):
//! - `CivilDate`  → `"2027-03-01"` (Gregorian, ISO 8601 `YYYY-MM-DD`, OpenAPI `format: date`)
//! - `HijriDate`  → `"1448-09-23"` (Umm al-Qura `YYYY-MM-DD`, same shape, NO `format: date`)
//! - `RecordedDate` → `{"gregorian": "2027-03-01", "hijri": "1448-09-23" | null, "calendar_source": "HIJRI" | "GREGORIAN"}`
//!
//! Hijri ↔ Gregorian conversion (Umm al-Qura) is NOT done here; it belongs to T-0012.

use std::fmt;
use std::str::FromStr;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

/// A Gregorian calendar date with no time and no time zone. Serialized as `"YYYY-MM-DD"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CivilDate(NaiveDate);

impl CivilDate {
    pub fn from_ymd(year: i32, month: u32, day: u32) -> Option<Self> {
        NaiveDate::from_ymd_opt(year, month, day).map(CivilDate)
    }

    pub const fn from_naive(date: NaiveDate) -> Self {
        CivilDate(date)
    }

    pub const fn as_naive(&self) -> NaiveDate {
        self.0
    }

    pub fn year(&self) -> i32 {
        self.0.year()
    }

    pub fn month(&self) -> u32 {
        self.0.month()
    }

    pub fn day(&self) -> u32 {
        self.0.day()
    }
}

impl fmt::Display for CivilDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.format("%Y-%m-%d"))
    }
}

impl FromStr for CivilDate {
    type Err = chrono::ParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").map(CivilDate)
    }
}

/// Which calendar the source document used. API enum codes are UPPER_SNAKE (ADR-0005).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CalendarSource {
    Gregorian,
    Hijri,
}

/// Lowest and highest Hijri years accepted (covers dates on documents in use today).
pub const HIJRI_YEAR_MIN: u16 = 1300;
pub const HIJRI_YEAR_MAX: u16 = 1600;

/// Regular expression of the Hijri wire format (also published in the contract). The year part
/// accepts exactly `HIJRI_YEAR_MIN..=HIJRI_YEAR_MAX` (1300–1600); a test checks every year.
pub const HIJRI_DATE_PATTERN: &str =
    "^(1[3-5][0-9]{2}|1600)-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|30)$";

/// A Hijri (Umm al-Qura) date exactly as written on a document. Serialized as `"YYYY-MM-DD"`.
/// Only the structural range is checked here (month 1–12, day 1–30); whether day 30 exists in a
/// given month needs the Umm al-Qura table and is checked by the conversion module (T-0012).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct HijriDate {
    year: u16,
    month: u8,
    day: u8,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum HijriDateError {
    #[error("hijri date must have the form YYYY-MM-DD")]
    InvalidFormat,
    #[error("hijri year must be between {HIJRI_YEAR_MIN} and {HIJRI_YEAR_MAX}")]
    YearOutOfRange,
    #[error("hijri month must be between 1 and 12")]
    MonthOutOfRange,
    #[error("hijri day must be between 1 and 30")]
    DayOutOfRange,
}

impl HijriDate {
    pub fn new(year: u16, month: u8, day: u8) -> Result<Self, HijriDateError> {
        if !(HIJRI_YEAR_MIN..=HIJRI_YEAR_MAX).contains(&year) {
            return Err(HijriDateError::YearOutOfRange);
        }
        if !(1..=12).contains(&month) {
            return Err(HijriDateError::MonthOutOfRange);
        }
        if !(1..=30).contains(&day) {
            return Err(HijriDateError::DayOutOfRange);
        }
        Ok(HijriDate { year, month, day })
    }

    pub const fn year(&self) -> u16 {
        self.year
    }

    pub const fn month(&self) -> u8 {
        self.month
    }

    pub const fn day(&self) -> u8 {
        self.day
    }
}

impl fmt::Display for HijriDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl FromStr for HijriDate {
    type Err = HijriDateError;

    /// Accepts exactly `YYYY-MM-DD` (ASCII digits, zero-padded), then checks the ranges.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let bytes = value.as_bytes();
        let shape_ok = bytes.len() == 10
            && bytes[4] == b'-'
            && bytes[7] == b'-'
            && bytes
                .iter()
                .enumerate()
                .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit());
        if !shape_ok {
            return Err(HijriDateError::InvalidFormat);
        }
        let number = |range: std::ops::Range<usize>| value[range].parse::<u16>();
        let (Ok(year), Ok(month), Ok(day)) = (number(0..4), number(5..7), number(8..10)) else {
            return Err(HijriDateError::InvalidFormat);
        };
        let month = u8::try_from(month).map_err(|_| HijriDateError::MonthOutOfRange)?;
        let day = u8::try_from(day).map_err(|_| HijriDateError::DayOutOfRange)?;
        HijriDate::new(year, month, day)
    }
}

impl TryFrom<String> for HijriDate {
    type Error = HijriDateError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl From<HijriDate> for String {
    fn from(date: HijriDate) -> Self {
        date.to_string()
    }
}

/// A civil date taken from a document: always the Gregorian value (for calculations and
/// queries), plus the Hijri value as written when the source calendar was Hijri.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RecordedDateParts", into = "RecordedDateParts")]
pub struct RecordedDate {
    gregorian: CivilDate,
    hijri: Option<HijriDate>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RecordedDateError {
    #[error("calendar_source is HIJRI but no hijri value was given")]
    MissingHijriValue,
    #[error("calendar_source is GREGORIAN but a hijri value was given")]
    UnexpectedHijriValue,
}

impl RecordedDate {
    /// The source document was Gregorian.
    pub const fn gregorian(date: CivilDate) -> Self {
        RecordedDate {
            gregorian: date,
            hijri: None,
        }
    }

    /// The source document was Hijri. `gregorian` is the converted value (from T-0012's
    /// converter or a trusted source), `as_written` is kept unchanged.
    pub const fn hijri(gregorian: CivilDate, as_written: HijriDate) -> Self {
        RecordedDate {
            gregorian,
            hijri: Some(as_written),
        }
    }

    pub const fn civil_date(&self) -> CivilDate {
        self.gregorian
    }

    pub const fn hijri_as_written(&self) -> Option<HijriDate> {
        self.hijri
    }

    pub const fn calendar_source(&self) -> CalendarSource {
        match self.hijri {
            Some(_) => CalendarSource::Hijri,
            None => CalendarSource::Gregorian,
        }
    }
}

/// The wire shape of [`RecordedDate`]. `hijri` is always sent (null for Gregorian sources) and
/// is REQUIRED on input: a missing key is an error, not a silent null (contract `required`).
#[derive(Serialize, Deserialize)]
pub(crate) struct RecordedDateParts {
    pub(crate) gregorian: CivilDate,
    #[serde(deserialize_with = "required_nullable")]
    pub(crate) hijri: Option<HijriDate>,
    pub(crate) calendar_source: CalendarSource,
}

/// With `deserialize_with`, serde no longer treats a missing `Option` field as `None`, so the
/// key must be present; its value may still be `null`.
fn required_nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

impl TryFrom<RecordedDateParts> for RecordedDate {
    type Error = RecordedDateError;

    fn try_from(parts: RecordedDateParts) -> Result<Self, Self::Error> {
        match (parts.calendar_source, parts.hijri) {
            (CalendarSource::Gregorian, None) => Ok(RecordedDate::gregorian(parts.gregorian)),
            (CalendarSource::Hijri, Some(hijri)) => Ok(RecordedDate::hijri(parts.gregorian, hijri)),
            (CalendarSource::Hijri, None) => Err(RecordedDateError::MissingHijriValue),
            (CalendarSource::Gregorian, Some(_)) => Err(RecordedDateError::UnexpectedHijriValue),
        }
    }
}

impl From<RecordedDate> for RecordedDateParts {
    fn from(date: RecordedDate) -> Self {
        RecordedDateParts {
            gregorian: date.gregorian,
            hijri: date.hijri,
            calendar_source: date.calendar_source(),
        }
    }
}

/// The Umm al-Qura (Saudi official) Hijri date of a Gregorian day, computed with `icu_calendar`
/// (ICU4X: the same table family the web package `@datropix/date-utils` reads through `Intl`, so
/// the server and the screens agree). `None` outside the supported years
/// (`HIJRI_YEAR_MIN`–`HIJRI_YEAR_MAX`, 1300–1600 AH): the caller then shows the Gregorian date only.
/// A Hijri value recorded as written is never converted: use the stored value.
pub fn to_hijri(date: NaiveDate) -> Option<HijriDate> {
    let month = u8::try_from(date.month()).ok()?;
    let day = u8::try_from(date.day()).ok()?;
    let iso = icu_calendar::Date::try_new_iso(date.year(), month, day).ok()?;
    let hijri = iso.to_calendar(icu_calendar::cal::Hijri::new_umm_al_qura());
    let year = u16::try_from(hijri.year().extended_year()).ok()?;
    HijriDate::new(year, hijri.month().ordinal, hijri.day_of_month().0).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same pairs as `packages/date-utils/test/hijri.test.ts` (T-0012): web and server agree.
    #[test]
    fn to_hijri_matches_the_umm_al_qura_table_of_the_web_package() {
        let pairs = [
            ((1882, 11, 12), "1300-01-01"),
            ((1999, 4, 17), "1420-01-01"),
            ((2018, 9, 11), "1440-01-01"),
            ((2023, 7, 19), "1445-01-01"),
            ((2024, 3, 11), "1445-09-01"),
            ((2024, 4, 10), "1445-10-01"),
            ((2024, 7, 7), "1446-01-01"),
            ((2025, 3, 1), "1446-09-01"),
            ((2025, 6, 26), "1447-01-01"),
            ((2026, 12, 3), "1448-06-23"),
            ((2174, 11, 25), "1600-12-30"),
        ];
        for ((year, month, day), hijri) in pairs {
            let date = NaiveDate::from_ymd_opt(year, month, day).unwrap();
            assert_eq!(
                to_hijri(date).map(|h| h.to_string()).as_deref(),
                Some(hijri),
                "{date}"
            );
        }
        // Outside 1300–1600 AH: no Hijri form.
        assert_eq!(
            to_hijri(NaiveDate::from_ymd_opt(1882, 11, 11).unwrap()),
            None
        );
        assert_eq!(
            to_hijri(NaiveDate::from_ymd_opt(2174, 11, 26).unwrap()),
            None
        );
    }

    #[test]
    fn civil_date_parses_and_formats_iso() {
        let date: CivilDate = "2026-02-28".parse().unwrap();
        assert_eq!(date, CivilDate::from_ymd(2026, 2, 28).unwrap());
        assert_eq!(date.to_string(), "2026-02-28");
        assert_eq!(serde_json::to_string(&date).unwrap(), "\"2026-02-28\"");
        assert!("2026-02-30".parse::<CivilDate>().is_err());
        assert!(CivilDate::from_ymd(2026, 13, 1).is_none());
    }

    #[test]
    fn hijri_date_validates_structure() {
        assert!(HijriDate::new(1448, 9, 30).is_ok());
        let cases = [
            ((1448, 0, 1), HijriDateError::MonthOutOfRange),
            ((1448, 13, 1), HijriDateError::MonthOutOfRange),
            ((1448, 1, 0), HijriDateError::DayOutOfRange),
            ((1448, 1, 31), HijriDateError::DayOutOfRange),
            ((1299, 1, 1), HijriDateError::YearOutOfRange),
            ((1601, 1, 1), HijriDateError::YearOutOfRange),
        ];
        for ((year, month, day), expected) in cases {
            assert_eq!(HijriDate::new(year, month, day), Err(expected));
        }
    }

    #[test]
    fn hijri_wire_format_is_a_padded_string() {
        let date = HijriDate::new(1448, 9, 3).unwrap();
        assert_eq!(serde_json::to_string(&date).unwrap(), "\"1448-09-03\"");
        assert_eq!(
            serde_json::from_str::<HijriDate>("\"1448-09-03\"").unwrap(),
            date
        );
        let rejected = [
            ("\"1448-9-3\"", HijriDateError::InvalidFormat),
            ("\"1448/09/03\"", HijriDateError::InvalidFormat),
            ("\"14480903\"", HijriDateError::InvalidFormat),
            ("\"1448-09-03 \"", HijriDateError::InvalidFormat),
            ("\"١٤٤٨-٠٩-٠٣\"", HijriDateError::InvalidFormat),
            ("\"1448-13-01\"", HijriDateError::MonthOutOfRange),
            ("\"1448-09-31\"", HijriDateError::DayOutOfRange),
            ("\"1299-01-01\"", HijriDateError::YearOutOfRange),
        ];
        for (json, expected) in rejected {
            let text: String = serde_json::from_str(json).unwrap();
            assert_eq!(text.parse::<HijriDate>(), Err(expected), "{json}");
            assert!(serde_json::from_str::<HijriDate>(json).is_err(), "{json}");
        }
        assert!(serde_json::from_str::<HijriDate>(r#"{"year":1448,"month":9,"day":3}"#).is_err());
    }

    #[test]
    fn hijri_pattern_and_parser_accept_exactly_the_same_values() {
        // The published pattern (contract) and the server parser must never disagree (T-0031).
        let pattern = regex::Regex::new(HIJRI_DATE_PATTERN).unwrap();
        let mut samples: Vec<String> = (1000..=1999).map(|y| format!("{y}-06-15")).collect();
        for month in 0..=13 {
            samples.push(format!("1448-{month:02}-01"));
        }
        for day in 0..=32 {
            samples.push(format!("1448-01-{day:02}"));
        }
        samples.extend(["1448-1-01", "1448-01-1", "1448/01/01", " 1448-01-01"].map(String::from));
        for sample in samples {
            assert_eq!(
                pattern.is_match(&sample),
                sample.parse::<HijriDate>().is_ok(),
                "pattern and parser disagree on {sample}"
            );
        }
    }

    #[test]
    fn recorded_date_requires_the_hijri_key() {
        // `hijri` is required (null allowed): a missing key is rejected, not read as null.
        let missing = r#"{"gregorian":"2027-03-01","calendar_source":"GREGORIAN"}"#;
        let error = serde_json::from_str::<RecordedDate>(missing).unwrap_err();
        assert!(
            error.to_string().contains("missing field `hijri`"),
            "{error}"
        );
        let missing_hijri_source = r#"{"gregorian":"2027-03-01","calendar_source":"HIJRI"}"#;
        assert!(serde_json::from_str::<RecordedDate>(missing_hijri_source).is_err());
    }

    #[test]
    fn recorded_date_keeps_hijri_as_written() {
        let gregorian = CivilDate::from_ymd(2027, 3, 1).unwrap();
        let hijri = HijriDate::new(1448, 9, 23).unwrap();
        let recorded = RecordedDate::hijri(gregorian, hijri);
        assert_eq!(recorded.calendar_source(), CalendarSource::Hijri);
        let json = serde_json::to_value(recorded).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "gregorian": "2027-03-01",
                "hijri": "1448-09-23",
                "calendar_source": "HIJRI"
            })
        );
        assert_eq!(
            serde_json::from_value::<RecordedDate>(json).unwrap(),
            recorded
        );
    }

    #[test]
    fn recorded_gregorian_date_sends_hijri_as_null() {
        let recorded = RecordedDate::gregorian(CivilDate::from_ymd(2027, 3, 1).unwrap());
        assert_eq!(
            serde_json::to_value(recorded).unwrap(),
            serde_json::json!({"gregorian": "2027-03-01", "hijri": null, "calendar_source": "GREGORIAN"})
        );
    }

    #[test]
    fn recorded_date_rejects_inconsistent_source() {
        let missing = r#"{"gregorian":"2027-03-01","hijri":null,"calendar_source":"HIJRI"}"#;
        assert!(serde_json::from_str::<RecordedDate>(missing).is_err());
        let unexpected =
            r#"{"gregorian":"2027-03-01","hijri":"1448-09-23","calendar_source":"GREGORIAN"}"#;
        assert!(serde_json::from_str::<RecordedDate>(unexpected).is_err());
        let plain = r#"{"gregorian":"2027-03-01","hijri":null,"calendar_source":"GREGORIAN"}"#;
        let parsed = serde_json::from_str::<RecordedDate>(plain).unwrap();
        assert_eq!(parsed.calendar_source(), CalendarSource::Gregorian);
        assert_eq!(parsed.hijri_as_written(), None);
    }
}
