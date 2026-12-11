//! The common biometric export file (ZKTeco-style attendance log), parsed with the `csv` crate.
//!
//! One punch per line: `employee code, timestamp, direction` — or `employee code, date, time,
//! direction`. Separator `,` `;` or TAB (from the first line). The first line may be a header (it
//! is skipped when its timestamp does not parse). Timestamps are local Saudi time
//! (`YYYY-MM-DD HH:MM[:SS]`, also `T` instead of the space, `/` instead of `-`, or `DD/MM/YYYY`),
//! or RFC 3339 with an offset. Direction: `IN` / `OUT`, `I` / `O`, `0` (check-in) / `1`
//! (check-out), `CHECK IN` / `CHECK OUT`, `C/IN` / `C/OUT`, `ENTRY` / `EXIT` (any case).
//!
//! Errors name the LINE and a code only — never the line's content (personal data).

use chrono::{DateTime, NaiveDateTime, Utc};
use serde::Serialize;

use crate::compute::{PunchDirection, local_instant};

/// Most lines one file may have.
pub const MAX_LINES: usize = 20_000;

/// One valid line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPunch {
    /// 1-based line number in the file.
    pub line: u64,
    pub employee_code: String,
    pub at: DateTime<Utc>,
    pub direction: PunchDirection,
}

/// One refused line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LineError {
    /// 1-based line number in the file.
    pub line: u64,
    /// `MISSING_COLUMNS`, `INVALID_EMPLOYEE_CODE`, `INVALID_TIMESTAMP`, `INVALID_DIRECTION`,
    /// `UNREADABLE`, `UNKNOWN_EMPLOYEE`, `FUTURE_TIMESTAMP`, `OUT_OF_SCOPE`.
    pub code: String,
}

impl LineError {
    pub fn new(line: u64, code: &str) -> Self {
        LineError {
            line,
            code: code.to_owned(),
        }
    }
}

/// The parsed file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedFile {
    pub punches: Vec<ParsedPunch>,
    pub errors: Vec<LineError>,
    /// More than [`MAX_LINES`] lines (nothing is parsed then).
    pub too_long: bool,
}

pub fn parse(text: &str) -> ParsedFile {
    let mut file = ParsedFile::default();
    if text.lines().filter(|l| !l.trim().is_empty()).count() > MAX_LINES {
        file.too_long = true;
        return file;
    }
    let first = text.lines().next().unwrap_or_default();
    let delimiter = if first.contains(',') {
        b','
    } else if first.contains(';') {
        b';'
    } else {
        b'\t'
    };
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .trim(csv::Trim::All)
        .delimiter(delimiter)
        .from_reader(text.as_bytes());
    let mut first_record = true;
    for record in reader.records() {
        let is_first = std::mem::replace(&mut first_record, false);
        let record = match record {
            Ok(record) => record,
            Err(error) => {
                let line = error.position().map_or(0, csv::Position::line);
                file.errors.push(LineError::new(line, "UNREADABLE"));
                continue;
            }
        };
        let line = record.position().map_or(0, csv::Position::line);
        let fields: Vec<&str> = record.iter().collect();
        if fields.iter().all(|f| f.is_empty()) {
            continue;
        }
        let (code, timestamp, direction) = match fields.as_slice() {
            [code, stamp, direction] => (*code, (*stamp).to_owned(), *direction),
            [code, date, time, direction, ..] => (*code, format!("{date} {time}"), *direction),
            _ => {
                if !is_first {
                    file.errors.push(LineError::new(line, "MISSING_COLUMNS"));
                }
                continue;
            }
        };
        let Some(at) = parse_timestamp(&timestamp) else {
            if !is_first {
                file.errors.push(LineError::new(line, "INVALID_TIMESTAMP"));
            }
            continue;
        };
        if !is_employee_code(code) {
            file.errors
                .push(LineError::new(line, "INVALID_EMPLOYEE_CODE"));
            continue;
        }
        let Some(direction) = parse_direction(direction) else {
            file.errors.push(LineError::new(line, "INVALID_DIRECTION"));
            continue;
        };
        file.punches.push(ParsedPunch {
            line,
            employee_code: code.to_owned(),
            at,
            direction,
        });
    }
    file
}

