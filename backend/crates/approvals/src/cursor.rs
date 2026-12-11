//! Keyset cursor `<microseconds since epoch>_<uuid hex>`: URL-safe, exact, opaque to clients.

use chrono::{DateTime, TimeZone, Utc};
use kernel::{AppError, PageInfo};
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

/// The page info after reading `limit + 1` rows; `last` = (sort instant, id) of the last item kept.
pub(crate) fn page_info(
    has_more: bool,
    last: Option<(DateTime<Utc>, Uuid)>,
) -> Result<PageInfo, AppError> {
    match last {
        Some((at, id)) if has_more => PageInfo::more(encode(at, id)).map_err(|_| {
            tracing::error!("approvals cursor is not URL-safe");
            AppError::internal()
        }),
        _ => Ok(PageInfo::last()),
    }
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
