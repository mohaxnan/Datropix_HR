//! Keyset cursor `<microseconds since epoch>_<uuid hex>`: URL-safe, exact, opaque to clients
//! (same format as the tenancy lists).

use chrono::{DateTime, TimeZone, Utc};
use kernel::AppError;
use uuid::Uuid;

use crate::field_error;

pub(crate) fn encode(at: DateTime<Utc>, id: Uuid) -> String {
    format!("{}_{}", at.timestamp_micros(), id.simple())
}

pub(crate) fn decode(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let invalid = || AppError::validation(vec![field_error("cursor", "INVALID_VALUE")]);
    let (micros, id) = cursor.split_once('_').ok_or_else(invalid)?;
    let micros: i64 = micros.parse().map_err(|_| invalid())?;
    let at = Utc.timestamp_micros(micros).single().ok_or_else(invalid)?;
    let id = Uuid::try_parse(id).map_err(|_| invalid())?;
    Ok((at, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_rejects() {
        let at = Utc
            .timestamp_micros(1_796_000_000_000_001)
            .single()
            .unwrap();
        let id = Uuid::now_v7();
        assert_eq!(decode(&encode(at, id)).unwrap(), (at, id));
        for bad in ["", "1", "x_y", "1_zz"] {
            assert!(decode(bad).is_err(), "{bad}");
        }
    }
}
