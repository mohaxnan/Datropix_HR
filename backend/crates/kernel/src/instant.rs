//! Instants: when something happened (CONSTRAINTS §6: TIMESTAMPTZ in UTC).
//!
//! Wire format (decided in T-0010, published in contracts/openapi.yaml): RFC 3339 in UTC with
//! millisecond precision and a `Z` suffix, e.g. `"2026-12-07T09:00:00.000Z"`. Input with any
//! offset is accepted and converted to UTC; output is always `Z`.

use std::fmt;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// An instant in UTC. Sub-millisecond precision is dropped on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(DateTime<Utc>);

impl Timestamp {
    pub const fn from_datetime(instant: DateTime<Utc>) -> Self {
        Timestamp(instant)
    }

    pub const fn as_datetime(&self) -> DateTime<Utc> {
        self.0
    }
}

impl From<DateTime<Utc>> for Timestamp {
    fn from(instant: DateTime<Utc>) -> Self {
        Timestamp(instant)
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.to_rfc3339_opts(SecondsFormat::Millis, true))
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        DateTime::parse_from_rfc3339(&text)
            .map(|instant| Timestamp(instant.with_timezone(&Utc)))
            .map_err(|_| serde::de::Error::custom("expected an RFC 3339 date-time"))
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn serializes_as_utc_millis_with_z() {
        let instant = Utc.with_ymd_and_hms(2026, 12, 7, 9, 0, 0).unwrap();
        let json = serde_json::to_string(&Timestamp::from(instant)).unwrap();
        assert_eq!(json, "\"2026-12-07T09:00:00.000Z\"");
    }

    #[test]
    fn accepts_offsets_and_normalizes_to_utc() {
        let riyadh: Timestamp = serde_json::from_str("\"2026-12-07T12:00:00+03:00\"").unwrap();
        assert_eq!(riyadh.to_string(), "2026-12-07T09:00:00.000Z");
        let utc: Timestamp = serde_json::from_str("\"2026-12-07T09:00:00Z\"").unwrap();
        assert_eq!(riyadh, utc);
    }

    #[test]
    fn rejects_non_rfc3339_input_without_echoing_it() {
        for bad in [
            "\"2026-12-07\"",
            "\"2026-12-07 09:00:00\"",
            "\"1000000001\"",
            "0",
        ] {
            let error = serde_json::from_str::<Timestamp>(bad)
                .unwrap_err()
                .to_string();
            assert!(!error.contains("1000000001"), "{error}");
        }
    }
}
