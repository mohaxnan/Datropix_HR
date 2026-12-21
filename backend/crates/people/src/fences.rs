//! Geofences of work locations (T-0242): a centre point (WGS84 degrees) and a radius in metres, 50–5000. A location
//! without a fence, or an archived one, never matches a punch. Changing a fence affects new punches only: a punch keeps
//! the location it matched.
//!
//! Degrees travel as text (`"24.713600"`) because the contract carries no floats; inside they are whole millionths of
//! a degree ([`GeoPoint`]). The coordinates of a company location are company data, not personal data; still, the
//! audit row of a fence change names only the radius and whether a fence is set (the card keeps coordinates out of
//! audit events). Distances are measured by the attendance module (`geo` crate), not here.

use audit::{Action, RequestMeta};
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{field_error, query_failed};
use crate::work_locations::{self, WorkLocation};
use crate::{Ctx, EMPLOYEE_WRITE};

pub const WORK_LOCATION_SET_FENCE: Action = Action::new("people.work_location.set_fence");
pub const WORK_LOCATION_CLEAR_FENCE: Action = Action::new("people.work_location.clear_fence");
/// The smallest fence radius, metres.
pub const MIN_RADIUS_M: i32 = 50;
/// The largest fence radius, metres.
pub const MAX_RADIUS_M: i32 = 5_000;
/// Millionths of a degree in a degree.
const E6: i64 = 1_000_000;
/// Decimals accepted in a degree text; more than 6 are rounded to 6.
const MAX_DECIMALS: usize = 15;

/// A point in WGS84 degrees, kept as whole millionths of a degree (about 0.1 m): no float is stored or sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GeoPoint {
    latitude_e6: i32,
    longitude_e6: i32,
}

impl GeoPoint {
    /// `None` outside −90..90 / −180..180.
    pub fn from_e6(latitude_e6: i32, longitude_e6: i32) -> Option<Self> {
        let latitude_ok = i64::from(latitude_e6).abs() <= 90 * E6;
        let longitude_ok = i64::from(longitude_e6).abs() <= 180 * E6;
        (latitude_ok && longitude_ok).then_some(GeoPoint {
            latitude_e6,
            longitude_e6,
        })
    }

    /// Reads two degree texts; problems are named `<prefix>latitude` / `<prefix>longitude` with INVALID_VALUE.
    pub fn parse(latitude: &str, longitude: &str, prefix: &str) -> Result<Self, AppError> {
        let latitude_e6 = degrees_e6(latitude, 90);
        let longitude_e6 = degrees_e6(longitude, 180);
        match (latitude_e6, longitude_e6) {
            (Some(latitude_e6), Some(longitude_e6)) => Ok(GeoPoint {
                latitude_e6,
                longitude_e6,
            }),
            _ => {
                let mut problems = Vec::new();
                if latitude_e6.is_none() {
                    problems.push(field_error(format!("{prefix}latitude"), "INVALID_VALUE"));
                }
                if longitude_e6.is_none() {
                    problems.push(field_error(format!("{prefix}longitude"), "INVALID_VALUE"));
                }
                Err(AppError::validation(problems))
            }
        }
    }

    pub const fn latitude_e6(self) -> i32 {
        self.latitude_e6
    }

    pub const fn longitude_e6(self) -> i32 {
        self.longitude_e6
    }

    /// `"24.713600"`.
    pub fn latitude_text(self) -> String {
        degrees_text(self.latitude_e6)
    }

    pub fn longitude_text(self) -> String {
        degrees_text(self.longitude_e6)
    }

    /// Degrees as floating point, only to hand the point to a geometry library.
    pub fn degrees(self) -> (f64, f64) {
        (
            f64::from(self.latitude_e6) / 1_000_000.0,
            f64::from(self.longitude_e6) / 1_000_000.0,
        )
    }
}

