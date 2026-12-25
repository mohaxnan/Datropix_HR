//! Location policies of the employee's own check-in / check-out (card T-0242, migration 0072): the fifth kind of the
//! T-0237 policy engine, `PUNCH_LOCATION`. A policy says from where (the mode) and through which channels (phone,
//! browser) an employee may punch; the first policy by position that covers him wins, unless HR named one for him
//! ([`overrides`]); covered by none, the company's default location policy (`is_default`, exactly one, seeded BLOCKED). A company without a location policy reads the built-in one: [`PunchLocationRules::builtin`],
//! BLOCKED (nobody punches himself, the behaviour before this card).
//!
//! | mode                   | accepted when                                                  | outside the fence      |
//! |------------------------|----------------------------------------------------------------|------------------------|
//! | `SCHEDULE`             | inside the fence of today's place (slice 2: the place of the   | refused OUTSIDE_FENCE  |
//! |                        | published shift; until then and without one: his work location) |                      |
//! | `ANY_COMPANY_LOCATION` | inside any fence of an ACTIVE location                         | refused OUTSIDE_FENCE  |
//! | `ANYWHERE`             | always (a position is still required)                          | accepted, flagged      |
//! | `BLOCKED`              | never                                                          | —                      |
//! | `LOCATION_GROUP`       | inside a fence of the group's check-in / check-out list        | refused OUTSIDE_FENCE  |
//!
//! [`decide`] is the whole rule, pure: slice 2 (the punch itself) feeds it the reported position and the places read
//! by [`places_for`]. Distances come from the `geo` crate (`Haversine`, great circle on the mean earth radius) and
//! are whole metres; a punch at exactly the radius is inside. The reported accuracy is a separate gate, never added
//! to the radius.

pub mod groups;
pub mod overrides;

use std::collections::HashSet;

use chrono::NaiveDate;
use db::TenantTx;
use geo::{Distance, Haversine, Point};
use kernel::{AppError, FieldError};
use people::directory::EmployeeFacts;
use people::fences::{FencedLocation, GeoPoint};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::compute::PunchDirection;
use crate::{field_error, query_failed};

/// The accuracy gate when the company did not set one (`time.self_punch.max_accuracy_m`, slice 2), metres.
pub const DEFAULT_MAX_ACCURACY_M: i32 = 100;

// --- rules ------------------------------------------------------------------------------------------

/// From where a punch is accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PunchLocationMode {
    /// Inside the fence of the day's place.
    Schedule,
    /// Inside the fence of any active location of the company.
    AnyCompanyLocation,
    /// From anywhere; a punch outside every fence is flagged OUTSIDE_FENCE.
    Anywhere,
    /// No self-punch at all (HR entry and imports still work).
    Blocked,
    /// Inside a fence of a named location group.
    LocationGroup,
}

/// How the employee punches himself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PunchChannel {
    /// The phone app (Phase 5); can be bound to one phone.
    Mobile,
    /// The browser; cannot be bound to a device.
    Web,
}

/// The rules of a PUNCH_LOCATION policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PunchLocationRules {
    pub mode: PunchLocationMode,
    /// At least one, each once, unless the mode is BLOCKED (then they are kept but not used). A new policy on the
    /// screen starts with MOBILE only.
    pub channels: Vec<PunchChannel>,
    /// The location group: only and always with LOCATION_GROUP.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    #[serde(default)]
    pub location_group_id: Option<Uuid>,
    /// Keep the coordinates of a punch that is not inside a fence (slice 2). False: such a punch keeps its verdict,
    /// flags, distance and nearest place, but no coordinates. Absent (rules stored before slice 2) = true.
    #[serde(default = "keeps")]
    pub keep_outside_position: bool,
}

const fn keeps() -> bool {
    true
}

impl PunchLocationRules {
    /// Before location policies: nobody punches himself.
    pub fn builtin() -> Self {
        PunchLocationRules {
            mode: PunchLocationMode::Blocked,
            channels: vec![PunchChannel::Mobile],
            location_group_id: None,
            keep_outside_position: true,
        }
    }
}