/// The people module's employee code format `^[A-Za-z0-9_-]{1,30}$`.
pub fn is_employee_code(code: &str) -> bool {
    (1..=30).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

const LOCAL_FORMATS: &[&str] = &[
    "%Y-%m-%d %H:%M:%S",
    "%Y-%m-%d %H:%M",
    "%Y-%m-%dT%H:%M:%S",
    "%Y-%m-%dT%H:%M",
    "%Y/%m/%d %H:%M:%S",
    "%Y/%m/%d %H:%M",
    "%d/%m/%Y %H:%M:%S",
    "%d/%m/%Y %H:%M",
];

/// A local Saudi timestamp in one of the export formats, or RFC 3339 with an offset.
pub fn parse_timestamp(text: &str) -> Option<DateTime<Utc>> {
    let text = text.trim();
    if let Ok(instant) = DateTime::parse_from_rfc3339(text) {
        return Some(instant.with_timezone(&Utc));
    }
    LOCAL_FORMATS.iter().find_map(|format| {
        NaiveDateTime::parse_from_str(text, format)
            .ok()
            .map(|local| local_instant(local.date(), local.time()))
    })
}

pub fn parse_direction(text: &str) -> Option<PunchDirection> {
    let normalized: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
        .flat_map(char::to_lowercase)
        .collect();
    match normalized.as_str() {
        "in" | "i" | "0" | "checkin" | "c/in" | "entry" => Some(PunchDirection::In),
        "out" | "o" | "1" | "checkout" | "c/out" | "exit" => Some(PunchDirection::Out),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, NaiveTime};

    use super::*;

    fn local(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> DateTime<Utc> {
        local_instant(
            NaiveDate::from_ymd_opt(y, mo, d).unwrap(),
            NaiveTime::from_hms_opt(h, mi, s).unwrap(),
        )
    }

    #[test]
    fn reads_the_common_export_with_a_header() {
        let file = parse(
            "Employee Code,Timestamp,Direction\n\
             E001,2026-11-01 07:58:12,IN\n\
             E001,2026-11-01 17:02:00,OUT\n\
             E002,2026/11/01 08:20,0\n\
             E002,01/11/2026 16:45,1\n\
             \n\
             E003,2026-11-01T08:00:00+03:00,Check In\n",
        );
        assert_eq!(file.errors, Vec::new());
        assert_eq!(file.punches.len(), 5);
        assert_eq!(file.punches[0].line, 2);
        assert_eq!(file.punches[0].employee_code, "E001");
        assert_eq!(file.punches[0].at, local(2026, 11, 1, 7, 58, 12));
        assert_eq!(file.punches[1].direction, PunchDirection::Out);
        assert_eq!(file.punches[2].direction, PunchDirection::In);
        assert_eq!(file.punches[3].at, local(2026, 11, 1, 16, 45, 0));
        assert_eq!(file.punches[4].at, local(2026, 11, 1, 8, 0, 0));
    }

    #[test]
    fn date_and_time_in_two_columns_and_other_separators() {
        let file = parse("E001;2026-11-02;08:05;C/In\nE001;2026-11-02;17:00;C/Out\n");
        assert_eq!(file.errors, Vec::new());
        assert_eq!(file.punches.len(), 2);
        assert_eq!(file.punches[1].at, local(2026, 11, 2, 17, 0, 0));
        let tabbed = parse("E9\t2026-11-02 08:05\tin\n");
        assert_eq!(tabbed.punches.len(), 1);
    }

    #[test]
    fn bad_lines_are_reported_by_line_and_code_only() {
        let file = parse(
            "E001,2026-11-01 08:00,IN\n\
             E001,yesterday,IN\n\
             E 001,2026-11-01 08:00,IN\n\
             E001,2026-11-01 08:00,sideways\n\
             E001\n",
        );
        assert_eq!(file.punches.len(), 1);
        assert_eq!(
            file.errors,
            vec![
                LineError::new(2, "INVALID_TIMESTAMP"),
                LineError::new(3, "INVALID_EMPLOYEE_CODE"),
                LineError::new(4, "INVALID_DIRECTION"),
                LineError::new(5, "MISSING_COLUMNS"),
            ]
        );
        let serialized = serde_json::to_string(&file.errors).unwrap();
        assert!(!serialized.contains("sideways") && !serialized.contains("yesterday"));
    }

    #[test]
    fn too_many_lines_parse_nothing() {
        let text = "E1,2026-11-01 08:00,IN\n".repeat(MAX_LINES + 1);
        let file = parse(&text);
        assert!(file.too_long);
        assert!(file.punches.is_empty());
    }
}