/// `"-24.5"` → −24 500 000; at most `limit` degrees either way. Digits only, one optional leading `-` and one `.`;
/// decimals past the sixth are rounded half away from zero.
fn degrees_e6(text: &str, limit: i64) -> Option<i32> {
    let text = text.trim();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let all_digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if whole.is_empty()
        || whole.len() > 3
        || !all_digits(whole)
        || (digits.contains('.') && fraction.is_empty())
        || fraction.len() > MAX_DECIMALS
        || !all_digits(fraction)
    {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let mut micro: i64 = 0;
    for (index, digit) in fraction.bytes().take(6).enumerate() {
        let place = 10_i64.pow(5 - u32::try_from(index).ok()?);
        micro += i64::from(digit - b'0') * place;
    }
    let round_up = fraction
        .as_bytes()
        .get(6)
        .is_some_and(|digit| *digit >= b'5');
    let value = whole * E6 + micro + i64::from(round_up);
    if value > limit * E6 {
        return None;
    }
    i32::try_from(if negative { -value } else { value }).ok()
}

fn degrees_text(e6: i32) -> String {
    let value = i64::from(e6);
    let sign = if value < 0 { "-" } else { "" };
    let value = value.abs();
    format!("{sign}{}.{:06}", value / E6, value % E6)
}

// --- shapes ---------------------------------------------------------------------------------------

/// The geofence of a work location.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WorkLocationFence {
    /// Centre, WGS84 degrees as text with 6 decimals, e.g. "24.713600".
    pub latitude: String,
    /// Centre, WGS84 degrees as text with 6 decimals, e.g. "46.675300".
    pub longitude: String,
    /// 50–5000 metres. A punch at exactly this distance is inside.
    pub radius_m: i32,
}

/// Set or move the geofence of a work location.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct WorkLocationFenceInput {
    /// WGS84 degrees as text, −90..90, e.g. "24.7136"; more than 6 decimals are rounded to 6.
    pub latitude: String,
    /// WGS84 degrees as text, −180..180, e.g. "46.6753"; more than 6 decimals are rounded to 6.
    pub longitude: String,
    /// 50–5000 metres (the screen proposes 150).
    pub radius_m: i32,
    /// The `version` of the location the person saw.
    pub expected_version: i32,
}

/// A fence that can match a punch: an ACTIVE location with all three fence values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FencedLocation {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    pub centre: GeoPoint,
    pub radius_m: i32,
}

/// The fence of a read row (`latitude_e6`, `longitude_e6`, `fence_radius_m`).
pub(crate) fn fence_of(
    row: &sqlx::postgres::PgRow,
) -> Result<Option<WorkLocationFence>, sqlx::Error> {
    let latitude: Option<i32> = row.try_get("latitude_e6")?;
    let longitude: Option<i32> = row.try_get("longitude_e6")?;
    let radius: Option<i32> = row.try_get("fence_radius_m")?;
    Ok(match (latitude, longitude, radius) {
        (Some(latitude), Some(longitude), Some(radius_m)) => GeoPoint::from_e6(latitude, longitude)
            .map(|point| WorkLocationFence {
                latitude: point.latitude_text(),
                longitude: point.longitude_text(),
                radius_m,
            }),
        _ => None,
    })
}

// --- services -------------------------------------------------------------------------------------

/// Sets or moves the fence. Needs `people.employee.write` for the whole company (the right that edits work locations).
/// 404 unknown location; 409 `expected_version` STALE_VERSION; 400 `latitude` / `longitude` INVALID_VALUE, `radius_m`
/// OUT_OF_RANGE (50–5000). The same fence again changes nothing. Audited when something changes, without coordinates.
pub async fn set_fence(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &WorkLocationFenceInput,
) -> Result<WorkLocation, AppError> {
    let point = checked(input)?;
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    work_locations::lock_version(&mut tx, id, input.expected_version).await?;
    let before = work_locations::find(&mut tx, id).await?;
    sqlx::query(
        "UPDATE work_locations SET latitude = $3::numeric / 1000000, longitude = $4::numeric / 1000000, \
           fence_radius_m = $5, \
           version = CASE WHEN (latitude, longitude, fence_radius_m) \
                               IS DISTINCT FROM ($3::numeric / 1000000, $4::numeric / 1000000, $5) \
                          THEN version + 1 ELSE version END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(point.latitude_e6())
    .bind(point.longitude_e6())
    .bind(input.radius_m)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("store work location fence"))?;
    finish(tx, ctx, meta, (WORK_LOCATION_SET_FENCE, id), before).await
}