/// Problems of the shape, pushed with their field (`punch_location.*`).
pub(crate) fn check_punch_location(rules: &PunchLocationRules, problems: &mut Vec<FieldError>) {
    let distinct: HashSet<PunchChannel> = rules.channels.iter().copied().collect();
    let blocked = rules.mode == PunchLocationMode::Blocked;
    if distinct.len() != rules.channels.len() || (!blocked && rules.channels.is_empty()) {
        problems.push(field_error("punch_location.channels", "INVALID_VALUE"));
    }
    match (rules.mode, rules.location_group_id) {
        (PunchLocationMode::LocationGroup, None) => {
            problems.push(field_error("punch_location.location_group_id", "REQUIRED"));
        }
        (mode, Some(_)) if mode != PunchLocationMode::LocationGroup => {
            problems.push(field_error(
                "punch_location.location_group_id",
                "NOT_FOR_MODE",
            ));
        }
        _ => {}
    }
}

// --- places -------------------------------------------------------------------------------------------

/// For which direction a location of a group counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PunchSide {
    /// Check-in only (a group with separate lists).
    In,
    /// Check-out only (a group with separate lists).
    Out,
    /// Both (a group with one list, and every other mode).
    Both,
}

impl PunchSide {
    pub const fn db_value(self) -> &'static str {
        match self {
            PunchSide::In => "IN",
            PunchSide::Out => "OUT",
            PunchSide::Both => "BOTH",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        [PunchSide::In, PunchSide::Out, PunchSide::Both]
            .into_iter()
            .find(|side| side.db_value() == value)
    }

    const fn serves(self, direction: PunchDirection) -> bool {
        matches!(
            (self, direction),
            (PunchSide::Both, _)
                | (PunchSide::In, PunchDirection::In)
                | (PunchSide::Out, PunchDirection::Out)
        )
    }
}

/// What a decision needs to know of the company's places for one employee.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Places {
    /// SCHEDULE only: the employee has no place today (no place on the day and none on his record).
    pub no_place_today: bool,
    /// The fences the mode allows, with the direction each serves (ACTIVE locations with a fence only).
    pub allowed: Vec<(FencedLocation, PunchSide)>,
    /// Every fence of the company: ANYWHERE tells inside from outside with them.
    pub all: Vec<FencedLocation>,
}

/// The place of `employee`'s own published shift assignment that applies on `day` (slice 2, row A7), if it names one.
/// Drafts never count; an org-unit assignment has no place.
pub(crate) async fn shift_place(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    day: NaiveDate,
) -> Result<Option<Uuid>, AppError> {
    let book = crate::book::load_book(tx).await?;
    let chains = crate::book::unit_chains(tx, std::slice::from_ref(employee)).await?;
    let chain = chains.get(&employee.id).map_or(&[][..], Vec::as_slice);
    let Some(assignment) = book.resolve(employee.id, chain, day, false).assignment else {
        return Ok(None);
    };
    let place: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT work_location_id FROM time_shift_assignments WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(assignment.id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the place of a shift"))?;
    Ok(place.flatten())
}

/// The places of `rules` for one employee. SCHEDULE: `shift_place` (the place of the day's published shift, see
/// [`shift_place`]) first, else the work location on his record.
pub(crate) async fn places_for(
    tx: &mut TenantTx,
    rules: &PunchLocationRules,
    employee_id: Uuid,
    shift_place: Option<Uuid>,
) -> Result<Places, AppError> {
    let both = |fences: Vec<FencedLocation>| -> Vec<(FencedLocation, PunchSide)> {
        fences
            .into_iter()
            .map(|fence| (fence, PunchSide::Both))
            .collect()
    };
    let all = people::fences::fenced_locations(tx, None).await?;
    let places = match rules.mode {
        PunchLocationMode::Blocked => Places::default(),
        PunchLocationMode::AnyCompanyLocation | PunchLocationMode::Anywhere => Places {
            allowed: both(all.clone()),
            all,
            no_place_today: false,
        },
        PunchLocationMode::Schedule => {
            let place = match shift_place {
                Some(place) => Some(place),
                None => people::fences::employee_work_location(tx, employee_id).await?,
            };
            match place {
                None => Places {
                    no_place_today: true,
                    allowed: Vec::new(),
                    all,
                },
                Some(place) => Places {
                    allowed: both(
                        all.iter()
                            .filter(|fence| fence.id == place)
                            .cloned()
                            .collect(),
                    ),
                    all,
                    no_place_today: false,
                },
            }
        }
        PunchLocationMode::LocationGroup => {
            let items = match rules.location_group_id {
                Some(group) => groups::items_of(tx, group).await?,
                None => Vec::new(),
            };
            let allowed = items
                .into_iter()
                .filter_map(|(location, side)| {
                    all.iter()
                        .find(|fence| fence.id == location)
                        .map(|fence| (fence.clone(), side))
                })
                .collect();
            Places {
                allowed,
                all,
                no_place_today: false,
            }
        }
    };
    Ok(places)
}

// --- the decision -----------------------------------------------------------------------------------

/// The position the device reported at the moment of the tap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportedPosition {
    pub point: GeoPoint,
    /// Metres, as the device reported it (rounded up).
    pub accuracy_m: i32,
    /// The phone said the position is mocked (Android only; the browser and iOS never say it).
    pub mocked: bool,
}