/// Removes the fence: the location no longer matches punches. Needs `people.employee.write` for the whole company. 404
/// unknown location; 409 `expected_version` STALE_VERSION. No fence = nothing changes. Audited when something changes.
pub async fn clear_fence(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: i32,
) -> Result<WorkLocation, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    work_locations::lock_version(&mut tx, id, expected_version).await?;
    let before = work_locations::find(&mut tx, id).await?;
    sqlx::query(
        "UPDATE work_locations SET latitude = NULL, longitude = NULL, fence_radius_m = NULL, \
           version = CASE WHEN fence_radius_m IS NOT NULL THEN version + 1 ELSE version END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("clear work location fence"))?;
    finish(tx, ctx, meta, (WORK_LOCATION_CLEAR_FENCE, id), before).await
}

fn checked(input: &WorkLocationFenceInput) -> Result<GeoPoint, AppError> {
    let point = GeoPoint::parse(&input.latitude, &input.longitude, "");
    let radius_ok = (MIN_RADIUS_M..=MAX_RADIUS_M).contains(&input.radius_m);
    match point {
        Ok(point) if radius_ok => Ok(point),
        Ok(_) => Err(AppError::validation(vec![field_error(
            "radius_m",
            "OUT_OF_RANGE",
        )])),
        Err(mut error) => {
            if !radius_ok {
                error.details.push(field_error("radius_m", "OUT_OF_RANGE"));
            }
            Err(error)
        }
    }
}

async fn finish(
    mut tx: TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    (action, id): (Action, Uuid),
    before: WorkLocation,
) -> Result<WorkLocation, AppError> {
    let after = work_locations::find(&mut tx, id).await?;
    if after.version != before.version {
        let values = (Some(audit_of(&before)), Some(audit_of(&after)));
        work_locations::record(&mut tx, ctx, meta, action, id, values).await?;
    }
    tx.commit().await?;
    Ok(after)
}

/// Whether a fence is set and its radius; no coordinates.
fn audit_of(location: &WorkLocation) -> serde_json::Value {
    serde_json::json!({
        "fence_set": location.fence.is_some(),
        "radius_m": location.fence.as_ref().map(|fence| fence.radius_m),
        "version": location.version,
    })
}

// --- reads for other modules ------------------------------------------------------------------------

/// The fences that can match a punch: ACTIVE locations with a fence, all of them or those among `only`, by id.
pub async fn fenced_locations(
    tx: &mut TenantTx,
    only: Option<&[Uuid]>,
) -> Result<Vec<FencedLocation>, AppError> {
    let rows = sqlx::query(
        "SELECT id, name_ar, name_en, fence_radius_m, \
           (latitude * 1000000)::int AS latitude_e6, (longitude * 1000000)::int AS longitude_e6 \
         FROM work_locations \
         WHERE tenant_id = $1 AND status = 'ACTIVE' AND fence_radius_m IS NOT NULL \
           AND ($2::uuid[] IS NULL OR id = ANY($2)) \
         ORDER BY id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(only)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read fenced work locations"))?;
    let mut fences = Vec::with_capacity(rows.len());
    for row in &rows {
        if let Some(fence) = fenced(row).map_err(query_failed("read fenced work location"))? {
            fences.push(fence);
        }
    }
    Ok(fences)
}