/// Inside or outside a fence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LocationVerdict {
    Inside,
    Outside,
    /// Entered by HR or imported: no place check.
    NotChecked,
}

impl LocationVerdict {
    pub const fn db_value(self) -> &'static str {
        match self {
            LocationVerdict::Inside => "INSIDE",
            LocationVerdict::Outside => "OUTSIDE",
            LocationVerdict::NotChecked => "NOT_CHECKED",
        }
    }

    /// NULL (rows before T-0242) and unknown values read as NOT_CHECKED.
    pub fn from_db(value: Option<&str>) -> Self {
        match value {
            Some("INSIDE") => LocationVerdict::Inside,
            Some("OUTSIDE") => LocationVerdict::Outside,
            _ => LocationVerdict::NotChecked,
        }
    }
}

/// A fact of an accepted punch worth a second look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PunchFlag {
    OutsideFence,
    LowAccuracy,
    MockedPosition,
}

impl PunchFlag {
    pub const fn db_value(self) -> &'static str {
        match self {
            PunchFlag::OutsideFence => "OUTSIDE_FENCE",
            PunchFlag::LowAccuracy => "LOW_ACCURACY",
            PunchFlag::MockedPosition => "MOCKED_POSITION",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        [
            PunchFlag::OutsideFence,
            PunchFlag::LowAccuracy,
            PunchFlag::MockedPosition,
        ]
        .into_iter()
        .find(|flag| flag.db_value() == value)
    }
}

/// Why a self-punch is refused (the 422 `code` of slice 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PunchRefusal {
    SelfPunchBlocked,
    ChannelNotAllowed,
    PositionRequired,
    LowAccuracy,
    MockedPosition,
    OutsideFence,
    NoPlaceToday,
    NoFencedLocation,
}

/// The nearest allowed fence of a refused punch: an id and a distance, never coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Nearest {
    pub work_location_id: Uuid,
    pub distance_m: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Accepted {
        verdict: LocationVerdict,
        /// The fence it is inside (the nearest one when inside several); None when outside.
        work_location_id: Option<Uuid>,
        /// Metres to the matched fence, or to the nearest one when outside; None when the company has no fence.
        distance_m: Option<i32>,
        /// Sorted, each once.
        flags: Vec<PunchFlag>,
        /// The raw point must be kept (not inside a fence, or flagged): the proof of place.
        keep_position: bool,
    },
    Refused {
        refusal: PunchRefusal,
        /// OUTSIDE_FENCE only.
        nearest: Option<Nearest>,
    },
}