fn fenced(row: &sqlx::postgres::PgRow) -> Result<Option<FencedLocation>, sqlx::Error> {
    let (Some(latitude), Some(longitude), Some(radius_m)) = (
        row.try_get::<Option<i32>, _>("latitude_e6")?,
        row.try_get::<Option<i32>, _>("longitude_e6")?,
        row.try_get::<Option<i32>, _>("fence_radius_m")?,
    ) else {
        return Ok(None);
    };
    let Some(centre) = GeoPoint::from_e6(latitude, longitude) else {
        return Ok(None);
    };
    Ok(Some(FencedLocation {
        id: row.try_get("id")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        centre,
        radius_m,
    }))
}

/// Those of `ids` that are work locations of this company (any status).
pub async fn known_locations(tx: &mut TenantTx, ids: &[Uuid]) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT id FROM work_locations WHERE tenant_id = $1 AND id = ANY($2) ORDER BY id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("check work locations"))
}

/// The work location on the employee's record, if any.
pub async fn employee_work_location(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Option<Uuid>, AppError> {
    let found: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT work_location_id FROM employees WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read employee work location"))?;
    Ok(found.flatten())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn degrees_are_read_as_millionths() {
        for (text, limit, expected) in [
            ("24.7136", 90, Some(24_713_600)),
            ("-24.5", 90, Some(-24_500_000)),
            ("0", 90, Some(0)),
            (" 46.675300 ", 180, Some(46_675_300)),
            // Rounded half away from zero past the sixth decimal (a browser sends 15 digits).
            ("24.71360049", 90, Some(24_713_600)),
            ("24.7136005", 90, Some(24_713_601)),
            ("-24.7136005", 90, Some(-24_713_601)),
            ("90", 90, Some(90_000_000)),
            ("-180.000000", 180, Some(-180_000_000)),
            ("90.000001", 90, None),
            ("180.1", 180, None),
            ("", 90, None),
            ("-", 90, None),
            ("24.", 90, None),
            (".5", 90, None),
            ("+24.5", 90, None),
            ("24,5", 90, None),
            ("1e2", 90, None),
            ("2400", 180, None),
            ("24.1234567890123456", 90, None),
        ] {
            assert_eq!(degrees_e6(text, limit), expected, "{text:?}");
        }
    }

    #[test]
    fn degrees_are_written_with_six_decimals() {
        let point = GeoPoint::from_e6(24_713_600, -46_000_005).unwrap();
        assert_eq!(point.latitude_text(), "24.713600");
        assert_eq!(point.longitude_text(), "-46.000005");
        assert_eq!(
            GeoPoint::from_e6(-500, 0).unwrap().latitude_text(),
            "-0.000500"
        );
        assert!(GeoPoint::from_e6(90_000_001, 0).is_none());
        assert!(GeoPoint::from_e6(0, -180_000_001).is_none());
    }

    fn input(latitude: &str, longitude: &str, radius_m: i32) -> WorkLocationFenceInput {
        WorkLocationFenceInput {
            latitude: latitude.into(),
            longitude: longitude.into(),
            radius_m,
            expected_version: 1,
        }
    }

    fn codes(error: &AppError) -> Vec<(&str, &str)> {
        error
            .details
            .iter()
            .map(|p| (p.field.as_str(), p.code.as_str()))
            .collect()
    }

    #[test]
    fn a_fence_needs_both_coordinates_and_a_radius_of_50_to_5000_metres() {
        assert!(checked(&input("24.7136", "46.6753", 50)).is_ok());
        assert!(checked(&input("24.7136", "46.6753", 5_000)).is_ok());
        for radius in [49, 5_001] {
            assert_eq!(
                codes(&checked(&input("24.7136", "46.6753", radius)).unwrap_err()),
                [("radius_m", "OUT_OF_RANGE")]
            );
        }
        // A latitude without a longitude.
        assert_eq!(
            codes(&checked(&input("24.7136", "", 150)).unwrap_err()),
            [("longitude", "INVALID_VALUE")]
        );
        assert_eq!(
            codes(&checked(&input("91", "x", 10)).unwrap_err()),
            [
                ("latitude", "INVALID_VALUE"),
                ("longitude", "INVALID_VALUE"),
                ("radius_m", "OUT_OF_RANGE")
            ]
        );
    }
}