/// Great-circle distance in whole metres (`geo::Haversine`, mean earth radius 6 371 008.8 m).
pub fn distance_m(from: GeoPoint, to: GeoPoint) -> i32 {
    let point = |p: GeoPoint| {
        let (latitude, longitude) = p.degrees();
        Point::new(longitude, latitude)
    };
    // Half the earth's circumference is about 20 015 km, far inside i32 (`as` saturates anyway).
    Haversine.distance(point(from), point(to)).round() as i32
}

/// The fences by distance from `point`, nearest first (ties by id).
fn measured<'a>(
    point: GeoPoint,
    fences: impl Iterator<Item = &'a FencedLocation>,
) -> Vec<(&'a FencedLocation, i32)> {
    let mut measured: Vec<(&FencedLocation, i32)> = fences
        .map(|fence| (fence, distance_m(point, fence.centre)))
        .collect();
    measured.sort_by_key(|(fence, distance)| (*distance, fence.id));
    measured
}

/// The nearest fence that contains the point, if any; a point exactly on the radius is inside.
fn containing<'a>(measured: &[(&'a FencedLocation, i32)]) -> Option<(&'a FencedLocation, i32)> {
    measured
        .iter()
        .find(|(fence, distance)| *distance <= fence.radius_m)
        .copied()
}

/// Decides one self-punch. `max_accuracy_m` = the company's accuracy gate.
pub fn decide(
    rules: &PunchLocationRules,
    channel: PunchChannel,
    direction: PunchDirection,
    position: Option<&ReportedPosition>,
    places: &Places,
    max_accuracy_m: i32,
) -> Decision {
    let refused = |refusal| Decision::Refused {
        refusal,
        nearest: None,
    };
    if rules.mode == PunchLocationMode::Blocked {
        return refused(PunchRefusal::SelfPunchBlocked);
    }
    if !rules.channels.contains(&channel) {
        return refused(PunchRefusal::ChannelNotAllowed);
    }
    let Some(position) = position else {
        return refused(PunchRefusal::PositionRequired);
    };
    let low_accuracy = position.accuracy_m > max_accuracy_m;
    if rules.mode == PunchLocationMode::Anywhere {
        let measured = measured(position.point, places.all.iter());
        let inside = containing(&measured);
        let mut flags = Vec::new();
        if inside.is_none() {
            flags.push(PunchFlag::OutsideFence);
        }
        if low_accuracy {
            flags.push(PunchFlag::LowAccuracy);
        }
        if position.mocked {
            flags.push(PunchFlag::MockedPosition);
        }
        return Decision::Accepted {
            verdict: if inside.is_some() {
                LocationVerdict::Inside
            } else {
                LocationVerdict::Outside
            },
            work_location_id: inside.map(|(fence, _)| fence.id),
            distance_m: inside
                .map(|(_, distance)| distance)
                .or_else(|| measured.first().map(|(_, distance)| *distance)),
            keep_position: !flags.is_empty(),
            flags,
        };
    }
    // The restricted modes: SCHEDULE, ANY_COMPANY_LOCATION, LOCATION_GROUP.
    if places.no_place_today {
        return refused(PunchRefusal::NoPlaceToday);
    }
    let allowed: Vec<&FencedLocation> = places
        .allowed
        .iter()
        .filter(|(_, side)| side.serves(direction))
        .map(|(fence, _)| fence)
        .collect();
    if allowed.is_empty() {
        return refused(PunchRefusal::NoFencedLocation);
    }
    if position.mocked {
        return refused(PunchRefusal::MockedPosition);
    }
    if low_accuracy {
        return refused(PunchRefusal::LowAccuracy);
    }
    let measured = measured(position.point, allowed.into_iter());
    match containing(&measured) {
        Some((fence, distance)) => Decision::Accepted {
            verdict: LocationVerdict::Inside,
            work_location_id: Some(fence.id),
            distance_m: Some(distance),
            flags: Vec::new(),
            keep_position: false,
        },
        None => Decision::Refused {
            refusal: PunchRefusal::OutsideFence,
            nearest: measured.first().map(|(fence, distance)| Nearest {
                work_location_id: fence.id,
                distance_m: *distance,
            }),
        },
    }
}

#[cfg(test)]
mod tests;
